//! Auditable LLM scanning for stable Skills filesystem change batches.

use crate::app_config::AppType;
use crate::database::{
    Database, SkillChangeBatchRecord, SkillScanConfigRecord, SkillScanResultRecord,
    SkillSummaryCacheRecord,
};
use crate::services::skill::read_agents_skill_sources;
use crate::services::skill_risk::{
    scan_directory as scan_skill_risks, summarize as summarize_risks, SkillRiskFinding,
    SkillRiskSummary,
};
use crate::services::skill_watcher::SkillChange;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use reqwest::Url;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

const MAX_SCAN_FILE_BYTES: u64 = 256 * 1024;
const MAX_SCAN_INPUT_CHARS: usize = 200_000;
const MAX_SKILL_METADATA_CHARS: usize = 4_000;
const MAX_SKILL_BODY_EXCERPT_CHARS: usize = 1_500;
const MAX_SKILL_HEADINGS: usize = 32;
const MAX_HEADING_CHARS: usize = 160;
const SCAN_TIMEOUT_SECS: u64 = 120;
const SKILL_SUMMARY_PROMPT_VERSION: i64 = 1;
const LEGACY_EXPERT_TEAM_CATEGORY_IDS: &[&str] = &[
    "product-design",
    "engineering",
    "data-ai",
    "content",
    "marketing",
    "sales",
    "operations",
    "finance",
    "office-suite",
    "other",
];
const SYSTEM_PROMPT: &str = r#"You summarize Agent Skills and organize them into expert teams for a local Skills manager.
Return one JSON object only. Do not wrap it in Markdown and do not add commentary.
Use only evidence present in the supplied files and metadata. Never invent a Skill, capability, upstream, or member.
Summaries must be concise and useful for routing. A virtual team may only combine members from different sourceKey values.
Name same-upstream teams after their shared product or business domain, never after a generic repository, CLI, tools, or Skills container.
Do not classify Skills or expert teams. Classification is a separate review step in the application.
The application will validate every directory and team before accepting the result. You cannot write files or apply changes."#;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanConfig {
    pub enabled: bool,
    pub app_type: String,
    pub provider_id: String,
    pub model_id: String,
    pub protocol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_price_per_million: Option<String>,
    pub updated_at: i64,
}

impl TryFrom<SkillScanConfigRecord> for SkillScanConfig {
    type Error = anyhow::Error;

    fn try_from(record: SkillScanConfigRecord) -> Result<Self> {
        let config = Self {
            enabled: record.enabled,
            app_type: record.app_type,
            provider_id: record.provider_id,
            model_id: record.model_id,
            protocol: record.protocol,
            input_price_per_million: record.input_price_per_million,
            updated_at: record.updated_at,
        };
        validate_config_shape(&config)?;
        Ok(config)
    }
}

impl From<&SkillScanConfig> for SkillScanConfigRecord {
    fn from(config: &SkillScanConfig) -> Self {
        Self {
            enabled: config.enabled,
            app_type: config.app_type.clone(),
            provider_id: config.provider_id.clone(),
            model_id: config.model_id.clone(),
            protocol: config.protocol.clone(),
            input_price_per_million: config.input_price_per_million.clone(),
            updated_at: config.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanProviderOption {
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_api_format: Option<String>,
    pub has_base_url: bool,
    pub has_api_key: bool,
    pub recommended_for_openai_chat: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanProviderSummary {
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    pub model_id: String,
    pub protocol: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanFile {
    pub path: String,
    pub skill_directory: String,
    pub mode: String,
    pub bytes: u64,
    pub chars: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkippedSkillScanFile {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanInputSummary {
    pub directory: String,
    pub source_key: String,
    pub change_kinds: Vec<String>,
    pub removed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub cached_summary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanPreflight {
    pub batch_id: String,
    pub provider: SkillScanProviderSummary,
    pub manifest_hash: String,
    pub files: Vec<SkillScanFile>,
    pub skipped_files: Vec<SkippedSkillScanFile>,
    pub skills: Vec<SkillScanInputSummary>,
    pub input_chars: usize,
    pub estimated_input_tokens: u64,
    pub estimated_uncached_input_tokens: u64,
    pub estimated_saved_tokens: u64,
    pub cached_skill_count: usize,
    #[serde(default)]
    pub risk_summary: SkillRiskSummary,
    #[serde(default)]
    pub risk_findings: Vec<SkillRiskFinding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_price_per_million: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_input_cost: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScannedSkillSummary {
    pub directory: String,
    pub name: String,
    pub summary: String,
    pub capabilities: Vec<String>,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExpertTeamSuggestion {
    pub id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_name: Option<String>,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub categories: Vec<String>,
    pub member_directories: Vec<String>,
    pub reason: String,
    pub changes_skill_directories: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanReview {
    pub batch_id: String,
    pub status: String,
    pub provider: SkillScanProviderSummary,
    pub manifest_hash: String,
    pub files: Vec<SkillScanFile>,
    pub input_chars: usize,
    pub estimated_input_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_input_cost: Option<String>,
    #[serde(default)]
    pub risk_summary: SkillRiskSummary,
    #[serde(default)]
    pub risk_findings: Vec<SkillRiskFinding>,
    pub skills: Vec<ScannedSkillSummary>,
    pub teams: Vec<ExpertTeamSuggestion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) reconciled_virtual_team_ids: Vec<String>,
    pub completed_at: i64,
}

#[derive(Debug, Clone)]
struct PreparedFile {
    manifest: SkillScanFile,
    content: String,
}

#[derive(Debug, Clone)]
struct PreparedScan {
    preflight: SkillScanPreflight,
    manifest_json: String,
    user_prompt: String,
    source_by_directory: HashMap<String, String>,
    required_upstream_teams: BTreeMap<String, Vec<String>>,
    reconciled_virtual_team_ids: Vec<String>,
    content_hash_by_directory: HashMap<String, String>,
    model_key: String,
}

#[derive(Default)]
struct ExistingExpertContext {
    source_by_directory: HashMap<String, String>,
    members_by_upstream: HashMap<String, Vec<String>>,
    archived_roots: HashMap<String, PathBuf>,
    projection_members: HashMap<String, Vec<String>>,
    virtual_teams: Vec<ExistingVirtualTeam>,
}

struct ExistingVirtualTeam {
    id: String,
    name: String,
    description: String,
    member_directories: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct CompactSkillMetadata {
    name: Option<String>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawScanResponse {
    skills: Vec<RawScannedSkill>,
    upstream_teams: Vec<RawUpstreamTeam>,
    virtual_teams: Vec<RawVirtualTeam>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawScannedSkill {
    directory: String,
    name: String,
    summary: String,
    capabilities: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawUpstreamTeam {
    upstream_key: String,
    skill_name: String,
    name: String,
    description: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawVirtualTeam {
    name: String,
    description: String,
    member_directories: Vec<String>,
    reason: String,
}

pub fn get_config(db: &Database) -> Result<Option<SkillScanConfig>> {
    db.get_skill_scan_config()?
        .map(SkillScanConfig::try_from)
        .transpose()
}

pub fn save_config(db: &Database, mut config: SkillScanConfig) -> Result<SkillScanConfig> {
    let _state_guard = crate::services::skill::skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;

    config.app_type = config.app_type.trim().to_string();
    config.provider_id = config.provider_id.trim().to_string();
    config.model_id = config.model_id.trim().to_string();
    config.protocol = config.protocol.trim().to_string();
    config.input_price_per_million = normalize_price(config.input_price_per_million.as_deref())?;
    config.updated_at = Utc::now().timestamp();
    validate_config_shape(&config)?;

    if config.enabled {
        let app_type =
            AppType::from_str(&config.app_type).map_err(|error| anyhow!(error.to_string()))?;
        db.get_provider_by_id(&config.provider_id, app_type.as_str())?
            .ok_or_else(|| anyhow!("Skills scan provider not found"))?;
    }
    db.save_skill_scan_config(&SkillScanConfigRecord::from(&config))?;
    Ok(config)
}

pub fn list_provider_options(db: &Database) -> Result<Vec<SkillScanProviderOption>> {
    let mut options = Vec::new();
    for app_type in [AppType::Claude, AppType::Codex] {
        let providers = db.get_all_providers(app_type.as_str())?;
        for (provider_id, provider) in providers {
            let (base_url, api_key) = provider.resolve_usage_credentials(&app_type);
            let default_model = provider_default_model(&provider, &app_type);
            let declared_api_format = provider
                .meta
                .as_ref()
                .and_then(|meta| meta.api_format.clone());
            options.push(SkillScanProviderOption {
                app_type: app_type.as_str().to_string(),
                provider_id,
                provider_name: provider.name,
                default_model,
                recommended_for_openai_chat: declared_api_format.as_deref() == Some("openai_chat"),
                declared_api_format,
                has_base_url: !base_url.trim().is_empty(),
                has_api_key: !api_key.trim().is_empty(),
            });
        }
    }
    options.sort_by(|left, right| {
        left.app_type
            .cmp(&right.app_type)
            .then_with(|| left.provider_name.cmp(&right.provider_name))
    });
    Ok(options)
}

fn provider_default_model(
    provider: &crate::provider::Provider,
    app_type: &AppType,
) -> Option<String> {
    match app_type {
        AppType::Claude => provider
            .settings_config
            .pointer("/env/ANTHROPIC_MODEL")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
        AppType::Codex => provider
            .settings_config
            .get("config")
            .and_then(Value::as_str)
            .and_then(crate::codex_config::codex_top_level_model),
        _ => None,
    }
}

pub fn preflight(db: &Database, batch_id: &str) -> Result<SkillScanPreflight> {
    Ok(prepare_scan(db, batch_id)?.preflight)
}

pub fn get_review(db: &Database, batch_id: &str) -> Result<Option<SkillScanReview>> {
    let Some(record) = db.get_skill_scan_result(batch_id)? else {
        return Ok(None);
    };
    record
        .result_json
        .map(|json| serde_json::from_str(&json).context("parse persisted Skills scan review"))
        .transpose()
}

pub async fn scan(
    db: Arc<Database>,
    batch_id: String,
    expected_manifest_hash: String,
) -> Result<SkillScanReview> {
    crate::services::skill::ensure_internal_skill_management()?;
    let prepared = prepare_scan(&db, &batch_id)?;
    if prepared.preflight.manifest_hash != expected_manifest_hash {
        bail!("Skills changed after preview; refresh the scan preview before sending data");
    }

    let config = required_config(&db)?;
    let app_type =
        AppType::from_str(&config.app_type).map_err(|error| anyhow!(error.to_string()))?;
    let provider = db
        .get_provider_by_id(&config.provider_id, app_type.as_str())?
        .ok_or_else(|| anyhow!("Skills scan provider not found"))?;
    let (base_url, api_key) = provider.resolve_usage_credentials(&app_type);
    if base_url.trim().is_empty() {
        bail!("Skills scan provider has no base URL");
    }
    if api_key.trim().is_empty() {
        bail!("Skills scan provider has no API key");
    }

    let started_at = Utc::now().timestamp();
    let scan_record = SkillScanResultRecord {
        batch_id: batch_id.clone(),
        provider_app_type: config.app_type.clone(),
        provider_id: config.provider_id.clone(),
        model_id: config.model_id.clone(),
        protocol: config.protocol.clone(),
        request_manifest_json: prepared.manifest_json.clone(),
        manifest_hash: prepared.preflight.manifest_hash.clone(),
        input_chars: i64::try_from(prepared.preflight.input_chars)
            .context("Skills scan input is too large")?,
        estimated_input_tokens: i64::try_from(prepared.preflight.estimated_input_tokens)
            .context("Skills scan token estimate is too large")?,
        estimated_input_cost: prepared.preflight.estimated_input_cost.clone(),
        result_json: None,
        error: None,
        started_at,
        completed_at: None,
    };
    {
        let _state_guard = crate::services::skill::skill_state_write_guard();
        crate::services::skill::ensure_internal_skill_management()?;
        db.begin_skill_scan(&scan_record)?;
    }

    let is_full_url = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.is_full_url)
        .unwrap_or(false);
    let request_result = request_openai_chat(
        &base_url,
        &api_key,
        is_full_url,
        &config.model_id,
        &prepared.user_prompt,
    )
    .await
    .and_then(|raw| normalize_response(raw, &prepared));

    let _state_guard = crate::services::skill::skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;

    match request_result {
        Ok((skills, teams)) => {
            let completed_at = Utc::now().timestamp();
            let removed_directories = prepared
                .preflight
                .skills
                .iter()
                .filter(|skill| skill.removed)
                .map(|skill| skill.directory.as_str())
                .collect::<HashSet<_>>();
            for skill in &skills {
                if removed_directories.contains(skill.directory.as_str()) {
                    continue;
                }
                let Some(content_hash) = prepared
                    .content_hash_by_directory
                    .get(&skill.directory)
                    .cloned()
                else {
                    continue;
                };
                db.save_skill_summary_cache(&SkillSummaryCacheRecord {
                    content_hash,
                    prompt_version: SKILL_SUMMARY_PROMPT_VERSION,
                    model_key: prepared.model_key.clone(),
                    name: skill.name.clone(),
                    summary: skill.summary.clone(),
                    capabilities: skill.capabilities.clone(),
                    created_at: completed_at,
                    updated_at: completed_at,
                })?;
            }
            let review = SkillScanReview {
                batch_id: batch_id.clone(),
                status: "review".to_string(),
                provider: prepared.preflight.provider.clone(),
                manifest_hash: prepared.preflight.manifest_hash.clone(),
                files: prepared.preflight.files.clone(),
                input_chars: prepared.preflight.input_chars,
                estimated_input_tokens: prepared.preflight.estimated_input_tokens,
                estimated_input_cost: prepared.preflight.estimated_input_cost.clone(),
                risk_summary: prepared.preflight.risk_summary.clone(),
                risk_findings: prepared.preflight.risk_findings.clone(),
                skills,
                teams,
                reconciled_virtual_team_ids: prepared.reconciled_virtual_team_ids.clone(),
                completed_at,
            };
            let encoded = serde_json::to_string(&review).context("serialize Skills scan review")?;
            db.complete_skill_scan(&batch_id, &encoded, completed_at)?;
            Ok(review)
        }
        Err(error) => {
            let completed_at = Utc::now().timestamp();
            let message = error.to_string();
            if let Err(persist_error) = db.fail_skill_scan(&batch_id, &message, completed_at) {
                log::error!("Failed to persist Skills scan failure: {persist_error}");
            }
            Err(error)
        }
    }
}

fn validate_config_shape(config: &SkillScanConfig) -> Result<()> {
    let app_type =
        AppType::from_str(config.app_type.trim()).map_err(|error| anyhow!(error.to_string()))?;
    if !matches!(app_type, AppType::Claude | AppType::Codex) {
        bail!("Skills scan supports only Claude and Codex providers");
    }
    if config.enabled {
        if config.provider_id.trim().is_empty() {
            bail!("Skills scan provider is required");
        }
        if config.model_id.trim().is_empty() {
            bail!("Skills scan model is required");
        }
    }
    if config.protocol != "openai_chat" {
        bail!("Unsupported Skills scan protocol: {}", config.protocol);
    }
    normalize_price(config.input_price_per_million.as_deref())?;
    Ok(())
}

fn normalize_price(value: Option<&str>) -> Result<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let decimal = Decimal::from_str(value).context("invalid Skills scan input price")?;
    if decimal.is_sign_negative() {
        bail!("Skills scan input price cannot be negative");
    }
    Ok(Some(decimal.normalize().to_string()))
}

pub(crate) fn required_config(db: &Database) -> Result<SkillScanConfig> {
    let config = get_config(db)?.ok_or_else(|| anyhow!("Skills scan is not configured"))?;
    if !config.enabled {
        bail!("Skills scan is disabled");
    }
    Ok(config)
}

pub(crate) async fn request_configured_llm(
    db: &Database,
    user_prompt: &str,
) -> Result<(SkillScanProviderSummary, String)> {
    let config = required_config(db)?;
    let app_type =
        AppType::from_str(&config.app_type).map_err(|error| anyhow!(error.to_string()))?;
    let provider = db
        .get_provider_by_id(&config.provider_id, app_type.as_str())?
        .ok_or_else(|| anyhow!("Skills scan provider not found"))?;
    let (base_url, api_key) = provider.resolve_usage_credentials(&app_type);
    if base_url.trim().is_empty() {
        bail!("Skills scan provider has no base URL");
    }
    if api_key.trim().is_empty() {
        bail!("Skills scan provider has no API key");
    }
    let is_full_url = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.is_full_url)
        .unwrap_or(false);
    let summary = SkillScanProviderSummary {
        app_type: config.app_type,
        provider_id: config.provider_id,
        provider_name: provider.name,
        model_id: config.model_id.clone(),
        protocol: config.protocol,
    };
    let response = request_openai_chat(
        &base_url,
        &api_key,
        is_full_url,
        &config.model_id,
        user_prompt,
    )
    .await?;
    Ok((summary, response))
}

fn prepare_scan(db: &Database, batch_id: &str) -> Result<PreparedScan> {
    let config = required_config(db)?;
    let app_type =
        AppType::from_str(&config.app_type).map_err(|error| anyhow!(error.to_string()))?;
    let provider = db
        .get_provider_by_id(&config.provider_id, app_type.as_str())?
        .ok_or_else(|| anyhow!("Skills scan provider not found"))?;
    let (base_url, api_key) = provider.resolve_usage_credentials(&app_type);
    if base_url.trim().is_empty() || api_key.trim().is_empty() {
        bail!("Skills scan provider credentials are incomplete");
    }
    let batch = db
        .get_skill_change_batch(batch_id)?
        .ok_or_else(|| anyhow!("Skills change batch not found: {batch_id}"))?;
    if !matches!(batch.status.as_str(), "ready" | "review" | "failed") {
        bail!("Skills change batch is not available for scanning: {batch_id}");
    }

    let changes: Vec<SkillChange> =
        serde_json::from_str(&batch.changes_json).context("parse Skills change batch")?;
    let home = crate::config::get_home_dir();
    let expert_context = load_existing_expert_context(db)?;
    prepare_scan_at_home(
        db,
        config,
        provider.name,
        batch,
        changes,
        &home,
        &expert_context,
    )
}

fn load_existing_expert_context(db: &Database) -> Result<ExistingExpertContext> {
    let mut context = ExistingExpertContext::default();
    for team in db.get_active_skill_expert_teams()? {
        let members = db.get_skill_expert_team_members(&team.id)?;
        match team.kind.as_str() {
            "upstream" => {
                let Some(upstream_key) = team.upstream_key.as_deref() else {
                    continue;
                };
                for member in members {
                    let source_key = member
                        .source_key
                        .unwrap_or_else(|| upstream_key.to_string());
                    context
                        .source_by_directory
                        .insert(member.skill_directory.clone(), source_key.clone());
                    context
                        .members_by_upstream
                        .entry(source_key)
                        .or_default()
                        .push(member.skill_directory.clone());
                    if let Some(projection_directory) = &team.projection_directory {
                        context
                            .projection_members
                            .entry(projection_directory.clone())
                            .or_default()
                            .push(member.skill_directory.clone());
                        context.archived_roots.insert(
                            member.skill_directory.clone(),
                            PathBuf::from(projection_directory)
                                .join("members")
                                .join(&member.skill_directory),
                        );
                    }
                }
            }
            "virtual" => {
                for member in &members {
                    if let Some(source_key) = &member.source_key {
                        context
                            .source_by_directory
                            .insert(member.skill_directory.clone(), source_key.clone());
                    }
                }
                context.virtual_teams.push(ExistingVirtualTeam {
                    id: team.id,
                    name: team.name,
                    description: team.description,
                    member_directories: members
                        .into_iter()
                        .map(|member| member.skill_directory)
                        .collect(),
                });
            }
            _ => {}
        }
    }
    for members in context.members_by_upstream.values_mut() {
        members.sort();
        members.dedup();
    }
    for members in context.projection_members.values_mut() {
        members.sort();
        members.dedup();
    }
    Ok(context)
}

fn prepare_scan_at_home(
    db: &Database,
    config: SkillScanConfig,
    provider_name: String,
    batch: SkillChangeBatchRecord,
    changes: Vec<SkillChange>,
    home: &Path,
    expert_context: &ExistingExpertContext,
) -> Result<PreparedScan> {
    let sources = read_agents_skill_sources();
    let mut change_kinds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut removed = BTreeSet::new();
    let mut changed_file_paths: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for change in &changes {
        for (directory, is_previous_name) in skill_change_directories(change) {
            let kind = if is_previous_name {
                "removed"
            } else {
                change.kind.as_str()
            };
            change_kinds
                .entry(directory.to_string())
                .or_default()
                .insert(kind.to_string());
            if kind == "removed" {
                removed.insert(directory.to_string());
            }
            for path in &change.changed_files {
                changed_file_paths
                    .entry(directory.to_string())
                    .or_default()
                    .insert(path.clone());
            }
        }
    }

    // 聚合专家团的根目录只负责路由，真正送入 LLM 的应是变更对应的成员；
    // 否则扫描会把聚合根当成普通 Skill，无法读取 members 下的文档。
    let changed_projections = change_kinds
        .keys()
        .filter(|directory| expert_context.projection_members.contains_key(*directory))
        .cloned()
        .collect::<Vec<_>>();
    for projection in changed_projections {
        change_kinds.remove(&projection);
        if let Some(members) = expert_context.projection_members.get(&projection) {
            for directory in members {
                if valid_directory(directory) {
                    change_kinds
                        .entry(directory.clone())
                        .or_default()
                        .insert("aggregate_modified".to_string());
                    if !home
                        .join(".agents")
                        .join("skills")
                        .join(&projection)
                        .exists()
                    {
                        removed.insert(directory.clone());
                    }
                }
            }
        }
    }

    let directly_affected: BTreeSet<String> = change_kinds.keys().cloned().collect();
    let affected_source_keys: HashSet<String> = directly_affected
        .iter()
        .filter_map(|directory| {
            sources
                .get(directory)
                .map(|source| source.source_key.clone())
                .or_else(|| expert_context.source_by_directory.get(directory).cloned())
        })
        .collect();

    let skills_root = home.join(".agents").join("skills");
    for (directory, source) in &sources {
        if affected_source_keys.contains(&source.source_key)
            && skills_root.join(directory).exists()
            && valid_directory(directory)
        {
            change_kinds.entry(directory.clone()).or_default();
        }
    }
    for source_key in &affected_source_keys {
        if let Some(members) = expert_context.members_by_upstream.get(source_key) {
            for directory in members {
                if valid_directory(directory) {
                    change_kinds.entry(directory.clone()).or_default();
                }
            }
        }
    }
    let reconciled_virtual_teams =
        affected_virtual_teams(&expert_context.virtual_teams, &directly_affected);
    for team in &reconciled_virtual_teams {
        for directory in &team.member_directories {
            if valid_directory(directory) {
                change_kinds.entry(directory.clone()).or_default();
            }
        }
    }
    let lock_changed = changes.iter().any(|change| change.kind == "lock_updated");
    if lock_changed && change_kinds.is_empty() {
        // 锁文件可能只改了分支或来源元数据，没有单独的 Skill 路径变更；
        // 这时仍需把当前锁和已记录的专家成员作为扫描输入。
        for directory in sources
            .keys()
            .chain(expert_context.source_by_directory.keys())
        {
            if valid_directory(directory) && skills_root.join(directory).exists() {
                change_kinds.entry(directory.clone()).or_default();
            }
        }
    }
    if change_kinds.is_empty() {
        bail!("The Skills change batch does not contain a readable Skill directory");
    }

    let canonical_home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
    let mut prepared_files = Vec::new();
    let mut skipped_files = Vec::new();
    let mut input_summaries = Vec::new();
    let mut source_by_directory = HashMap::new();
    let mut risk_findings = Vec::new();

    for (directory, kinds) in &change_kinds {
        let source_key = sources
            .get(directory)
            .map(|source| source.source_key.clone())
            .or_else(|| expert_context.source_by_directory.get(directory).cloned())
            .unwrap_or_else(|| format!("local:{directory}"));
        source_by_directory.insert(directory.clone(), source_key.clone());
        input_summaries.push(SkillScanInputSummary {
            directory: directory.clone(),
            source_key,
            change_kinds: kinds.iter().cloned().collect(),
            removed: removed.contains(directory),
            content_hash: None,
            cached_summary: false,
        });

        if removed.contains(directory) && !skills_root.join(directory).exists() {
            continue;
        }
        let direct_skill_root = skills_root.join(directory);
        let (skill_root, uses_archived_definition) = if has_skill_document(&direct_skill_root) {
            (direct_skill_root, false)
        } else if let Some(relative) = expert_context.archived_roots.get(directory) {
            (skills_root.join(relative), true)
        } else {
            (direct_skill_root, false)
        };
        risk_findings.extend(scan_skill_risks(directory, &skill_root));
        let mut candidates = BTreeSet::new();
        if let Ok(entries) = fs::read_dir(&skill_root) {
            for entry in entries.flatten() {
                if is_skill_document_path(&entry.path())
                    || (uses_archived_definition && is_archived_skill_document_path(&entry.path()))
                {
                    candidates.insert(entry.path());
                }
            }
        }
        if let Some(paths) = changed_file_paths.get(directory) {
            for logical_path in paths {
                if let Some(relative) = logical_path.strip_prefix(&format!("skills/{directory}/")) {
                    let relative = Path::new(relative);
                    if safe_relative_path(relative) && is_skill_document_path(relative) {
                        candidates.insert(skill_root.join(relative));
                    }
                }
            }
        }

        for candidate in candidates {
            let logical = logical_scan_path(&skills_root, &candidate)
                .unwrap_or_else(|| candidate.to_string_lossy().replace('\\', "/"));
            match read_scan_file(&candidate, &canonical_home, directory, &logical) {
                Ok(file) => prepared_files.push(file),
                Err(reason) => skipped_files.push(SkippedSkillScanFile {
                    path: logical,
                    reason: reason.to_string(),
                }),
            }
        }
    }

    prepared_files.sort_by(|left, right| left.manifest.path.cmp(&right.manifest.path));
    let mut accepted_files = Vec::new();
    let mut accepted_chars = 0usize;
    for file in prepared_files {
        if accepted_chars.saturating_add(file.manifest.chars) > MAX_SCAN_INPUT_CHARS {
            skipped_files.push(SkippedSkillScanFile {
                path: file.manifest.path,
                reason: "scan input limit exceeded".to_string(),
            });
            continue;
        }
        accepted_chars += file.manifest.chars;
        accepted_files.push(file);
    }

    let model_key = format!(
        "{}:{}:{}:{}",
        config.app_type, config.provider_id, config.model_id, config.protocol
    );
    let mut content_hash_by_directory = HashMap::new();
    let mut cached_summaries = HashMap::new();
    for skill in &mut input_summaries {
        let files = accepted_files
            .iter()
            .filter(|file| file.manifest.skill_directory == skill.directory)
            .collect::<Vec<_>>();
        if files.is_empty() {
            continue;
        }
        let mut hasher = Sha256::new();
        for file in files {
            hasher.update(file.manifest.path.as_bytes());
            hasher.update([0]);
            hasher.update(file.manifest.mode.as_bytes());
            hasher.update([0]);
            hasher.update(file.manifest.sha256.as_bytes());
            hasher.update([0]);
        }
        let content_hash = format!("{:x}", hasher.finalize());
        skill.content_hash = Some(content_hash.clone());
        content_hash_by_directory.insert(skill.directory.clone(), content_hash.clone());
        if !skill.removed {
            if let Some(cache) =
                db.get_skill_summary_cache(&content_hash, SKILL_SUMMARY_PROMPT_VERSION, &model_key)?
            {
                skill.cached_summary = true;
                cached_summaries.insert(skill.directory.clone(), cache);
            }
        }
    }

    let required_upstream_teams = build_required_upstream_teams(
        &input_summaries,
        &affected_source_keys,
        &expert_context.members_by_upstream,
    );
    let prompt_skills: Vec<Value> = input_summaries
        .iter()
        .map(|skill| {
            prompt_skill_value(
                skill,
                &accepted_files,
                cached_summaries.get(&skill.directory),
            )
        })
        .collect();
    let uncached_prompt_skills: Vec<Value> = input_summaries
        .iter()
        .map(|skill| prompt_skill_value(skill, &accepted_files, None))
        .collect();
    let output_contract = json!({
        "skills": [{
            "directory": "exact supplied directory",
            "name": "short display name",
            "summary": "one concise routing summary",
            "capabilities": ["short capability"]
        }],
        "upstreamTeams": [{
            "upstreamKey": "exact required upstream key",
            "skillName": "lowercase kebab-case business-domain Skill name ending in -expert, for example feishu-expert",
            "name": "business-domain expert team display name",
            "description": "concise aggregate Skill description"
        }],
        "virtualTeams": [{
            "name": "expert team display name",
            "description": "concise team description",
            "memberDirectories": ["exact supplied directory"],
            "reason": "why these cross-upstream Skills belong together"
        }]
    });
    let required_groups: Vec<Value> = required_upstream_teams
        .iter()
        .map(|(upstream_key, members)| {
            json!({ "upstreamKey": upstream_key, "memberDirectories": members })
        })
        .collect();
    let existing_virtual_groups: Vec<Value> = reconciled_virtual_teams
        .iter()
        .map(|team| {
            json!({
                "id": team.id,
                "name": team.name,
                "description": team.description,
                "memberDirectories": team.member_directories,
            })
        })
        .collect();
    let prompt_value = json!({
        "task": "Summarize every supplied Skill exactly once. Name every required upstream team exactly once. Reevaluate supplied existing virtual teams and suggest zero or more useful cross-upstream virtual teams.",
        "rules": [
            "skills must contain exactly the supplied directories",
            "upstreamTeams must contain exactly the required upstream keys",
            "upstreamTeams[].name and skillName must describe the shared product or business domain; generic repository, CLI, tools, or skills names are forbidden",
            "virtualTeams are optional and must contain 2-12 known directories from at least two sourceKey values",
            "removed skills cannot be virtual team members",
            "when cachedSummary is present, treat it as the previously validated summary for the exact current content hash",
            "virtualTeams replace the existingVirtualTeams supplied for this scan scope",
            "do not put a same-upstream group in virtualTeams",
            "capabilities must contain 1-12 short items",
            "do not return categories, platform tags, or capability-domain classifications"
        ],
        "requiredUpstreamTeams": required_groups,
        "existingVirtualTeams": existing_virtual_groups,
        "skills": prompt_skills,
        "outputContract": output_contract
    });
    let uncached_prompt_value = json!({
        "task": "Summarize every supplied Skill exactly once. Name every required upstream team exactly once. Reevaluate supplied existing virtual teams and suggest zero or more useful cross-upstream virtual teams.",
        "rules": [
            "skills must contain exactly the supplied directories",
            "upstreamTeams must contain exactly the required upstream keys",
            "upstreamTeams[].name and skillName must describe the shared product or business domain; generic repository, CLI, tools, or skills names are forbidden",
            "virtualTeams are optional and must contain 2-12 known directories from at least two sourceKey values",
            "removed skills cannot be virtual team members",
            "when cachedSummary is present, treat it as the previously validated summary for the exact current content hash",
            "virtualTeams replace the existingVirtualTeams supplied for this scan scope",
            "do not put a same-upstream group in virtualTeams",
            "capabilities must contain 1-12 short items",
            "do not return categories, platform tags, or capability-domain classifications"
        ],
        "requiredUpstreamTeams": required_groups,
        "existingVirtualTeams": existing_virtual_groups,
        "skills": uncached_prompt_skills,
        "outputContract": output_contract
    });
    let user_prompt =
        serde_json::to_string(&prompt_value).context("serialize Skills scan prompt")?;
    let uncached_user_prompt = serde_json::to_string(&uncached_prompt_value)
        .context("serialize uncached Skills scan prompt")?;
    let input_chars = SYSTEM_PROMPT.chars().count() + user_prompt.chars().count();
    let uncached_input_chars = SYSTEM_PROMPT.chars().count() + uncached_user_prompt.chars().count();
    let estimated_input_tokens =
        u64::try_from(input_chars.div_ceil(4)).context("Skills scan token estimate overflow")?;
    let estimated_uncached_input_tokens = u64::try_from(uncached_input_chars.div_ceil(4))
        .context("uncached Skills scan token estimate overflow")?;
    let estimated_saved_tokens =
        estimated_uncached_input_tokens.saturating_sub(estimated_input_tokens);
    let cached_skill_count = cached_summaries.len();
    let risk_summary = summarize_risks(&risk_findings);
    let estimated_input_cost = estimate_cost(
        estimated_input_tokens,
        config.input_price_per_million.as_deref(),
    )?;
    let manifests: Vec<SkillScanFile> = accepted_files
        .iter()
        .map(|file| file.manifest.clone())
        .collect();
    let manifest_json = serde_json::to_string(&manifests).context("serialize scan manifest")?;
    let mut manifest_hasher = Sha256::new();
    manifest_hasher.update(config.app_type.as_bytes());
    manifest_hasher.update([0]);
    manifest_hasher.update(config.provider_id.as_bytes());
    manifest_hasher.update([0]);
    manifest_hasher.update(config.model_id.as_bytes());
    manifest_hasher.update([0]);
    manifest_hasher.update(config.protocol.as_bytes());
    manifest_hasher.update([0]);
    manifest_hasher.update(batch.after_hash.as_deref().unwrap_or_default().as_bytes());
    manifest_hasher.update([0]);
    manifest_hasher.update(SYSTEM_PROMPT.as_bytes());
    manifest_hasher.update([0]);
    manifest_hasher.update(user_prompt.as_bytes());
    let manifest_hash = format!("{:x}", manifest_hasher.finalize());
    let provider_summary = SkillScanProviderSummary {
        app_type: config.app_type.clone(),
        provider_id: config.provider_id.clone(),
        provider_name,
        model_id: config.model_id.clone(),
        protocol: config.protocol.clone(),
    };
    let preflight = SkillScanPreflight {
        batch_id: batch.id,
        provider: provider_summary,
        manifest_hash,
        files: manifests,
        skipped_files,
        skills: input_summaries,
        input_chars,
        estimated_input_tokens,
        estimated_uncached_input_tokens,
        estimated_saved_tokens,
        cached_skill_count,
        risk_summary,
        risk_findings,
        input_price_per_million: config.input_price_per_million,
        estimated_input_cost,
    };
    let mut reconciled_virtual_team_ids = reconciled_virtual_teams
        .iter()
        .map(|team| team.id.clone())
        .collect::<Vec<_>>();
    reconciled_virtual_team_ids.sort();
    Ok(PreparedScan {
        preflight,
        manifest_json,
        user_prompt,
        source_by_directory,
        required_upstream_teams,
        reconciled_virtual_team_ids,
        content_hash_by_directory,
        model_key,
    })
}

fn prompt_skill_value(
    skill: &SkillScanInputSummary,
    accepted_files: &[PreparedFile],
    cache: Option<&SkillSummaryCacheRecord>,
) -> Value {
    let files = if cache.is_some() {
        Vec::new()
    } else {
        accepted_files
            .iter()
            .filter(|file| file.manifest.skill_directory == skill.directory)
            .map(|file| {
                json!({
                    "path": file.manifest.path,
                    "mode": file.manifest.mode,
                    "content": file.content,
                })
            })
            .collect()
    };
    let cached_summary = cache.map(|record| {
        json!({
            "name": record.name,
            "summary": record.summary,
            "capabilities": record.capabilities,
        })
    });
    json!({
        "directory": skill.directory,
        "sourceKey": skill.source_key,
        "changeKinds": skill.change_kinds,
        "removed": skill.removed,
        "contentHash": skill.content_hash,
        "cachedSummary": cached_summary,
        "files": files,
    })
}

fn has_skill_document(path: &Path) -> bool {
    fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .any(|entry| {
            let path = entry.path();
            path.is_file() && is_skill_document_path(&path)
        })
}

fn build_required_upstream_teams(
    skills: &[SkillScanInputSummary],
    affected_source_keys: &HashSet<String>,
    existing_members_by_upstream: &HashMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for skill in skills {
        if affected_source_keys.contains(&skill.source_key)
            && skill.source_key.starts_with("github:")
            && !skill.removed
        {
            groups
                .entry(skill.source_key.clone())
                .or_default()
                .push(skill.directory.clone());
        }
    }
    for members in groups.values_mut() {
        members.sort();
        members.dedup();
    }
    groups.retain(|source_key, members| {
        members.len() >= 2 || existing_members_by_upstream.contains_key(source_key)
    });
    groups
}

fn affected_virtual_teams<'a>(
    teams: &'a [ExistingVirtualTeam],
    directly_affected: &BTreeSet<String>,
) -> Vec<&'a ExistingVirtualTeam> {
    teams
        .iter()
        .filter(|team| {
            team.member_directories
                .iter()
                .any(|directory| directly_affected.contains(directory))
        })
        .collect()
}

fn valid_directory(directory: &str) -> bool {
    let mut components = Path::new(directory).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn skill_change_directories(change: &SkillChange) -> Vec<(&str, bool)> {
    let current = change
        .skill
        .as_deref()
        .filter(|value| valid_directory(value));
    let previous = change
        .previous_skill
        .as_deref()
        .filter(|value| valid_directory(value) && Some(*value) != current);
    current
        .map(|directory| (directory, false))
        .into_iter()
        .chain(previous.map(|directory| (directory, true)))
        .collect()
}

fn safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn is_skill_document_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
}

fn is_archived_skill_document_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("instructions.md"))
}

fn logical_scan_path(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .map(|relative| format!("skills/{}", relative.to_string_lossy().replace('\\', "/")))
}

fn read_scan_file(
    path: &Path,
    canonical_home: &Path,
    skill_directory: &str,
    logical_path: &str,
) -> Result<PreparedFile> {
    let metadata = fs::metadata(path).context("cannot read file metadata")?;
    if !metadata.is_file() {
        bail!("not a regular file");
    }
    if metadata.len() > MAX_SCAN_FILE_BYTES {
        bail!("file exceeds the 256 KiB scan limit");
    }
    let canonical = path.canonicalize().context("cannot resolve file path")?;
    if !canonical.starts_with(canonical_home) {
        bail!("resolved path is outside the user profile");
    }
    let bytes = fs::read(&canonical).context("cannot read file")?;
    let raw_content = String::from_utf8(bytes.clone()).context("file is not UTF-8 text")?;
    let is_skill_document = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.eq_ignore_ascii_case("SKILL.md") || name.eq_ignore_ascii_case("instructions.md")
        });
    let (mode, content) = if is_skill_document {
        ("summary", compact_skill_document(&raw_content)?)
    } else {
        ("full", raw_content)
    };
    let chars = content.chars().count();
    Ok(PreparedFile {
        manifest: SkillScanFile {
            path: logical_path.to_string(),
            skill_directory: skill_directory.to_string(),
            mode: mode.to_string(),
            bytes: u64::try_from(bytes.len()).context("file size overflow")?,
            chars,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        },
        content,
    })
}

fn compact_skill_document(content: &str) -> Result<String> {
    let content = content.trim_start_matches('\u{feff}');
    let parts = content.splitn(3, "---").collect::<Vec<_>>();
    let (frontmatter, body) = if parts.len() == 3 && parts[0].trim().is_empty() {
        (parts[1].trim(), parts[2].trim())
    } else {
        ("", content.trim())
    };
    let metadata = serde_yaml::from_str::<CompactSkillMetadata>(frontmatter).unwrap_or_default();
    let name = metadata
        .name
        .map(|value| compact_text(&value, MAX_SKILL_METADATA_CHARS));
    let description = metadata
        .description
        .map(|value| compact_text(&value, MAX_SKILL_METADATA_CHARS));
    let headings = body
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let heading = line.strip_prefix('#')?.trim_start_matches('#').trim();
            (!heading.is_empty()).then(|| compact_text(heading, MAX_HEADING_CHARS))
        })
        .take(MAX_SKILL_HEADINGS)
        .collect::<Vec<_>>();
    let body_excerpt = compact_text(body, MAX_SKILL_BODY_EXCERPT_CHARS);

    serde_json::to_string(&json!({
        "frontmatter": {
            "name": name,
            "description": description,
        },
        "headings": headings,
        "bodyExcerpt": body_excerpt,
    }))
    .context("serialize compact Skill summary")
}

fn compact_text(value: &str, max_chars: usize) -> String {
    value.trim().chars().take(max_chars).collect()
}

fn estimate_cost(tokens: u64, price: Option<&str>) -> Result<Option<String>> {
    let Some(price) = normalize_price(price)? else {
        return Ok(None);
    };
    let price = Decimal::from_str(&price)?;
    let cost = Decimal::from(tokens) * price / Decimal::from(1_000_000u64);
    Ok(Some(cost.normalize().to_string()))
}

fn openai_chat_url(base_url: &str, is_full_url: bool) -> Result<Url> {
    let base_url = base_url.trim().trim_end_matches('/');
    if base_url.is_empty() {
        bail!("Skills scan provider has no base URL");
    }
    let url = if base_url.ends_with("/chat/completions") {
        base_url.to_string()
    } else if is_full_url {
        bail!("Full Skills scan URL must end with /chat/completions");
    } else if base_url.ends_with("/v1") {
        format!("{base_url}/chat/completions")
    } else {
        format!("{base_url}/v1/chat/completions")
    };
    let parsed = Url::parse(&url).context("invalid Skills scan provider URL")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!("Skills scan provider URL must use HTTP or HTTPS");
    }
    Ok(parsed)
}

async fn request_openai_chat(
    base_url: &str,
    api_key: &str,
    is_full_url: bool,
    model_id: &str,
    user_prompt: &str,
) -> Result<String> {
    let url = openai_chat_url(base_url, is_full_url)?;
    let request_body = json!({
        "model": model_id,
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": user_prompt }
        ],
        "stream": false,
        "temperature": 0.1
    });
    let response = crate::proxy::http_client::get()
        .post(url)
        .bearer_auth(api_key)
        .json(&request_body)
        .timeout(Duration::from_secs(SCAN_TIMEOUT_SECS))
        .send()
        .await
        .context("Skills scan request failed")?;
    let status = response.status();
    let body = response.text().await.context("read Skills scan response")?;
    if !status.is_success() {
        let truncated: String = body.chars().take(2048).collect();
        bail!("Skills scan provider returned HTTP {status}: {truncated}");
    }
    let value: Value =
        serde_json::from_str(&body).context("parse Skills scan provider response")?;
    extract_chat_content(&value)
}

fn extract_chat_content(value: &Value) -> Result<String> {
    let content = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .ok_or_else(|| anyhow!("Skills scan response has no assistant content"))?;
    if let Some(text) = content.as_str() {
        if !text.trim().is_empty() {
            return Ok(text.to_string());
        }
    }
    if let Some(parts) = content.as_array() {
        let text = parts
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| part.as_str())
            })
            .collect::<Vec<_>>()
            .join("");
        if !text.trim().is_empty() {
            return Ok(text);
        }
    }
    bail!("Skills scan assistant content is empty")
}

fn normalize_response(
    response_text: String,
    prepared: &PreparedScan,
) -> Result<(Vec<ScannedSkillSummary>, Vec<ExpertTeamSuggestion>)> {
    let json_text = extract_json_object(&response_text)?;
    let response: RawScanResponse =
        serde_json::from_str(json_text).context("validate Skills scan JSON")?;

    let expected_directories: BTreeSet<String> = prepared
        .preflight
        .skills
        .iter()
        .map(|skill| skill.directory.clone())
        .collect();
    let active_directories: BTreeSet<String> = prepared
        .preflight
        .skills
        .iter()
        .filter(|skill| !skill.removed)
        .map(|skill| skill.directory.clone())
        .collect();
    let actual_directories: BTreeSet<String> = response
        .skills
        .iter()
        .map(|skill| skill.directory.clone())
        .collect();
    if response.skills.len() != actual_directories.len()
        || actual_directories != expected_directories
    {
        bail!("Skills scan result directories do not match the preview");
    }

    let mut skills = Vec::new();
    for skill in response.skills {
        validate_text("Skill name", &skill.name, 100)?;
        validate_text("Skill summary", &skill.summary, 400)?;
        if skill.capabilities.is_empty() || skill.capabilities.len() > 12 {
            bail!("Skill capabilities must contain 1-12 items");
        }
        let mut capability_set = HashSet::new();
        for capability in &skill.capabilities {
            validate_text("Skill capability", capability, 100)?;
            if !capability_set.insert(capability.trim().to_string()) {
                bail!("Skill capabilities contain duplicates");
            }
        }
        let source_key = prepared
            .source_by_directory
            .get(&skill.directory)
            .cloned()
            .ok_or_else(|| anyhow!("Skills scan returned an unknown directory"))?;
        skills.push(ScannedSkillSummary {
            directory: skill.directory,
            name: skill.name.trim().to_string(),
            summary: skill.summary.trim().to_string(),
            capabilities: skill
                .capabilities
                .into_iter()
                .map(|value| value.trim().to_string())
                .collect(),
            source_key,
        });
    }
    skills.sort_by(|left, right| left.directory.cmp(&right.directory));

    let expected_upstreams: BTreeSet<String> =
        prepared.required_upstream_teams.keys().cloned().collect();
    let actual_upstreams: BTreeSet<String> = response
        .upstream_teams
        .iter()
        .map(|team| team.upstream_key.clone())
        .collect();
    if response.upstream_teams.len() != actual_upstreams.len()
        || actual_upstreams != expected_upstreams
    {
        bail!("Skills scan upstream teams do not match the required groups");
    }

    let mut teams = Vec::new();
    for team in response.upstream_teams {
        validate_aggregate_skill_name(&team.skill_name)?;
        validate_text("Expert team name", &team.name, 100)?;
        validate_text("Expert team description", &team.description, 500)?;
        let members = prepared
            .required_upstream_teams
            .get(&team.upstream_key)
            .cloned()
            .ok_or_else(|| anyhow!("Skills scan returned an unknown upstream team"))?;
        teams.push(ExpertTeamSuggestion {
            id: suggestion_id("upstream", &team.upstream_key, &members),
            kind: "upstream".to_string(),
            upstream_key: Some(team.upstream_key.clone()),
            skill_name: Some(team.skill_name.trim().to_string()),
            name: team.name.trim().to_string(),
            description: team.description.trim().to_string(),
            categories: Vec::new(),
            member_directories: members,
            reason: format!("Members share the same upstream: {}", team.upstream_key),
            changes_skill_directories: true,
        });
    }

    if response.virtual_teams.len() > 8 {
        bail!("Skills scan returned too many virtual teams");
    }
    let mut virtual_fingerprints = HashSet::new();
    for team in response.virtual_teams {
        validate_text("Expert team name", &team.name, 100)?;
        validate_text("Expert team description", &team.description, 500)?;
        validate_text("Expert team reason", &team.reason, 500)?;
        let mut members = team.member_directories;
        members.sort();
        members.dedup();
        if !(2..=12).contains(&members.len()) {
            bail!("A virtual expert team must contain 2-12 unique members");
        }
        if members
            .iter()
            .any(|member| !active_directories.contains(member))
        {
            bail!("A virtual expert team contains an unknown or removed Skill");
        }
        let source_keys: HashSet<&str> = members
            .iter()
            .filter_map(|member| prepared.source_by_directory.get(member).map(String::as_str))
            .collect();
        if source_keys.len() < 2 {
            bail!("A virtual expert team must span at least two upstreams");
        }
        let fingerprint = members.join("\n");
        if !virtual_fingerprints.insert(fingerprint.clone()) {
            bail!("Skills scan returned duplicate virtual teams");
        }
        teams.push(ExpertTeamSuggestion {
            id: suggestion_id("virtual", &team.name, &members),
            kind: "virtual".to_string(),
            upstream_key: None,
            skill_name: None,
            name: team.name.trim().to_string(),
            description: team.description.trim().to_string(),
            categories: Vec::new(),
            member_directories: members,
            reason: team.reason.trim().to_string(),
            changes_skill_directories: false,
        });
    }
    teams.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok((skills, teams))
}

fn extract_json_object(value: &str) -> Result<&str> {
    let trimmed = value.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return Ok(trimmed);
    }
    let start = trimmed
        .find('{')
        .ok_or_else(|| anyhow!("Skills scan output is not a JSON object"))?;
    let end = trimmed
        .rfind('}')
        .ok_or_else(|| anyhow!("Skills scan output is not a JSON object"))?;
    if end <= start {
        bail!("Skills scan output is not a JSON object");
    }
    Ok(&trimmed[start..=end])
}

pub(crate) fn validate_aggregate_skill_name(value: &str) -> Result<()> {
    let value = value.trim();
    validate_text("Aggregate Skill name", value, 63)?;
    if !value.ends_with("-expert")
        || value != value.to_ascii_lowercase()
        || value.split('-').any(|segment| {
            segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        bail!("Aggregate Skill name must be lowercase kebab-case and end in -expert");
    }
    if matches!(
        value,
        "cli-expert"
            | "repo-expert"
            | "repository-expert"
            | "skill-expert"
            | "skills-expert"
            | "tool-expert"
            | "tools-expert"
    ) {
        bail!("Aggregate Skill name must describe a product or business domain");
    }
    Ok(())
}

fn validate_text(label: &str, value: &str, max_chars: usize) -> Result<()> {
    let value = value.trim();
    if value.is_empty() {
        bail!("{label} cannot be empty");
    }
    if value.chars().count() > max_chars {
        bail!("{label} exceeds {max_chars} characters");
    }
    Ok(())
}

pub(crate) fn normalize_team_categories(values: &[String]) -> Result<Vec<String>> {
    let values = if values.is_empty() {
        vec!["other".to_string()]
    } else {
        values.to_vec()
    };
    if !(1..=3).contains(&values.len()) {
        bail!("Expert team categories must contain 1-3 items");
    }

    let mut normalized = Vec::with_capacity(values.len());
    for value in values {
        let category = value.trim().to_ascii_lowercase();
        if !LEGACY_EXPERT_TEAM_CATEGORY_IDS.contains(&category.as_str()) {
            bail!("Unknown expert team category: {category}");
        }
        if normalized.iter().any(|existing| existing == &category) {
            bail!("Expert team categories contain duplicates");
        }
        normalized.push(category);
    }
    Ok(normalized)
}

fn suggestion_id(kind: &str, key: &str, members: &[String]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    hasher.update([0]);
    hasher.update(key.as_bytes());
    for member in members {
        hasher.update([0]);
        hasher.update(member.as_bytes());
    }
    let digest = format!("{:x}", hasher.finalize());
    format!("team-{}", &digest[..20])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_config(enabled: bool, app_type: &str) -> SkillScanConfig {
        SkillScanConfig {
            enabled,
            app_type: app_type.to_string(),
            provider_id: if enabled {
                "provider".to_string()
            } else {
                String::new()
            },
            model_id: if enabled {
                "model".to_string()
            } else {
                String::new()
            },
            protocol: "openai_chat".to_string(),
            input_price_per_million: None,
            updated_at: 0,
        }
    }

    fn prepared_for_validation() -> PreparedScan {
        PreparedScan {
            preflight: SkillScanPreflight {
                batch_id: "batch-1".to_string(),
                provider: SkillScanProviderSummary {
                    app_type: "codex".to_string(),
                    provider_id: "provider".to_string(),
                    provider_name: "Provider".to_string(),
                    model_id: "model".to_string(),
                    protocol: "openai_chat".to_string(),
                },
                manifest_hash: "hash".to_string(),
                files: vec![],
                skipped_files: vec![],
                skills: vec![
                    SkillScanInputSummary {
                        directory: "skill-a".to_string(),
                        source_key: "github:owner/repo".to_string(),
                        change_kinds: vec!["added".to_string()],
                        removed: false,
                        content_hash: None,
                        cached_summary: false,
                    },
                    SkillScanInputSummary {
                        directory: "skill-b".to_string(),
                        source_key: "github:owner/repo".to_string(),
                        change_kinds: vec![],
                        removed: false,
                        content_hash: None,
                        cached_summary: false,
                    },
                    SkillScanInputSummary {
                        directory: "skill-c".to_string(),
                        source_key: "github:other/repo".to_string(),
                        change_kinds: vec!["modified".to_string()],
                        removed: false,
                        content_hash: None,
                        cached_summary: false,
                    },
                ],
                input_chars: 0,
                estimated_input_tokens: 0,
                estimated_uncached_input_tokens: 0,
                estimated_saved_tokens: 0,
                cached_skill_count: 0,
                risk_summary: SkillRiskSummary::default(),
                risk_findings: Vec::new(),
                input_price_per_million: None,
                estimated_input_cost: None,
            },
            manifest_json: "[]".to_string(),
            user_prompt: String::new(),
            source_by_directory: HashMap::from([
                ("skill-a".to_string(), "github:owner/repo".to_string()),
                ("skill-b".to_string(), "github:owner/repo".to_string()),
                ("skill-c".to_string(), "github:other/repo".to_string()),
            ]),
            required_upstream_teams: BTreeMap::from([(
                "github:owner/repo".to_string(),
                vec!["skill-a".to_string(), "skill-b".to_string()],
            )]),
            reconciled_virtual_team_ids: Vec::new(),
            content_hash_by_directory: HashMap::new(),
            model_key: "codex:provider:model:openai_chat".to_string(),
        }
    }

    #[test]
    fn cached_summary_replaces_skill_file_contents_in_prompt() {
        let skill = SkillScanInputSummary {
            directory: "cached-skill".to_string(),
            source_key: "github:owner/repo".to_string(),
            change_kinds: vec!["modified".to_string()],
            removed: false,
            content_hash: Some("content-hash".to_string()),
            cached_summary: true,
        };
        let files = vec![PreparedFile {
            manifest: SkillScanFile {
                path: "cached-skill/SKILL.md".to_string(),
                skill_directory: "cached-skill".to_string(),
                mode: "full".to_string(),
                bytes: 18,
                chars: 18,
                sha256: "file-hash".to_string(),
            },
            content: "private file body".to_string(),
        }];
        let cache = SkillSummaryCacheRecord {
            content_hash: "content-hash".to_string(),
            prompt_version: SKILL_SUMMARY_PROMPT_VERSION,
            model_key: "codex:provider:model:openai_chat".to_string(),
            name: "Cached Skill".to_string(),
            summary: "Cached routing summary".to_string(),
            capabilities: vec!["cached capability".to_string()],
            created_at: 10,
            updated_at: 10,
        };

        let value = prompt_skill_value(&skill, &files, Some(&cache));
        assert_eq!(value["files"], json!([]));
        assert_eq!(value["cachedSummary"]["name"], "Cached Skill");
        assert_eq!(value["contentHash"], "content-hash");
        assert!(!value.to_string().contains("private file body"));
    }

    #[test]
    fn summary_cache_is_scoped_by_content_prompt_and_model() {
        let db = Database::memory().expect("memory db");
        let record = SkillSummaryCacheRecord {
            content_hash: "content-hash".to_string(),
            prompt_version: SKILL_SUMMARY_PROMPT_VERSION,
            model_key: "codex:provider:model:openai_chat".to_string(),
            name: "Cached Skill".to_string(),
            summary: "Cached routing summary".to_string(),
            capabilities: vec!["cached capability".to_string()],
            created_at: 10,
            updated_at: 10,
        };
        db.save_skill_summary_cache(&record)
            .expect("save summary cache");

        assert_eq!(
            db.get_skill_summary_cache(
                "content-hash",
                SKILL_SUMMARY_PROMPT_VERSION,
                "codex:provider:model:openai_chat",
            )
            .expect("read summary cache"),
            Some(record)
        );
        assert!(db
            .get_skill_summary_cache(
                "other-hash",
                SKILL_SUMMARY_PROMPT_VERSION,
                "codex:provider:model:openai_chat",
            )
            .expect("different hash")
            .is_none());
        assert!(db
            .get_skill_summary_cache(
                "content-hash",
                SKILL_SUMMARY_PROMPT_VERSION + 1,
                "codex:provider:model:openai_chat",
            )
            .expect("different prompt")
            .is_none());
        assert!(db
            .get_skill_summary_cache(
                "content-hash",
                SKILL_SUMMARY_PROMPT_VERSION,
                "claude:provider:model:openai_chat",
            )
            .expect("different model")
            .is_none());
    }

    #[test]
    fn builds_openai_chat_urls_without_double_v1() {
        assert_eq!(
            openai_chat_url("https://example.com/v1", false)
                .expect("url")
                .as_str(),
            "https://example.com/v1/chat/completions"
        );
        assert_eq!(
            openai_chat_url("https://example.com", false)
                .expect("url")
                .as_str(),
            "https://example.com/v1/chat/completions"
        );
        assert!(openai_chat_url("https://example.com/v1/responses", true).is_err());
    }

    #[test]
    fn scan_config_accepts_only_claude_and_codex() {
        assert!(validate_config_shape(&scan_config(true, "claude")).is_ok());
        assert!(validate_config_shape(&scan_config(true, "codex")).is_ok());
        assert!(validate_config_shape(&scan_config(true, "gemini")).is_err());
        assert!(validate_config_shape(&scan_config(false, "codex")).is_ok());
    }

    #[test]
    fn scan_input_keeps_only_skill_documents() {
        assert!(is_skill_document_path(Path::new("SKILL.md")));
        assert!(is_skill_document_path(Path::new("nested/skill/SKILL.md")));
        assert!(!is_skill_document_path(Path::new(
            "members/alpha/instructions.md"
        )));
        assert!(!is_skill_document_path(Path::new(
            "references/catalog.yaml"
        )));
        assert!(!is_skill_document_path(Path::new(
            "references/full-api-guide.md"
        )));
        assert!(!is_skill_document_path(Path::new("assets/template.json")));

        assert!(is_archived_skill_document_path(Path::new(
            "members/alpha/instructions.md"
        )));
    }

    #[test]
    fn long_skill_document_is_compacted_before_llm_scan() {
        let temp = tempfile::tempdir().expect("tempdir");
        let skill_path = temp.path().join("SKILL.md");
        let long_body = "Detailed implementation guidance. ".repeat(4_000);
        let raw = format!(
            "---\nname: compact-test\ndescription: Routes compact test tasks.\n---\n\n# Compact Test\n\n## Primary capability\n\n{long_body}"
        );
        fs::write(&skill_path, &raw).expect("write Skill");
        let canonical_home = temp.path().canonicalize().expect("canonical tempdir");

        let prepared = read_scan_file(
            &skill_path,
            &canonical_home,
            "compact-test",
            "skills/compact-test/SKILL.md",
        )
        .expect("compact Skill");

        assert_eq!(prepared.manifest.mode, "summary");
        assert_eq!(prepared.manifest.bytes, raw.len() as u64);
        assert!(prepared.manifest.chars < 8_000);
        assert!(prepared.content.contains("compact-test"));
        assert!(prepared.content.contains("Routes compact test tasks"));
        assert!(prepared.content.contains("Primary capability"));
        assert!(!prepared.content.contains(&long_body));
    }

    #[test]
    fn provider_default_model_reuses_agent_configuration() {
        let claude = crate::provider::Provider::with_id(
            "claude-provider".to_string(),
            "Claude Provider".to_string(),
            json!({"env": {"ANTHROPIC_MODEL": " claude-sonnet-4-5 "}}),
            None,
        );
        let codex = crate::provider::Provider::with_id(
            "codex-provider".to_string(),
            "Codex Provider".to_string(),
            json!({"config": "model = \"gpt-5.4\"\nmodel_provider = \"custom\""}),
            None,
        );

        assert_eq!(
            provider_default_model(&claude, &AppType::Claude).as_deref(),
            Some("claude-sonnet-4-5")
        );
        assert_eq!(
            provider_default_model(&codex, &AppType::Codex).as_deref(),
            Some("gpt-5.4")
        );
        assert_eq!(provider_default_model(&claude, &AppType::Gemini), None);
    }

    #[test]
    fn expert_team_categories_are_normalized_and_bounded() {
        assert_eq!(
            normalize_team_categories(&["Engineering".to_string(), "office-suite".to_string(),])
                .expect("valid categories"),
            vec!["engineering".to_string(), "office-suite".to_string()]
        );
        assert_eq!(
            normalize_team_categories(&[]).expect("legacy response fallback"),
            vec!["other".to_string()]
        );
        assert!(normalize_team_categories(&["unknown".to_string()]).is_err());
        assert!(normalize_team_categories(&["feishu".to_string()]).is_err());
        assert!(normalize_team_categories(&[
            "engineering".to_string(),
            "data-ai".to_string(),
            "content".to_string(),
            "other".to_string(),
        ])
        .is_err());
    }

    #[test]
    fn strict_scan_result_accepts_same_upstream_and_virtual_teams() {
        let response = serde_json::json!({
            "skills": [
                {"directory":"skill-a","name":"A","summary":"A summary","capabilities":["alpha"]},
                {"directory":"skill-b","name":"B","summary":"B summary","capabilities":["beta"]},
                {"directory":"skill-c","name":"C","summary":"C summary","capabilities":["gamma"]}
            ],
            "upstreamTeams": [
                {"upstreamKey":"github:owner/repo","skillName":"product-expert","name":"Product experts","description":"A and B capabilities"}
            ],
            "virtualTeams": [
                {"name":"Mixed experts","description":"A and C workflow","memberDirectories":["skill-a","skill-c"],"reason":"Complementary capabilities"}
            ]
        })
        .to_string();
        let (skills, teams) =
            normalize_response(response, &prepared_for_validation()).expect("valid response");
        assert_eq!(skills.len(), 3);
        assert_eq!(teams.len(), 2);
        assert!(teams.iter().any(|team| team.kind == "upstream"));
        assert!(teams.iter().any(|team| team.kind == "virtual"));
    }

    #[test]
    fn strict_scan_result_rejects_generic_aggregate_skill_name() {
        let response = serde_json::json!({
            "skills": [
                {"directory":"skill-a","name":"A","summary":"A summary","capabilities":["alpha"]},
                {"directory":"skill-b","name":"B","summary":"B summary","capabilities":["beta"]},
                {"directory":"skill-c","name":"C","summary":"C summary","capabilities":["gamma"]}
            ],
            "upstreamTeams": [
                {"upstreamKey":"github:owner/repo","skillName":"cli-expert","name":"CLI experts","description":"A and B capabilities"}
            ],
            "virtualTeams": []
        })
        .to_string();

        let error = normalize_response(response, &prepared_for_validation())
            .expect_err("generic aggregate name rejected");
        assert!(error.to_string().contains("product or business domain"));
    }

    #[test]
    fn strict_scan_result_rejects_unknown_member() {
        let response = serde_json::json!({
            "skills": [
                {"directory":"skill-a","name":"A","summary":"A summary","capabilities":["alpha"]},
                {"directory":"skill-b","name":"B","summary":"B summary","capabilities":["beta"]},
                {"directory":"skill-c","name":"C","summary":"C summary","capabilities":["gamma"]}
            ],
            "upstreamTeams": [
                {"upstreamKey":"github:owner/repo","skillName":"product-expert","name":"Product experts","description":"A and B capabilities"}
            ],
            "virtualTeams": [
                {"name":"Bad team","description":"Invalid","memberDirectories":["skill-a","missing"],"reason":"Invalid member"}
            ]
        })
        .to_string();
        assert!(normalize_response(response, &prepared_for_validation()).is_err());
    }

    #[test]
    fn existing_upstream_team_is_kept_when_only_one_member_remains() {
        let skills = vec![SkillScanInputSummary {
            directory: "skill-a".to_string(),
            source_key: "github:owner/repo".to_string(),
            change_kinds: vec!["modified".to_string()],
            removed: false,
            content_hash: None,
            cached_summary: false,
        }];
        let affected = HashSet::from(["github:owner/repo".to_string()]);
        let existing = HashMap::from([(
            "github:owner/repo".to_string(),
            vec!["skill-a".to_string(), "skill-b".to_string()],
        )]);

        assert_eq!(
            build_required_upstream_teams(&skills, &affected, &existing),
            BTreeMap::from([("github:owner/repo".to_string(), vec!["skill-a".to_string()],)])
        );
        assert!(build_required_upstream_teams(&skills, &affected, &HashMap::new()).is_empty());
    }

    #[test]
    fn rename_marks_the_previous_directory_as_removed() {
        let change = SkillChange {
            kind: "renamed".to_string(),
            skill: Some("new-name".to_string()),
            previous_skill: Some("old-name".to_string()),
            changed_files: Vec::new(),
        };

        assert_eq!(
            skill_change_directories(&change),
            vec![("new-name", false), ("old-name", true)]
        );
    }

    #[test]
    fn virtual_team_scope_is_direct_and_not_transitive() {
        let teams = vec![
            ExistingVirtualTeam {
                id: "team-a".to_string(),
                name: "A".to_string(),
                description: "A".to_string(),
                member_directories: vec!["skill-a".to_string(), "skill-b".to_string()],
            },
            ExistingVirtualTeam {
                id: "team-b".to_string(),
                name: "B".to_string(),
                description: "B".to_string(),
                member_directories: vec!["skill-b".to_string(), "skill-c".to_string()],
            },
        ];
        let affected = BTreeSet::from(["skill-a".to_string()]);

        let selected = affected_virtual_teams(&teams, &affected);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, "team-a");
    }

    #[test]
    fn strict_scan_result_rejects_removed_virtual_member() {
        let mut prepared = prepared_for_validation();
        prepared.preflight.skills[0].removed = true;
        let response = serde_json::json!({
            "skills": [
                {"directory":"skill-a","name":"A","summary":"A summary","capabilities":["alpha"]},
                {"directory":"skill-b","name":"B","summary":"B summary","capabilities":["beta"]},
                {"directory":"skill-c","name":"C","summary":"C summary","capabilities":["gamma"]}
            ],
            "upstreamTeams": [
                {"upstreamKey":"github:owner/repo","skillName":"product-expert","name":"Product experts","description":"A and B capabilities"}
            ],
            "virtualTeams": [
                {"name":"Stale team","description":"Contains removed member","memberDirectories":["skill-a","skill-c"],"reason":"Was previously useful"}
            ]
        })
        .to_string();

        let error = normalize_response(response, &prepared).expect_err("removed member rejected");
        assert!(error.to_string().contains("unknown or removed Skill"));
    }
}
