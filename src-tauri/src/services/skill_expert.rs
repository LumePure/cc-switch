//! Expert-team persistence and same-upstream aggregate Skill projection.

use crate::app_config::{InstalledSkill, SkillApps};
use crate::config::{get_app_config_dir, get_home_dir};
use crate::database::{
    Database, SkillExpertRevisionWrite, SkillExpertTeamMemberRecord, SkillExpertTeamRecord,
};
use crate::services::skill::{
    read_agents_skill_sources, skill_state_write_guard, DiscoverableSkill, SkillRepo, SkillService,
    SkillSourceInfo,
};
use crate::services::skill_classification::{self, SkillClassification};
use crate::services::skill_scan::{
    get_review, normalize_team_categories, validate_aggregate_skill_name, ExpertTeamSuggestion,
    ScannedSkillSummary, SkillScanReview,
};
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use uuid::Uuid;

const MAX_AGGREGATE_FILES: u64 = 20_000;
const MAX_AGGREGATE_BYTES: u64 = 256 * 1024 * 1024;
const AGGREGATE_CATALOG_PATH: &str = "references/catalog.yaml";

static EXPERT_APPLY_LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApplySkillExpertTeamsRequest {
    pub batch_id: String,
    pub selected_team_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApplySkillExpertTeamsResult {
    pub teams: Vec<SkillExpertTeam>,
    pub projection_directories: Vec<String>,
    pub backup_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillExpertTeamMember {
    pub skill_directory: String,
    pub skill_name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instruction_path: Option<String>,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillExpertTeam {
    pub id: String,
    pub name: String,
    pub description: String,
    pub categories: Vec<String>,
    pub classification: SkillClassification,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection_directory: Option<String>,
    pub status: String,
    pub members: Vec<SkillExpertTeamMember>,
    pub insights: SkillExpertTeamInsights,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSkillExpertTeamRequest {
    pub team_id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_directories: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MergeSkillExpertTeamsRequest {
    pub team_ids: Vec<String>,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SplitSkillExpertTeamRequest {
    pub team_id: String,
    pub member_directories: Vec<String>,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillExpertTeamRevision {
    pub revision: i64,
    pub operation: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillExpertTeamHealthIssue {
    pub code: String,
    pub severity: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_directory: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillExpertTeamContextBudget {
    pub catalog_tokens: u64,
    pub all_member_tokens: u64,
    pub routed_peak_tokens: u64,
    pub estimated_saved_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillExpertTeamRoute {
    pub skill_directory: String,
    pub skill_name: String,
    pub description: String,
    pub capabilities: Vec<String>,
    pub instruction_path: String,
    pub estimated_tokens: u64,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillExpertTeamInsights {
    pub health_status: String,
    pub health_issues: Vec<SkillExpertTeamHealthIssue>,
    pub context_budget: SkillExpertTeamContextBudget,
    pub routes: Vec<SkillExpertTeamRoute>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillExpertTeamSnapshot {
    version: u8,
    team: SkillExpertTeamRecord,
    members: Vec<SkillExpertTeamMemberRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aggregate_skill: Option<InstalledSkill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    projection_backup_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AggregateCatalog<'a> {
    version: u8,
    team: AggregateCatalogTeam<'a>,
    members: Vec<AggregateCatalogMember>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AggregateCatalogTeam<'a> {
    id: &'a str,
    name: &'a str,
    description: &'a str,
    upstream: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AggregateCatalogMember {
    id: String,
    name: String,
    description: String,
    capabilities: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_hash: Option<String>,
    source_tokens: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExistingCatalogMember {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    source_hash: Option<String>,
    #[serde(default)]
    source_tokens: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct ExistingCatalog {
    #[serde(default)]
    members: Vec<ExistingCatalogMember>,
}

#[derive(Debug, Deserialize)]
struct StrictSkillMetadata {
    name: String,
    description: String,
}

struct UpstreamSkillCandidate {
    discovered: DiscoverableSkill,
    source: PathBuf,
    metadata: StrictSkillMetadata,
}

#[derive(Default)]
struct CopyBudget {
    files: u64,
    bytes: u64,
}

struct ProjectionPlan {
    team_record: SkillExpertTeamRecord,
    member_records: Vec<SkillExpertTeamMemberRecord>,
    aggregate_skill: InstalledSkill,
    previous_aggregate_skill: Option<InstalledSkill>,
    member_skills: Vec<InstalledSkill>,
    staging_path: PathBuf,
    final_path: PathBuf,
    agents_final_path: Option<PathBuf>,
    backup_path: PathBuf,
    member_directories: Vec<String>,
    replaced_projection_paths: Vec<PathBuf>,
    operation_id: String,
    parked_paths: Vec<(PathBuf, PathBuf)>,
    activated_paths: Vec<PathBuf>,
}

fn lock_expert_apply() -> Result<MutexGuard<'static, ()>> {
    EXPERT_APPLY_LOCK
        .lock()
        .map_err(|_| anyhow!("Expert team operation lock is poisoned"))
}

pub fn list(db: &Database) -> Result<Vec<SkillExpertTeam>> {
    let records = db.get_all_skill_expert_teams()?;
    records
        .into_iter()
        .map(|team| {
            let classification = db
                .get_skill_classification("expert_team", &team.id)?
                .map(Into::into)
                .unwrap_or_else(|| {
                    skill_classification::unclassified(
                        "expert_team",
                        &team.id,
                        None,
                        team.updated_at,
                    )
                });
            let mut categories = Vec::new();
            if let Some(primary) = &classification.primary_category {
                categories.push(primary.clone());
            }
            categories.extend(classification.secondary_categories.clone());
            let member_records = db.get_skill_expert_team_members(&team.id)?;
            let insights = build_insights(&team, &member_records);
            let members = member_records
                .into_iter()
                .map(|member| SkillExpertTeamMember {
                    skill_directory: member.skill_directory,
                    skill_name: member.skill_name,
                    description: member.description,
                    source_key: member.source_key,
                    instruction_path: member.instruction_path,
                    capabilities: member.capabilities,
                })
                .collect();
            Ok(SkillExpertTeam {
                id: team.id,
                name: team.name,
                description: team.description,
                categories,
                classification,
                kind: team.kind,
                upstream_key: team.upstream_key,
                projection_directory: team.projection_directory,
                status: team.status,
                members,
                insights,
                updated_at: team.updated_at,
            })
        })
        .collect()
}

pub fn member_candidates(db: &Database) -> Result<Vec<SkillExpertTeamMember>> {
    Ok(member_candidate_records(db)?
        .into_values()
        .map(Into::into)
        .collect())
}

pub fn update(db: &Database, request: UpdateSkillExpertTeamRequest) -> Result<SkillExpertTeam> {
    let _operation_lock = lock_expert_apply()?;
    let _state_guard = skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;
    let now = Utc::now().timestamp();
    let mut team = active_team(db, &request.team_id)?;
    let original_team = team.clone();
    let old_members = db.get_skill_expert_team_members(&team.id)?;
    let (name, description) = normalize_team_text(&request.name, &request.description)?;
    team.name = name;
    team.description = description;
    team.updated_at = now;

    if team.kind == "upstream" {
        if let Some(directories) = request.member_directories.as_ref() {
            let requested: BTreeSet<String> = normalize_member_directories(directories)?
                .into_iter()
                .collect();
            let existing: BTreeSet<String> = old_members
                .iter()
                .map(|member| member.skill_directory.clone())
                .collect();
            if requested != existing {
                bail!("Upstream expert-team membership is controlled by its repository");
            }
        }
        return rewrite_upstream_metadata(db, original_team, team, old_members, now);
    }

    let member_directories = request.member_directories.unwrap_or_else(|| {
        old_members
            .iter()
            .map(|member| member.skill_directory.clone())
            .collect()
    });
    let members = select_virtual_members(db, &team.id, &member_directories)?;
    let revision = revision_write(
        &team.id,
        snapshot_json(db, &original_team, &old_members, None)?,
        "edit",
        now,
    );
    db.commit_skill_expert_team_changes(
        std::slice::from_ref(&team),
        &members,
        &[],
        &[revision],
        now,
    )?;
    team_by_id(db, &team.id)
}

pub fn merge_virtual(
    db: &Database,
    request: MergeSkillExpertTeamsRequest,
) -> Result<SkillExpertTeam> {
    let _operation_lock = lock_expert_apply()?;
    let _state_guard = skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;
    let team_ids = normalize_team_ids(&request.team_ids, 2)?;
    let (name, description) = normalize_team_text(&request.name, &request.description)?;
    let now = Utc::now().timestamp();
    let mut member_map = BTreeMap::<String, SkillExpertTeamMemberRecord>::new();
    let mut revisions = Vec::new();
    for team_id in &team_ids {
        let team = active_team(db, team_id)?;
        if team.kind != "virtual" {
            bail!("Only virtual expert teams can be merged");
        }
        let members = db.get_skill_expert_team_members(team_id)?;
        revisions.push(revision_write(
            team_id,
            snapshot_json(db, &team, &members, None)?,
            "merge",
            now,
        ));
        for member in members {
            member_map
                .entry(member.skill_directory.clone())
                .or_insert(member);
        }
    }
    if member_map.len() < 2 {
        bail!("An expert team requires at least two distinct Skills");
    }
    validate_virtual_source_diversity(&member_map.values().cloned().collect::<Vec<_>>())?;
    let team_id = format!("team-{}", Uuid::new_v4().simple());
    let team = SkillExpertTeamRecord {
        id: team_id.clone(),
        name,
        description,
        categories: Vec::new(),
        kind: "virtual".to_string(),
        upstream_key: None,
        projection_directory: None,
        status: "active".to_string(),
        created_at: now,
        updated_at: now,
    };
    let members = reassign_members(&team_id, member_map.into_values().collect());
    db.commit_skill_expert_team_changes(
        std::slice::from_ref(&team),
        &members,
        &team_ids,
        &revisions,
        now,
    )?;
    team_by_id(db, &team_id)
}

pub fn split_virtual(
    db: &Database,
    request: SplitSkillExpertTeamRequest,
) -> Result<Vec<SkillExpertTeam>> {
    let _operation_lock = lock_expert_apply()?;
    let _state_guard = skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;
    let mut team = active_team(db, &request.team_id)?;
    if team.kind != "virtual" {
        bail!("Only virtual expert teams can be split");
    }
    let (name, description) = normalize_team_text(&request.name, &request.description)?;
    let selected: BTreeSet<String> = normalize_member_directories(&request.member_directories)?
        .into_iter()
        .collect();
    let old_members = db.get_skill_expert_team_members(&team.id)?;
    let unknown = selected.iter().any(|directory| {
        !old_members
            .iter()
            .any(|member| member.skill_directory == *directory)
    });
    if unknown {
        bail!("Split selection contains a Skill outside the expert team");
    }
    let (selected_members, remaining_members): (Vec<_>, Vec<_>) = old_members
        .iter()
        .cloned()
        .partition(|member| selected.contains(&member.skill_directory));
    if selected_members.len() < 2 || remaining_members.len() < 2 {
        bail!("Both expert teams must keep at least two Skills after splitting");
    }
    validate_virtual_source_diversity(&selected_members)?;
    validate_virtual_source_diversity(&remaining_members)?;
    let now = Utc::now().timestamp();
    let revision = revision_write(
        &team.id,
        snapshot_json(db, &team, &old_members, None)?,
        "split",
        now,
    );
    team.updated_at = now;
    let new_team_id = format!("team-{}", Uuid::new_v4().simple());
    let new_team = SkillExpertTeamRecord {
        id: new_team_id.clone(),
        name,
        description,
        categories: Vec::new(),
        kind: "virtual".to_string(),
        upstream_key: None,
        projection_directory: None,
        status: "active".to_string(),
        created_at: now,
        updated_at: now,
    };
    let mut members = reassign_members(&team.id, remaining_members);
    members.extend(reassign_members(&new_team_id, selected_members));
    db.commit_skill_expert_team_changes(
        &[team.clone(), new_team],
        &members,
        &[],
        &[revision],
        now,
    )?;
    Ok(vec![
        team_by_id(db, &team.id)?,
        team_by_id(db, &new_team_id)?,
    ])
}

pub fn archive_virtual(db: &Database, team_id: &str) -> Result<()> {
    let _operation_lock = lock_expert_apply()?;
    let _state_guard = skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;
    let team = active_team(db, team_id)?;
    if team.kind != "virtual" {
        bail!("Upstream expert teams must be rebuilt or removed through their source update flow");
    }
    let members = db.get_skill_expert_team_members(team_id)?;
    let now = Utc::now().timestamp();
    let revision = revision_write(
        team_id,
        snapshot_json(db, &team, &members, None)?,
        "archive",
        now,
    );
    db.commit_skill_expert_team_changes(&[], &[], &[team_id.to_string()], &[revision], now)?;
    Ok(())
}

pub fn revisions(db: &Database, team_id: &str) -> Result<Vec<SkillExpertTeamRevision>> {
    if db.get_skill_expert_team(team_id)?.is_none() {
        bail!("Expert team not found: {team_id}");
    }
    Ok(db
        .get_skill_expert_revisions(team_id)?
        .into_iter()
        .map(|record| SkillExpertTeamRevision {
            revision: record.revision,
            operation: record.operation,
            created_at: record.created_at,
        })
        .collect())
}

pub fn restore_revision(db: &Database, team_id: &str, revision: i64) -> Result<SkillExpertTeam> {
    let _operation_lock = lock_expert_apply()?;
    let _state_guard = skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;
    let record = db
        .get_skill_expert_revisions(team_id)?
        .into_iter()
        .find(|record| record.revision == revision)
        .ok_or_else(|| anyhow!("Expert-team revision not found"))?;
    let snapshot: SkillExpertTeamSnapshot =
        serde_json::from_str(&record.snapshot_json).context("parse expert-team revision")?;
    if snapshot.version != 1 || snapshot.team.id != team_id {
        bail!("Expert-team revision does not match the requested team");
    }
    if snapshot.team.kind == "upstream" {
        return restore_upstream_snapshot(db, snapshot);
    }

    let current = db
        .get_skill_expert_team(team_id)?
        .ok_or_else(|| anyhow!("Expert team not found: {team_id}"))?;
    let current_members = db.get_skill_expert_team_members(team_id)?;
    let now = Utc::now().timestamp();
    let current_snapshot = snapshot_json(db, &current, &current_members, None)?;
    let mut restored_team = snapshot.team;
    restored_team.status = "active".to_string();
    restored_team.updated_at = now;
    let restored_members = reassign_members(team_id, snapshot.members);
    db.commit_skill_expert_team_changes(
        std::slice::from_ref(&restored_team),
        &restored_members,
        &[],
        &[revision_write(team_id, current_snapshot, "restore", now)],
        now,
    )?;
    team_by_id(db, team_id)
}

pub async fn rebuild_upstream(
    service: &SkillService,
    db: &std::sync::Arc<Database>,
    team_id: &str,
) -> Result<SkillExpertTeam> {
    let team = active_team(db, team_id)?;
    if team.kind != "upstream" {
        bail!("Only upstream expert teams can be rebuilt from a repository");
    }
    service
        .update_skill(db, &format!("expert:{team_id}"))
        .await?;
    team_by_id(db, team_id)
}

impl From<SkillExpertTeamMemberRecord> for SkillExpertTeamMember {
    fn from(member: SkillExpertTeamMemberRecord) -> Self {
        Self {
            skill_directory: member.skill_directory,
            skill_name: member.skill_name,
            description: member.description,
            source_key: member.source_key,
            instruction_path: member.instruction_path,
            capabilities: member.capabilities,
        }
    }
}

fn active_team(db: &Database, team_id: &str) -> Result<SkillExpertTeamRecord> {
    let team = db
        .get_skill_expert_team(team_id)?
        .ok_or_else(|| anyhow!("Expert team not found: {team_id}"))?;
    if team.status != "active" {
        bail!("Expert team is archived: {team_id}");
    }
    Ok(team)
}

fn team_by_id(db: &Database, team_id: &str) -> Result<SkillExpertTeam> {
    list(db)?
        .into_iter()
        .find(|team| team.id == team_id)
        .ok_or_else(|| anyhow!("Expert team not found after update: {team_id}"))
}

fn normalize_team_text(name: &str, description: &str) -> Result<(String, String)> {
    let name = name.trim();
    let description = description.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        bail!("Expert-team name must contain 1 to 80 printable characters");
    }
    if description.is_empty()
        || description.chars().count() > 500
        || description.chars().any(char::is_control)
    {
        bail!("Expert-team description must contain 1 to 500 printable characters");
    }
    Ok((name.to_string(), description.to_string()))
}

fn normalize_team_ids(team_ids: &[String], minimum: usize) -> Result<Vec<String>> {
    let normalized: BTreeSet<String> = team_ids
        .iter()
        .map(|team_id| team_id.trim())
        .filter(|team_id| !team_id.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if normalized.len() < minimum || normalized.len() != team_ids.len() {
        bail!("Expert-team selection is incomplete or contains duplicates");
    }
    Ok(normalized.into_iter().collect())
}

fn normalize_member_directories(directories: &[String]) -> Result<Vec<String>> {
    let normalized: BTreeSet<String> = directories
        .iter()
        .map(|directory| directory.trim())
        .filter(|directory| !directory.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if normalized.len() != directories.len() {
        bail!("Expert-team members contain blanks or duplicates");
    }
    if normalized
        .iter()
        .any(|directory| !valid_directory(directory))
    {
        bail!("Expert-team member directory is invalid");
    }
    Ok(normalized.into_iter().collect())
}

fn member_candidate_records(
    db: &Database,
) -> Result<BTreeMap<String, SkillExpertTeamMemberRecord>> {
    let mut candidates = BTreeMap::new();
    for team in db.get_all_skill_expert_teams()? {
        for member in db.get_skill_expert_team_members(&team.id)? {
            candidates
                .entry(member.skill_directory.clone())
                .or_insert(member);
        }
    }
    for skill in db.get_all_installed_skills()?.into_values() {
        if skill.id.starts_with("expert:") {
            continue;
        }
        let source_key = match (&skill.repo_owner, &skill.repo_name) {
            (Some(owner), Some(repo)) => Some(format!("github:{owner}/{repo}")),
            _ => None,
        };
        candidates
            .entry(skill.directory.clone())
            .or_insert(SkillExpertTeamMemberRecord {
                team_id: String::new(),
                skill_directory: skill.directory,
                skill_name: skill.name,
                description: skill.description.unwrap_or_default(),
                source_key,
                source_owner: skill.repo_owner,
                source_repo: skill.repo_name,
                source_branch: skill.repo_branch,
                source_skill_path: None,
                instruction_path: None,
                capabilities: Vec::new(),
                sort_index: 0,
            });
    }
    Ok(candidates)
}

fn select_virtual_members(
    db: &Database,
    team_id: &str,
    directories: &[String],
) -> Result<Vec<SkillExpertTeamMemberRecord>> {
    let directories = normalize_member_directories(directories)?;
    if directories.len() < 2 {
        bail!("An expert team requires at least two Skills");
    }
    let candidates = member_candidate_records(db)?;
    let members = directories
        .iter()
        .map(|directory| {
            candidates.get(directory).cloned().ok_or_else(|| {
                anyhow!("Skill is not available for expert-team membership: {directory}")
            })
        })
        .collect::<Result<Vec<_>>>()?;
    validate_virtual_source_diversity(&members)?;
    Ok(reassign_members(team_id, members))
}

fn validate_virtual_source_diversity(members: &[SkillExpertTeamMemberRecord]) -> Result<()> {
    let source_groups = members
        .iter()
        .map(|member| {
            member
                .source_key
                .as_deref()
                .filter(|source| !source.trim().is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("local:{}", member.skill_directory))
        })
        .collect::<BTreeSet<_>>();
    if source_groups.len() < 2 {
        bail!("A virtual expert team requires Skills from at least two sources");
    }
    Ok(())
}

fn reassign_members(
    team_id: &str,
    members: Vec<SkillExpertTeamMemberRecord>,
) -> Vec<SkillExpertTeamMemberRecord> {
    members
        .into_iter()
        .enumerate()
        .map(|(index, mut member)| {
            member.team_id = team_id.to_string();
            member.sort_index = i64::try_from(index).unwrap_or(i64::MAX);
            member
        })
        .collect()
}

fn snapshot_json(
    db: &Database,
    team: &SkillExpertTeamRecord,
    members: &[SkillExpertTeamMemberRecord],
    projection_backup_path: Option<String>,
) -> Result<String> {
    let aggregate_skill = if team.kind == "upstream" {
        db.get_installed_skill(&format!("expert:{}", team.id))?
    } else {
        None
    };
    serde_json::to_string(&SkillExpertTeamSnapshot {
        version: 1,
        team: team.clone(),
        members: members.to_vec(),
        aggregate_skill,
        projection_backup_path,
    })
    .context("serialize expert-team revision")
}

fn revision_write(
    team_id: &str,
    snapshot_json: String,
    operation: &str,
    created_at: i64,
) -> SkillExpertRevisionWrite {
    SkillExpertRevisionWrite {
        team_id: team_id.to_string(),
        snapshot_json,
        operation: operation.to_string(),
        created_at,
    }
}

fn build_insights(
    team: &SkillExpertTeamRecord,
    members: &[SkillExpertTeamMemberRecord],
) -> SkillExpertTeamInsights {
    let ssot_root = SkillService::get_ssot_dir().ok();
    let agents_root = get_home_dir().join(".agents").join("skills");
    let aggregate_root = team.projection_directory.as_ref().and_then(|directory| {
        ssot_root
            .as_ref()
            .map(|root| root.join(directory))
            .filter(|path| path.is_dir())
            .or_else(|| {
                let path = agents_root.join(directory);
                path.is_dir().then_some(path)
            })
    });
    let mut issues = Vec::new();
    if members.is_empty() {
        issues.push(health_issue("no-members", "error", None));
    } else if members.len() == 1 {
        issues.push(health_issue("single-member", "warning", None));
    }
    if team.description.trim().is_empty() {
        issues.push(health_issue("empty-description", "warning", None));
    }
    if team.kind == "upstream" {
        match aggregate_root.as_ref() {
            None => issues.push(health_issue("missing-projection", "error", None)),
            Some(root)
                if validate_catalog_only_aggregate(
                    root,
                    root.file_name()
                        .and_then(|v| v.to_str())
                        .unwrap_or_default(),
                )
                .is_err() =>
            {
                issues.push(health_issue("invalid-projection", "error", None));
            }
            Some(_) => {}
        }
    }

    let mut routes = Vec::new();
    let mut all_member_tokens = 0_u64;
    let mut largest_member_tokens = 0_u64;
    let aggregate_catalog = aggregate_root
        .as_ref()
        .map(|root| read_existing_catalog(root))
        .unwrap_or_default();
    for member in members {
        let (instruction_path, available, estimated_tokens) =
            if let Some(root) = aggregate_root.as_ref() {
                let entry = aggregate_catalog.get(&member.skill_directory);
                (
                    AGGREGATE_CATALOG_PATH.to_string(),
                    root.join(AGGREGATE_CATALOG_PATH).is_file() && entry.is_some(),
                    entry.map(|value| value.source_tokens).unwrap_or_default(),
                )
            } else {
                let relative = format!("{}/SKILL.md", member.skill_directory);
                let absolute = [agents_root.join(&relative)]
                    .into_iter()
                    .chain(ssot_root.as_ref().map(|root| root.join(&relative)))
                    .find(|path| path.is_file())
                    .unwrap_or_else(|| agents_root.join(&relative));
                (
                    relative,
                    absolute.is_file(),
                    estimate_file_tokens(&absolute),
                )
            };
        if !available {
            issues.push(health_issue(
                if aggregate_root.is_some() {
                    "missing-catalog-entry"
                } else {
                    "missing-instructions"
                },
                "warning",
                Some(member.skill_directory.clone()),
            ));
        }
        all_member_tokens = all_member_tokens.saturating_add(estimated_tokens);
        largest_member_tokens = largest_member_tokens.max(estimated_tokens);
        routes.push(SkillExpertTeamRoute {
            skill_directory: member.skill_directory.clone(),
            skill_name: member.skill_name.clone(),
            description: member.description.clone(),
            capabilities: member.capabilities.clone(),
            instruction_path,
            estimated_tokens,
            available,
        });
    }
    let catalog_tokens = aggregate_root
        .as_ref()
        .map(|root| {
            estimate_file_tokens(&root.join("SKILL.md"))
                .saturating_add(estimate_file_tokens(&root.join("references/catalog.yaml")))
        })
        .unwrap_or_else(|| estimate_virtual_catalog_tokens(team, members));
    let routed_peak_tokens = if aggregate_root.is_some() {
        catalog_tokens
    } else {
        catalog_tokens.saturating_add(largest_member_tokens)
    };
    let estimated_saved_tokens = all_member_tokens.saturating_sub(routed_peak_tokens);
    let health_status = if issues.iter().any(|issue| issue.severity == "error") {
        "error"
    } else if issues.is_empty() {
        "healthy"
    } else {
        "warning"
    };
    SkillExpertTeamInsights {
        health_status: health_status.to_string(),
        health_issues: issues,
        context_budget: SkillExpertTeamContextBudget {
            catalog_tokens,
            all_member_tokens,
            routed_peak_tokens,
            estimated_saved_tokens,
        },
        routes,
    }
}

fn health_issue(
    code: &str,
    severity: &str,
    skill_directory: Option<String>,
) -> SkillExpertTeamHealthIssue {
    SkillExpertTeamHealthIssue {
        code: code.to_string(),
        severity: severity.to_string(),
        skill_directory,
    }
}

fn estimate_file_tokens(path: &Path) -> u64 {
    fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len().div_ceil(4))
        .unwrap_or(0)
}

fn estimate_virtual_catalog_tokens(
    team: &SkillExpertTeamRecord,
    members: &[SkillExpertTeamMemberRecord],
) -> u64 {
    let chars = team.name.chars().count()
        + team.description.chars().count()
        + members
            .iter()
            .map(|member| {
                member.skill_name.chars().count()
                    + member.description.chars().count()
                    + member
                        .capabilities
                        .iter()
                        .map(|capability| capability.chars().count())
                        .sum::<usize>()
            })
            .sum::<usize>();
    u64::try_from(chars.div_ceil(4)).unwrap_or(u64::MAX)
}

fn rewrite_upstream_metadata(
    db: &Database,
    original_team: SkillExpertTeamRecord,
    updated_team: SkillExpertTeamRecord,
    members: Vec<SkillExpertTeamMemberRecord>,
    updated_at: i64,
) -> Result<SkillExpertTeam> {
    let aggregate_skill = db
        .get_installed_skill(&format!("expert:{}", original_team.id))?
        .ok_or_else(|| anyhow!("Aggregate Skill is missing for expert team"))?;
    let directory = updated_team
        .projection_directory
        .clone()
        .ok_or_else(|| anyhow!("Upstream expert team has no projection directory"))?;
    if !valid_directory(&directory) {
        bail!("Existing aggregate Skill directory is invalid");
    }
    let upstream_key = updated_team
        .upstream_key
        .clone()
        .ok_or_else(|| anyhow!("Upstream expert team has no upstream key"))?;
    let ssot_root = SkillService::get_ssot_dir()?;
    let agents_root = get_home_dir().join(".agents").join("skills");
    fs::create_dir_all(&ssot_root)?;
    fs::create_dir_all(&agents_root)?;
    let final_path = ssot_root.join(&directory);
    let agents_path = agents_root.join(&directory);
    let existing_root = if final_path.is_dir() {
        final_path.clone()
    } else if agents_path.is_dir() {
        agents_path.clone()
    } else {
        bail!("Aggregate Skill projection is missing");
    };

    let workspace = tempfile::tempdir()?;
    let staging_path = workspace.path().join("aggregate");
    let summaries = members
        .iter()
        .map(|member| ScannedSkillSummary {
            directory: member.skill_directory.clone(),
            name: member.skill_name.clone(),
            summary: member.description.clone(),
            capabilities: member.capabilities.clone(),
            source_key: member
                .source_key
                .clone()
                .unwrap_or_else(|| upstream_key.clone()),
        })
        .collect::<Vec<_>>();
    let summary_refs = summaries.iter().collect::<Vec<_>>();
    let suggestion = ExpertTeamSuggestion {
        id: updated_team.id.clone(),
        kind: "upstream".to_string(),
        upstream_key: Some(upstream_key.clone()),
        skill_name: Some(directory.clone()),
        name: updated_team.name.clone(),
        description: updated_team.description.clone(),
        categories: updated_team.categories.clone(),
        member_directories: members
            .iter()
            .map(|member| member.skill_directory.clone())
            .collect(),
        reason: "metadata update".to_string(),
        changes_skill_directories: true,
    };
    build_aggregate_directory(
        &staging_path,
        &existing_root,
        &agents_root,
        &ssot_root,
        &updated_team.id,
        &directory,
        &suggestion,
        &summary_refs,
        &upstream_key,
        None,
        None,
        None,
    )?;

    let operation_id = Uuid::new_v4().simple().to_string();
    let backup_path = get_app_config_dir()
        .join("skill-expert-backups")
        .join("upstream")
        .join(format!("{}-{operation_id}", slugify(&updated_team.id)));
    fs::create_dir_all(&backup_path)?;
    copy_tree(
        &existing_root,
        &backup_path.join("previous-aggregate"),
        &mut CopyBudget::default(),
    )?;
    let revision_snapshot = snapshot_json(
        db,
        &original_team,
        &members,
        Some(backup_path.to_string_lossy().to_string()),
    )?;
    let updated_aggregate = InstalledSkill {
        id: aggregate_skill.id.clone(),
        name: updated_team.name.clone(),
        description: Some(updated_team.description.clone()),
        directory: directory.clone(),
        repo_owner: aggregate_skill.repo_owner.clone(),
        repo_name: aggregate_skill.repo_name.clone(),
        repo_branch: aggregate_skill.repo_branch.clone(),
        readme_url: aggregate_skill.readme_url.clone(),
        apps: aggregate_skill.apps.clone(),
        installed_at: aggregate_skill.installed_at,
        content_hash: Some(hash_directory(&staging_path)?),
        updated_at,
    };
    let mut plan = ProjectionPlan {
        team_record: updated_team.clone(),
        member_records: members.clone(),
        aggregate_skill: updated_aggregate,
        previous_aggregate_skill: Some(aggregate_skill),
        member_skills: Vec::new(),
        staging_path,
        final_path,
        agents_final_path: (!paths_equal(&ssot_root, &agents_root)).then_some(agents_path),
        backup_path,
        member_directories: members
            .iter()
            .map(|member| member.skill_directory.clone())
            .collect(),
        replaced_projection_paths: Vec::new(),
        operation_id,
        parked_paths: Vec::new(),
        activated_paths: Vec::new(),
    };
    commit_upstream_projection(
        db,
        &mut plan,
        &ssot_root,
        &agents_root,
        revision_write(&updated_team.id, revision_snapshot, "edit", updated_at),
        updated_at,
    )?;
    team_by_id(db, &updated_team.id)
}

fn restore_upstream_snapshot(
    db: &Database,
    snapshot: SkillExpertTeamSnapshot,
) -> Result<SkillExpertTeam> {
    let team_id = snapshot.team.id.clone();
    let current_team = active_team(db, &team_id)?;
    if current_team.kind != "upstream" {
        bail!("Expert-team revision kind no longer matches the current team");
    }
    let current_members = db.get_skill_expert_team_members(&team_id)?;
    let current_aggregate = db
        .get_installed_skill(&format!("expert:{team_id}"))?
        .ok_or_else(|| anyhow!("Aggregate Skill is missing for expert team"))?;
    let restored_aggregate = snapshot
        .aggregate_skill
        .ok_or_else(|| anyhow!("Expert-team revision has no aggregate Skill state"))?;
    let source_backup = checked_revision_backup(
        snapshot
            .projection_backup_path
            .as_deref()
            .ok_or_else(|| anyhow!("Expert-team revision has no filesystem backup"))?,
    )?
    .join("previous-aggregate");
    if !source_backup.is_dir() {
        bail!("Expert-team revision filesystem backup is missing");
    }

    let directory = snapshot
        .team
        .projection_directory
        .clone()
        .ok_or_else(|| anyhow!("Expert-team revision has no projection directory"))?;
    if !valid_directory(&directory) {
        bail!("Expert-team revision projection directory is invalid");
    }
    validate_aggregate_directory(&source_backup, &directory)?;
    let ssot_root = SkillService::get_ssot_dir()?;
    let agents_root = get_home_dir().join(".agents").join("skills");
    fs::create_dir_all(&ssot_root)?;
    fs::create_dir_all(&agents_root)?;
    let final_path = ssot_root.join(&directory);
    let agents_path = agents_root.join(&directory);
    let current_root = if final_path.is_dir() {
        final_path.clone()
    } else if agents_path.is_dir() {
        agents_path.clone()
    } else {
        bail!("Current aggregate Skill projection is missing");
    };

    let workspace = tempfile::tempdir()?;
    let staging_path = workspace.path().join("aggregate");
    copy_tree(&source_backup, &staging_path, &mut CopyBudget::default())?;
    let operation_id = Uuid::new_v4().simple().to_string();
    let backup_path = get_app_config_dir()
        .join("skill-expert-backups")
        .join("upstream")
        .join(format!("{}-{operation_id}", slugify(&team_id)));
    fs::create_dir_all(&backup_path)?;
    copy_tree(
        &current_root,
        &backup_path.join("previous-aggregate"),
        &mut CopyBudget::default(),
    )?;
    let now = Utc::now().timestamp();
    let current_snapshot = snapshot_json(
        db,
        &current_team,
        &current_members,
        Some(backup_path.to_string_lossy().to_string()),
    )?;
    let mut restored_team = snapshot.team;
    restored_team.status = "active".to_string();
    restored_team.updated_at = now;
    let restored_members = reassign_members(&team_id, snapshot.members);
    let aggregate_skill = InstalledSkill {
        id: restored_aggregate.id,
        name: restored_aggregate.name,
        description: restored_aggregate.description,
        directory: restored_aggregate.directory,
        repo_owner: restored_aggregate.repo_owner,
        repo_name: restored_aggregate.repo_name,
        repo_branch: restored_aggregate.repo_branch,
        readme_url: restored_aggregate.readme_url,
        apps: current_aggregate.apps.clone(),
        installed_at: restored_aggregate.installed_at,
        content_hash: Some(hash_directory(&staging_path)?),
        updated_at: now,
    };
    let mut plan = ProjectionPlan {
        team_record: restored_team,
        member_records: restored_members.clone(),
        aggregate_skill,
        previous_aggregate_skill: Some(current_aggregate),
        member_skills: Vec::new(),
        staging_path,
        final_path,
        agents_final_path: (!paths_equal(&ssot_root, &agents_root)).then_some(agents_path),
        backup_path,
        member_directories: restored_members
            .iter()
            .map(|member| member.skill_directory.clone())
            .collect(),
        replaced_projection_paths: Vec::new(),
        operation_id,
        parked_paths: Vec::new(),
        activated_paths: Vec::new(),
    };
    commit_upstream_projection(
        db,
        &mut plan,
        &ssot_root,
        &agents_root,
        revision_write(&team_id, current_snapshot, "restore", now),
        now,
    )?;
    team_by_id(db, &team_id)
}

fn checked_revision_backup(path: &str) -> Result<PathBuf> {
    let candidate = PathBuf::from(path);
    let base = get_app_config_dir().join("skill-expert-backups");
    let canonical_base = base
        .canonicalize()
        .with_context(|| format!("resolve expert-team backup root {}", base.display()))?;
    let canonical_candidate = candidate.canonicalize().with_context(|| {
        format!(
            "resolve expert-team revision backup {}",
            candidate.display()
        )
    })?;
    if !canonical_candidate.starts_with(&canonical_base) {
        bail!("Expert-team revision backup is outside the managed backup directory");
    }
    Ok(canonical_candidate)
}

fn commit_upstream_projection(
    db: &Database,
    plan: &mut ProjectionPlan,
    ssot_root: &Path,
    agents_root: &Path,
    revision: SkillExpertRevisionWrite,
    updated_at: i64,
) -> Result<InstalledSkill> {
    let _watch_guard = crate::services::skill_watcher::begin_self_write();
    if let Err(error) = commit_projection_files(plan, ssot_root, agents_root) {
        rollback_projection_files(plan);
        return Err(error);
    }
    if let Err(error) = apply_app_projections(std::slice::from_ref(plan)) {
        rollback_projection_files(plan);
        rollback_app_projections(std::slice::from_ref(plan));
        return Err(error);
    }
    if let Err(error) = db.update_upstream_skill_expert_team(
        &plan.team_record,
        &plan.member_records,
        &plan.aggregate_skill,
        &revision,
        updated_at,
    ) {
        rollback_projection_files(plan);
        rollback_app_projections(std::slice::from_ref(plan));
        return Err(error.into());
    }
    cleanup_projection_parking(plan);
    Ok(plan.aggregate_skill.clone())
}

pub fn apply(
    db: &Database,
    request: ApplySkillExpertTeamsRequest,
) -> Result<ApplySkillExpertTeamsResult> {
    let _operation_lock = lock_expert_apply()?;
    let _state_guard = skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;
    let review = get_review(db, &request.batch_id)?
        .ok_or_else(|| anyhow!("Skills scan review not found"))?;
    let batch = db
        .get_skill_change_batch(&request.batch_id)?
        .ok_or_else(|| anyhow!("Skills change batch not found"))?;
    if batch.status != "review" {
        bail!("Skills scan review is not pending");
    }

    let selected: BTreeSet<String> = request.selected_team_ids.iter().cloned().collect();
    if selected.len() != request.selected_team_ids.len() {
        bail!("Selected expert teams contain duplicates");
    }
    let suggestions_by_id: HashMap<&str, &ExpertTeamSuggestion> = review
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team))
        .collect();
    if selected
        .iter()
        .any(|team_id| !suggestions_by_id.contains_key(team_id.as_str()))
    {
        bail!("Selected expert team is not part of this scan review");
    }
    verify_review_files(&review)?;

    let applied_at = Utc::now().timestamp();
    let installed_skills: Vec<InstalledSkill> =
        db.get_all_installed_skills()?.into_values().collect();
    let sources = read_agents_skill_sources();
    let skill_summaries: HashMap<&str, &ScannedSkillSummary> = review
        .skills
        .iter()
        .map(|skill| (skill.directory.as_str(), skill))
        .collect();
    let ssot_root = SkillService::get_ssot_dir()?;
    let agents_root = get_home_dir().join(".agents").join("skills");
    fs::create_dir_all(&ssot_root)?;
    fs::create_dir_all(&agents_root)?;

    let mut projection_plans = Vec::new();
    let mut team_records = Vec::new();
    let mut member_records = Vec::new();

    for suggestion in review
        .teams
        .iter()
        .filter(|team| selected.contains(&team.id))
    {
        if suggestion.kind == "upstream" {
            let plan = match build_projection_plan(
                db,
                suggestion,
                &skill_summaries,
                &sources,
                &installed_skills,
                &ssot_root,
                &agents_root,
                &request.batch_id,
                applied_at,
            ) {
                Ok(plan) => plan,
                Err(error) => {
                    for pending in &projection_plans {
                        cleanup_uncommitted_projection(pending);
                    }
                    return Err(error);
                }
            };
            team_records.push(plan.team_record.clone());
            member_records.extend(plan.member_records.clone());
            projection_plans.push(plan);
        } else {
            let (team, members) =
                build_virtual_team_records(suggestion, &skill_summaries, &sources, applied_at)?;
            team_records.push(team);
            member_records.extend(members);
        }
    }

    let _watch_guard = crate::services::skill_watcher::begin_self_write();
    let mut failed_projection = None;
    for (index, plan) in projection_plans.iter_mut().enumerate() {
        if let Err(error) = commit_projection_files(plan, &ssot_root, &agents_root) {
            failed_projection = Some((index, error));
            break;
        }
    }
    if let Some((failed_index, error)) = failed_projection {
        for plan in projection_plans[..=failed_index].iter_mut().rev() {
            rollback_projection_files(plan);
        }
        return Err(error);
    }

    if let Err(error) = apply_app_projections(&projection_plans) {
        for plan in projection_plans.iter_mut().rev() {
            rollback_projection_files(plan);
        }
        rollback_app_projections(&projection_plans);
        return Err(error);
    }

    let mut removed_skill_ids = BTreeSet::new();
    let mut aggregate_skills = Vec::new();
    for plan in &projection_plans {
        removed_skill_ids.extend(plan.member_skills.iter().map(|skill| skill.id.clone()));
        aggregate_skills.push(plan.aggregate_skill.clone());
    }
    if let Err(error) = db.apply_skill_expert_teams(
        &request.batch_id,
        &review.reconciled_virtual_team_ids,
        &team_records,
        &member_records,
        &review
            .skills
            .iter()
            .map(|skill| skill.directory.clone())
            .collect::<Vec<_>>(),
        &removed_skill_ids.into_iter().collect::<Vec<_>>(),
        &aggregate_skills,
        applied_at,
    ) {
        for plan in projection_plans.iter_mut().rev() {
            rollback_projection_files(plan);
        }
        rollback_app_projections(&projection_plans);
        return Err(error.into());
    }

    for plan in &projection_plans {
        cleanup_projection_parking(plan);
    }
    let projection_directories = projection_plans
        .iter()
        .map(|plan| plan.aggregate_skill.directory.clone())
        .collect();
    let backup_paths = projection_plans
        .iter()
        .map(|plan| plan.backup_path.to_string_lossy().to_string())
        .collect();
    Ok(ApplySkillExpertTeamsResult {
        teams: list(db)?,
        projection_directories,
        backup_paths,
    })
}

struct PreparedRemoteAggregate {
    members: Vec<SkillExpertTeamMemberRecord>,
    staging_path: PathBuf,
    _workspace: tempfile::TempDir,
    _remote_temp: tempfile::TempDir,
    aggregate_hash: String,
    used_branch: String,
}

pub(crate) async fn remote_aggregate_hash(
    service: &SkillService,
    skill: &InstalledSkill,
    team: &SkillExpertTeamRecord,
    members: &[SkillExpertTeamMemberRecord],
) -> Result<String> {
    Ok(prepare_remote_aggregate(service, skill, team, members)
        .await?
        .aggregate_hash)
}

pub(crate) async fn update_upstream_skill(
    service: &SkillService,
    db: &std::sync::Arc<Database>,
    skill: &InstalledSkill,
) -> Result<InstalledSkill> {
    let team_id = skill
        .id
        .strip_prefix("expert:")
        .ok_or_else(|| anyhow!("Invalid expert team Skill id: {}", skill.id))?;
    let team = db
        .get_active_skill_expert_teams()?
        .into_iter()
        .find(|team| team.id == team_id && team.kind == "upstream")
        .ok_or_else(|| anyhow!("Upstream expert team is not active: {team_id}"))?;
    let old_members = db.get_skill_expert_team_members(&team.id)?;
    let prepared = prepare_remote_aggregate(service, skill, &team, &old_members).await?;

    // 网络下载和远端扫描在锁外执行；真正的文件替换、应用投影和数据库提交
    // 由同一把锁串行化，避免两个窗口互相覆盖或把对方的旧目录回滚掉。
    let _operation_lock = lock_expert_apply()?;
    let _state_guard = skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;
    let current_team = db
        .get_active_skill_expert_teams()?
        .into_iter()
        .find(|candidate| candidate.id == team.id && candidate.kind == "upstream")
        .ok_or_else(|| anyhow!("Upstream expert team is no longer active: {}", team.id))?;
    let current_members = db.get_skill_expert_team_members(&team.id)?;
    let current_member_directories = current_members
        .iter()
        .map(|member| member.skill_directory.as_str())
        .collect::<Vec<_>>();
    let prepared_member_directories = old_members
        .iter()
        .map(|member| member.skill_directory.as_str())
        .collect::<Vec<_>>();
    let current_skill = db
        .get_installed_skill(&skill.id)?
        .ok_or_else(|| anyhow!("Expert team Skill is no longer installed: {}", skill.id))?;
    if current_team.updated_at != team.updated_at
        || current_member_directories != prepared_member_directories
        || current_skill.directory != skill.directory
        || current_skill.repo_owner != skill.repo_owner
        || current_skill.repo_name != skill.repo_name
        || current_skill.repo_branch != skill.repo_branch
        || current_skill.installed_at != skill.installed_at
        || current_skill.content_hash != skill.content_hash
    {
        bail!("Expert team changed while syncing; run the update again");
    }
    let ssot_root = SkillService::get_ssot_dir()?;
    let agents_root = get_home_dir().join(".agents").join("skills");
    fs::create_dir_all(&ssot_root)?;
    fs::create_dir_all(&agents_root)?;
    let directory = current_team
        .projection_directory
        .clone()
        .ok_or_else(|| anyhow!("Upstream expert team has no projection directory"))?;
    if !valid_directory(&directory) {
        bail!("Existing aggregate Skill directory is invalid");
    }
    let final_path = ssot_root.join(&directory);
    let agents_final_path = if paths_equal(&ssot_root, &agents_root) {
        None
    } else {
        Some(agents_root.join(&directory))
    };
    let operation_id = Uuid::new_v4().simple().to_string();
    let backup_path = get_app_config_dir()
        .join("skill-expert-backups")
        .join("upstream")
        .join(format!("{}-{operation_id}", slugify(&team.id)));
    fs::create_dir_all(&backup_path)?;
    if path_exists(&final_path) {
        copy_tree(
            &final_path,
            &backup_path.join("previous-aggregate"),
            &mut CopyBudget::default(),
        )?;
    }

    let revision_snapshot = snapshot_json(
        db,
        &current_team,
        &current_members,
        Some(backup_path.to_string_lossy().to_string()),
    )?;
    let applied_at = Utc::now().timestamp();
    let aggregate_skill = InstalledSkill {
        id: current_skill.id.clone(),
        name: current_team.name.clone(),
        description: Some(current_team.description.clone()),
        directory: directory.clone(),
        repo_owner: current_skill.repo_owner.clone(),
        repo_name: current_skill.repo_name.clone(),
        repo_branch: Some(prepared.used_branch.clone()),
        readme_url: None,
        apps: current_skill.apps.clone(),
        installed_at: current_skill.installed_at,
        content_hash: Some(prepared.aggregate_hash.clone()),
        updated_at: applied_at,
    };
    let mut updated_team = current_team.clone();
    updated_team.updated_at = applied_at;
    let mut plan = ProjectionPlan {
        team_record: updated_team.clone(),
        member_records: prepared.members.clone(),
        aggregate_skill: aggregate_skill.clone(),
        previous_aggregate_skill: Some(current_skill),
        member_skills: Vec::new(),
        staging_path: prepared.staging_path.clone(),
        final_path,
        agents_final_path,
        backup_path,
        member_directories: prepared
            .members
            .iter()
            .map(|member| member.skill_directory.clone())
            .collect(),
        replaced_projection_paths: Vec::new(),
        operation_id,
        parked_paths: Vec::new(),
        activated_paths: Vec::new(),
    };

    commit_upstream_projection(
        db,
        &mut plan,
        &ssot_root,
        &agents_root,
        revision_write(&updated_team.id, revision_snapshot, "rebuild", applied_at),
        applied_at,
    )
}

fn discover_upstream_skills(
    service: &SkillService,
    remote_root: &Path,
    repo: &SkillRepo,
    upstream_key: &str,
    old_members: &[SkillExpertTeamMemberRecord],
) -> Result<Vec<UpstreamSkillCandidate>> {
    let roots = upstream_skill_roots(remote_root, upstream_key, old_members)?;
    let mut discovered = Vec::<DiscoverableSkill>::new();
    for root in roots {
        service.scan_dir_recursive(&root, remote_root, repo, &mut discovered)?;
    }
    discovered.sort_by(|left, right| left.directory.cmp(&right.directory));
    discovered.dedup_by(|left, right| left.directory == right.directory);

    let mut candidates = Vec::new();
    for skill in discovered {
        let Some(source) = SkillService::resolve_skill_source_dir(remote_root, &skill.directory)
        else {
            log::warn!("Skip unresolved upstream Skill {}", skill.directory);
            continue;
        };
        let metadata = match read_strict_skill_metadata(&source) {
            Ok(metadata) => metadata,
            Err(error) => {
                log::warn!("Skip invalid upstream Skill {}: {error:#}", skill.directory);
                continue;
            }
        };
        candidates.push(UpstreamSkillCandidate {
            discovered: skill,
            source,
            metadata,
        });
    }
    Ok(candidates)
}

fn upstream_skill_roots(
    remote_root: &Path,
    upstream_key: &str,
    old_members: &[SkillExpertTeamMemberRecord],
) -> Result<Vec<PathBuf>> {
    let mut relative_roots = read_agents_skill_sources()
        .into_values()
        .filter(|source| source.source_key.eq_ignore_ascii_case(upstream_key))
        .filter_map(|source| source.skill_path)
        .filter_map(|path| skill_source_container(&path))
        .collect::<BTreeSet<_>>();

    if relative_roots.is_empty() {
        let mut counts = BTreeMap::<PathBuf, usize>::new();
        for path in old_members
            .iter()
            .filter_map(|member| member.source_skill_path.as_deref())
            .filter_map(skill_source_container)
        {
            *counts.entry(path).or_default() += 1;
        }
        if let Some(max_count) = counts.values().copied().max() {
            relative_roots.extend(
                counts
                    .into_iter()
                    .filter_map(|(path, count)| (count == max_count).then_some(path)),
            );
        }
    }

    let mut roots = existing_upstream_roots(remote_root, relative_roots);
    if roots.is_empty() {
        roots = existing_upstream_roots(
            remote_root,
            ["skills", ".agents/skills", ".claude/skills"]
                .into_iter()
                .map(PathBuf::from),
        );
    }
    if roots.is_empty() {
        bail!("Cannot locate the upstream repository's formal Skills directory");
    }
    Ok(roots)
}

fn existing_upstream_roots(
    remote_root: &Path,
    relative_roots: impl IntoIterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    relative_roots
        .into_iter()
        .map(|relative| remote_root.join(relative))
        .filter(|path| path.is_dir())
        .collect()
}

fn skill_source_container(raw_path: &str) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in Path::new(raw_path.trim()).components() {
        match component {
            Component::Normal(value) => normalized.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if normalized.as_os_str().is_empty() {
        return None;
    }
    if normalized
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
    {
        normalized.pop();
    }
    if normalized.as_os_str().is_empty() {
        return Some(PathBuf::new());
    }
    normalized.pop();
    Some(normalized)
}

fn member_skill_document(source: &Path) -> Option<PathBuf> {
    [source.join("SKILL.md"), source.join("instructions.md")]
        .into_iter()
        .find(|path| path.is_file())
}

fn read_strict_skill_metadata(source: &Path) -> Result<StrictSkillMetadata> {
    let document = member_skill_document(source)
        .ok_or_else(|| anyhow!("Skill has no root SKILL.md document"))?;
    let content = fs::read_to_string(&document)?;
    let normalized = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let remainder = normalized
        .strip_prefix("---\n")
        .ok_or_else(|| anyhow!("Skill frontmatter is missing"))?;
    let frontmatter = remainder
        .split_once("\n---\n")
        .map(|(frontmatter, _)| frontmatter)
        .or_else(|| remainder.strip_suffix("\n---"))
        .ok_or_else(|| anyhow!("Skill frontmatter is incomplete"))?;
    let metadata: StrictSkillMetadata =
        serde_yaml::from_str(frontmatter).context("parse Skill frontmatter")?;
    let name = metadata.name.trim();
    let description = metadata.description.trim();
    if name.is_empty() || description.is_empty() {
        bail!("Skill frontmatter requires non-empty name and description");
    }
    Ok(StrictSkillMetadata {
        name: name.to_string(),
        description: description.to_string(),
    })
}

fn member_source_snapshot(source: &Path) -> Result<(String, u64)> {
    let document = member_skill_document(source)
        .ok_or_else(|| anyhow!("Skill has no root SKILL.md document"))?;
    let bytes = fs::read(document)?;
    Ok((
        format!("{:x}", Sha256::digest(&bytes)),
        u64::try_from(bytes.len()).unwrap_or(u64::MAX).div_ceil(4),
    ))
}

fn skill_document_relative_path(remote_root: &Path, source: &Path) -> Result<String> {
    let document = source.join("SKILL.md");
    Ok(document
        .strip_prefix(remote_root)
        .context("resolve upstream Skill document path")?
        .to_string_lossy()
        .replace('\\', "/"))
}

async fn prepare_remote_aggregate(
    service: &SkillService,
    skill: &InstalledSkill,
    team: &SkillExpertTeamRecord,
    old_members: &[SkillExpertTeamMemberRecord],
) -> Result<PreparedRemoteAggregate> {
    let upstream_key = team
        .upstream_key
        .as_deref()
        .ok_or_else(|| anyhow!("Upstream expert team has no upstream key"))?;
    let projection_directory = team
        .projection_directory
        .as_deref()
        .ok_or_else(|| anyhow!("Upstream expert team has no projection directory"))?;
    if !valid_directory(projection_directory) {
        bail!("Existing aggregate Skill directory is invalid");
    }
    let ssot_root = SkillService::get_ssot_dir()?;
    let agents_root = get_home_dir().join(".agents").join("skills");
    let existing_final_path = ssot_root.join(projection_directory);
    let catalog_root = if path_exists(&existing_final_path) {
        existing_final_path.clone()
    } else {
        agents_root.join(projection_directory)
    };
    let existing_catalog = read_existing_catalog(&catalog_root);
    let (owner, repo_name) = parse_github_source_key(upstream_key)?;
    let branch = skill
        .repo_branch
        .clone()
        .or_else(|| {
            old_members
                .iter()
                .find_map(|member| member.source_branch.clone())
        })
        .unwrap_or_else(|| "main".to_string());
    let repo = SkillRepo {
        owner: owner.to_string(),
        name: repo_name.to_string(),
        branch,
        enabled: true,
    };
    let (remote_temp, used_branch) = service.download_repo(&repo).await?;
    let remote_root = remote_temp.path();
    let discovered =
        discover_upstream_skills(service, remote_root, &repo, upstream_key, old_members)?;

    let mut summaries = Vec::new();
    let mut sources = HashMap::new();
    let mut source_overrides = HashMap::new();
    let mut seen = BTreeSet::new();
    for candidate in discovered {
        let UpstreamSkillCandidate {
            discovered: remote,
            source,
            metadata,
        } = candidate;
        let directory = remote
            .directory
            .rsplit('/')
            .next()
            .unwrap_or(&remote.directory)
            .to_string();
        if !valid_directory(&directory) || team.projection_directory.as_deref() == Some(&directory)
        {
            continue;
        }
        if !seen.insert(directory.clone()) {
            bail!("Upstream repository contains duplicate Skill directory: {directory}");
        }
        let (source_hash, _) = member_source_snapshot(&source)?;
        let source_skill_path = skill_document_relative_path(remote_root, &source)?;
        source_overrides.insert(directory.clone(), source);
        let existing = existing_catalog
            .get(&directory)
            .filter(|entry| entry.source_hash.as_deref() == Some(source_hash.as_str()));
        let description = if let Some(existing) = existing {
            existing.description.clone()
        } else {
            metadata.description.clone()
        };
        let name = existing
            .map(|entry| entry.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(metadata.name);
        let capabilities = existing
            .map(|entry| entry.capabilities.clone())
            .unwrap_or_default();
        summaries.push(ScannedSkillSummary {
            directory: directory.clone(),
            name,
            summary: description,
            capabilities,
            source_key: upstream_key.to_string(),
        });
        sources.insert(
            directory.clone(),
            SkillSourceInfo {
                directory,
                source_key: upstream_key.to_string(),
                owner: owner.to_string(),
                repo: repo_name.to_string(),
                branch: Some(used_branch.clone()),
                skill_path: Some(source_skill_path),
            },
        );
    }
    if summaries.is_empty() {
        bail!("Upstream repository contains no readable Skills");
    }

    let summary_map: HashMap<&str, &ScannedSkillSummary> = summaries
        .iter()
        .map(|summary| (summary.directory.as_str(), summary))
        .collect();
    let member_directories = summaries
        .iter()
        .map(|summary| summary.directory.clone())
        .collect::<Vec<_>>();
    let suggestion = ExpertTeamSuggestion {
        id: team.id.clone(),
        kind: "upstream".to_string(),
        upstream_key: Some(upstream_key.to_string()),
        skill_name: None,
        name: team.name.clone(),
        description: team.description.clone(),
        categories: team.categories.clone(),
        member_directories,
        reason: "upstream synchronization".to_string(),
        changes_skill_directories: true,
    };
    let workspace = tempfile::tempdir()?;
    let staging_path = workspace.path().join("aggregate");
    let summary_refs = summaries.iter().collect::<Vec<_>>();
    build_aggregate_directory(
        &staging_path,
        &existing_final_path,
        &agents_root,
        &ssot_root,
        &team.id,
        projection_directory,
        &suggestion,
        &summary_refs,
        upstream_key,
        Some(&source_overrides),
        Some(remote_root),
        None,
    )?;
    let aggregate_hash = hash_directory(&staging_path)?;
    let members = build_member_records(&team.id, &suggestion, &summary_map, &sources, true)?;
    Ok(PreparedRemoteAggregate {
        members,
        staging_path,
        _workspace: workspace,
        _remote_temp: remote_temp,
        aggregate_hash,
        used_branch,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_projection_plan(
    db: &Database,
    suggestion: &ExpertTeamSuggestion,
    summaries: &HashMap<&str, &ScannedSkillSummary>,
    sources: &HashMap<String, SkillSourceInfo>,
    installed_skills: &[InstalledSkill],
    ssot_root: &Path,
    agents_root: &Path,
    batch_id: &str,
    now: i64,
) -> Result<ProjectionPlan> {
    let upstream_key = suggestion
        .upstream_key
        .as_deref()
        .ok_or_else(|| anyhow!("Upstream expert team has no upstream key"))?;
    let existing = db.get_skill_expert_team_by_upstream(upstream_key)?;
    if suggestion.member_directories.is_empty() {
        bail!("An upstream expert team requires at least one member");
    }
    if suggestion.member_directories.len() < 2 && existing.is_none() {
        bail!("A new upstream expert team requires at least two members");
    }
    let team_id = existing
        .as_ref()
        .map(|team| team.id.clone())
        .unwrap_or_else(|| suggestion.id.clone());
    let existing_directory = existing
        .as_ref()
        .and_then(|team| team.projection_directory.clone());
    if existing_directory
        .as_deref()
        .is_some_and(|directory| !valid_directory(directory))
    {
        bail!("Existing aggregate Skill directory is invalid");
    }
    let proposed_directory = projection_directory(
        suggestion.skill_name.as_deref(),
        upstream_key,
        &suggestion.member_directories,
    )?;
    let directory = if suggestion.skill_name.is_some() {
        proposed_directory
    } else {
        existing_directory.clone().unwrap_or(proposed_directory)
    };
    if suggestion
        .member_directories
        .iter()
        .any(|member| member == &directory)
    {
        bail!("Aggregate Skill directory collides with a member directory");
    }

    let aggregate_skill_id = format!("expert:{team_id}");
    if installed_skills
        .iter()
        .any(|skill| skill.directory == directory && skill.id != aggregate_skill_id)
    {
        bail!("Aggregate Skill directory is already managed by another Skill");
    }

    let operation_id = Uuid::new_v4().simple().to_string();
    let staging_path = ssot_root.join(format!(".cc-switch-staging-{operation_id}"));
    if staging_path.exists() {
        bail!("Aggregate Skill staging directory already exists");
    }
    let final_path = ssot_root.join(&directory);
    let existing_final_path = existing_directory
        .as_ref()
        .map(|previous| ssot_root.join(previous))
        .unwrap_or_else(|| final_path.clone());
    let agents_final_path = if paths_equal(ssot_root, agents_root) {
        None
    } else {
        Some(agents_root.join(&directory))
    };
    if existing_directory.as_deref() != Some(directory.as_str())
        && (path_exists(&final_path)
            || agents_final_path
                .as_ref()
                .is_some_and(|path| path_exists(path)))
    {
        bail!("Aggregate Skill target directory already exists outside this expert team");
    }
    let mut replaced_projection_paths = Vec::new();
    if let Some(previous) = existing_directory
        .as_ref()
        .filter(|previous| *previous != &directory)
    {
        replaced_projection_paths.push(ssot_root.join(previous));
        if !paths_equal(ssot_root, agents_root) {
            replaced_projection_paths.push(agents_root.join(previous));
        }
    }
    let backup_path = get_app_config_dir()
        .join("skill-expert-backups")
        .join(batch_id)
        .join(&team_id);
    if backup_path.exists() {
        bail!("Expert team backup already exists for this batch");
    }
    fs::create_dir_all(backup_path.join("originals"))?;

    let summaries_by_directory: Vec<&ScannedSkillSummary> = suggestion
        .member_directories
        .iter()
        .map(|directory| {
            summaries
                .get(directory.as_str())
                .copied()
                .ok_or_else(|| anyhow!("Missing scanned summary for {directory}"))
        })
        .collect::<Result<_>>()?;
    if let Err(error) = build_aggregate_directory(
        &staging_path,
        &existing_final_path,
        agents_root,
        ssot_root,
        &team_id,
        &directory,
        suggestion,
        &summaries_by_directory,
        upstream_key,
        None,
        None,
        Some(&backup_path),
    ) {
        let _ = remove_path(&staging_path);
        let _ = remove_path(&backup_path);
        return Err(error);
    }

    let member_skills: Vec<InstalledSkill> = installed_skills
        .iter()
        .filter(|skill| suggestion.member_directories.contains(&skill.directory))
        .cloned()
        .collect();
    let existing_aggregate = installed_skills
        .iter()
        .find(|skill| skill.id == aggregate_skill_id)
        .or_else(|| {
            installed_skills.iter().find(|skill| {
                skill.directory == directory
                    || existing_directory
                        .as_deref()
                        .is_some_and(|previous| skill.directory == previous)
            })
        });
    let previous_aggregate_skill = existing_aggregate
        .filter(|skill| skill.directory != directory)
        .cloned();
    let mut apps = existing_aggregate
        .map(|skill| skill.apps.clone())
        .unwrap_or_default();
    for skill in &member_skills {
        merge_apps(&mut apps, &skill.apps);
    }
    let (owner, repo) = parse_github_source_key(upstream_key)?;
    let repo_branch = suggestion
        .member_directories
        .iter()
        .filter_map(|directory| sources.get(directory))
        .find_map(|source| source.branch.clone());
    let content_hash = hash_directory(&staging_path)?;
    let aggregate_skill = InstalledSkill {
        id: aggregate_skill_id,
        name: suggestion.name.clone(),
        description: Some(suggestion.description.clone()),
        directory: directory.clone(),
        repo_owner: Some(owner.to_string()),
        repo_name: Some(repo.to_string()),
        repo_branch,
        readme_url: None,
        apps,
        installed_at: existing_aggregate
            .map(|skill| skill.installed_at)
            .unwrap_or(now),
        content_hash: Some(content_hash),
        updated_at: now,
    };
    let team_record = SkillExpertTeamRecord {
        id: team_id.clone(),
        name: suggestion.name.clone(),
        description: suggestion.description.clone(),
        categories: normalize_team_categories(&suggestion.categories)?,
        kind: "upstream".to_string(),
        upstream_key: Some(upstream_key.to_string()),
        projection_directory: Some(directory),
        status: "active".to_string(),
        created_at: existing.as_ref().map(|team| team.created_at).unwrap_or(now),
        updated_at: now,
    };
    let member_records = build_member_records(&team_id, suggestion, summaries, sources, true)?;
    Ok(ProjectionPlan {
        team_record,
        member_records,
        aggregate_skill,
        previous_aggregate_skill,
        member_skills,
        staging_path,
        final_path,
        agents_final_path,
        backup_path,
        member_directories: suggestion.member_directories.clone(),
        replaced_projection_paths,
        operation_id,
        parked_paths: Vec::new(),
        activated_paths: Vec::new(),
    })
}

fn cleanup_uncommitted_projection(plan: &ProjectionPlan) {
    if let Err(error) = remove_path(&plan.staging_path) {
        log::warn!("Failed to remove unused aggregate staging directory: {error}");
    }
    if let Err(error) = remove_path(&plan.backup_path) {
        log::warn!("Failed to remove unused expert backup directory: {error}");
    }
}

fn build_virtual_team_records(
    suggestion: &ExpertTeamSuggestion,
    summaries: &HashMap<&str, &ScannedSkillSummary>,
    sources: &HashMap<String, SkillSourceInfo>,
    now: i64,
) -> Result<(SkillExpertTeamRecord, Vec<SkillExpertTeamMemberRecord>)> {
    let team = SkillExpertTeamRecord {
        id: suggestion.id.clone(),
        name: suggestion.name.clone(),
        description: suggestion.description.clone(),
        categories: normalize_team_categories(&suggestion.categories)?,
        kind: "virtual".to_string(),
        upstream_key: None,
        projection_directory: None,
        status: "active".to_string(),
        created_at: now,
        updated_at: now,
    };
    let members = build_member_records(&suggestion.id, suggestion, summaries, sources, false)?;
    Ok((team, members))
}

fn build_member_records(
    team_id: &str,
    suggestion: &ExpertTeamSuggestion,
    summaries: &HashMap<&str, &ScannedSkillSummary>,
    sources: &HashMap<String, SkillSourceInfo>,
    projected: bool,
) -> Result<Vec<SkillExpertTeamMemberRecord>> {
    suggestion
        .member_directories
        .iter()
        .enumerate()
        .map(|(index, directory)| {
            let summary = summaries
                .get(directory.as_str())
                .copied()
                .ok_or_else(|| anyhow!("Missing scanned summary for {directory}"))?;
            let source = sources.get(directory);
            Ok(SkillExpertTeamMemberRecord {
                team_id: team_id.to_string(),
                skill_directory: directory.clone(),
                skill_name: summary.name.clone(),
                description: summary.summary.clone(),
                source_key: Some(summary.source_key.clone()),
                source_owner: source.map(|value| value.owner.clone()),
                source_repo: source.map(|value| value.repo.clone()),
                source_branch: source.and_then(|value| value.branch.clone()),
                source_skill_path: source.and_then(|value| value.skill_path.clone()),
                instruction_path: projected.then(|| AGGREGATE_CATALOG_PATH.to_string()),
                capabilities: summary.capabilities.clone(),
                sort_index: i64::try_from(index).context("too many expert team members")?,
            })
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_aggregate_directory(
    staging_path: &Path,
    existing_final_path: &Path,
    agents_root: &Path,
    ssot_root: &Path,
    team_id: &str,
    skill_name: &str,
    suggestion: &ExpertTeamSuggestion,
    summaries: &[&ScannedSkillSummary],
    upstream_key: &str,
    source_overrides: Option<&HashMap<String, PathBuf>>,
    source_root: Option<&Path>,
    backup_path: Option<&Path>,
) -> Result<()> {
    fs::create_dir_all(staging_path.join("references"))?;
    let existing_catalog = read_existing_catalog(existing_final_path);
    let mut source_metadata = HashMap::<String, (Option<String>, u64)>::new();
    let mut backup_budget = CopyBudget::default();

    for summary in summaries {
        let source = resolve_member_source(
            &summary.directory,
            agents_root,
            ssot_root,
            existing_final_path,
            source_overrides,
        )?;
        if let Some(source) = source {
            let canonical_source = source
                .canonicalize()
                .with_context(|| format!("resolve Skill source {}", source.display()))?;
            let canonical_home = get_home_dir()
                .canonicalize()
                .unwrap_or_else(|_| get_home_dir());
            let canonical_source_root = source_root.and_then(|root| root.canonicalize().ok());
            if !canonical_source.starts_with(&canonical_home)
                && !canonical_source_root
                    .as_ref()
                    .is_some_and(|root| canonical_source.starts_with(root))
            {
                bail!("Skill source resolves outside the user profile");
            }
            read_strict_skill_metadata(&canonical_source)?;
            let (source_hash, source_tokens) = member_source_snapshot(&canonical_source)?;
            source_metadata.insert(
                summary.directory.clone(),
                (Some(source_hash), source_tokens),
            );

            if let Some(backup_path) = backup_path {
                if canonical_source.join("SKILL.md").is_file() {
                    let backup_target = backup_path.join("originals").join(&summary.directory);
                    copy_tree(&canonical_source, &backup_target, &mut backup_budget)?;
                }
            }
        } else if let Some(existing) = existing_catalog.get(&summary.directory) {
            source_metadata.insert(
                summary.directory.clone(),
                (existing.source_hash.clone(), existing.source_tokens),
            );
        } else {
            bail!(
                "Cannot find source metadata for Skill {}",
                summary.directory
            );
        }
    }

    let catalog = AggregateCatalog {
        version: 2,
        team: AggregateCatalogTeam {
            id: team_id,
            name: &suggestion.name,
            description: &suggestion.description,
            upstream: upstream_key,
        },
        members: summaries
            .iter()
            .map(|summary| AggregateCatalogMember {
                id: summary.directory.clone(),
                name: summary.name.clone(),
                description: summary.summary.clone(),
                capabilities: summary.capabilities.clone(),
                source_hash: source_metadata
                    .get(&summary.directory)
                    .and_then(|(hash, _)| hash.clone()),
                source_tokens: source_metadata
                    .get(&summary.directory)
                    .map(|(_, tokens)| *tokens)
                    .unwrap_or_default(),
            })
            .collect(),
    };
    let catalog_yaml = serde_yaml::to_string(&catalog).context("serialize expert catalog")?;
    fs::write(
        staging_path.join("references").join("catalog.yaml"),
        catalog_yaml,
    )?;

    let mut metadata = BTreeMap::new();
    metadata.insert("name", skill_name);
    metadata.insert("description", suggestion.description.as_str());
    let frontmatter = serde_yaml::to_string(&metadata).context("serialize aggregate metadata")?;
    let skill_document = format!(
        "---\n{frontmatter}---\n\n# {}\n\nRead `references/catalog.yaml` first. Match the current task to exactly one member using its name, description, and capabilities. The catalog is authoritative and intentionally contains no duplicated member directories.\n",
        suggestion.name
    );
    fs::write(staging_path.join("SKILL.md"), skill_document)?;
    validate_catalog_only_aggregate(staging_path, skill_name)?;
    Ok(())
}

fn resolve_member_source(
    directory: &str,
    agents_root: &Path,
    ssot_root: &Path,
    existing_final_path: &Path,
    source_overrides: Option<&HashMap<String, PathBuf>>,
) -> Result<Option<PathBuf>> {
    if !valid_directory(directory) {
        bail!("Invalid Skill directory: {directory}");
    }
    if let Some(path) = source_overrides.and_then(|overrides| overrides.get(directory)) {
        if has_root_skill_document(path) {
            return Ok(Some(path.clone()));
        }
    }
    for candidate in [agents_root.join(directory), ssot_root.join(directory)] {
        if has_root_skill_document(&candidate) {
            return Ok(Some(candidate));
        }
    }
    let archived = existing_final_path.join("members").join(directory);
    if archived.join("instructions.md").is_file() {
        return Ok(Some(archived));
    }
    Ok(None)
}

fn has_root_skill_document(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("SKILL.md")
                && entry.path().is_file()
        })
}

fn copy_tree(source: &Path, destination: &Path, budget: &mut CopyBudget) -> Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        bail!("Symlinks inside a Skill are not supported by expert aggregation");
    }
    if metadata.is_file() {
        budget.files = budget.files.saturating_add(1);
        budget.bytes = budget.bytes.saturating_add(metadata.len());
        if budget.files > MAX_AGGREGATE_FILES || budget.bytes > MAX_AGGREGATE_BYTES {
            bail!("Aggregate Skill exceeds the file or size limit");
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, destination)?;
        return Ok(());
    }
    if !metadata.is_dir() {
        bail!("Unsupported filesystem entry in Skill");
    }
    fs::create_dir_all(destination)?;
    let mut entries: Vec<_> = fs::read_dir(source)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        copy_tree(&entry.path(), &destination.join(entry.file_name()), budget)?;
    }
    Ok(())
}

fn validate_aggregate_directory(root: &Path, expected_name: &str) -> Result<()> {
    let skill_document = fs::read_to_string(root.join("SKILL.md"))?;
    let remainder = skill_document
        .strip_prefix("---\n")
        .ok_or_else(|| anyhow!("Aggregate SKILL.md has no YAML frontmatter"))?;
    let (frontmatter, _) = remainder
        .split_once("\n---\n")
        .ok_or_else(|| anyhow!("Aggregate SKILL.md frontmatter is incomplete"))?;
    let metadata: BTreeMap<String, String> = serde_yaml::from_str(frontmatter)?;
    if metadata.len() != 2
        || metadata.get("name").map(String::as_str) != Some(expected_name)
        || metadata
            .get("description")
            .is_none_or(|description| description.trim().is_empty())
    {
        bail!("Aggregate SKILL.md metadata is invalid");
    }
    let _: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(root.join("references/catalog.yaml"))?)?;
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.path().is_dir() {
                stack.push(entry.path());
            } else if entry.path() != root.join("SKILL.md")
                && entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("SKILL.md")
            {
                bail!("Aggregate Skill still contains a discoverable nested SKILL.md");
            }
        }
    }
    Ok(())
}

fn validate_catalog_only_aggregate(root: &Path, expected_name: &str) -> Result<()> {
    validate_aggregate_directory(root, expected_name)?;

    let mut root_entries = fs::read_dir(root)?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect::<Vec<_>>();
    root_entries.sort();
    if root_entries != ["SKILL.md", "references"] {
        bail!("Aggregate Skill must contain only SKILL.md and references");
    }

    let references = root.join("references");
    let reference_entries = fs::read_dir(&references)?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect::<Vec<_>>();
    if reference_entries != ["catalog.yaml"] {
        bail!("Aggregate Skill references must contain only catalog.yaml");
    }

    let catalog: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(root.join(AGGREGATE_CATALOG_PATH))?)?;
    if catalog["version"].as_u64() != Some(2) {
        bail!("Aggregate catalog version is unsupported");
    }
    let members = catalog["members"]
        .as_sequence()
        .ok_or_else(|| anyhow!("Aggregate catalog members are invalid"))?;
    let mut ids = BTreeSet::new();
    for member in members {
        let mapping = member
            .as_mapping()
            .ok_or_else(|| anyhow!("Aggregate catalog member is invalid"))?;
        for forbidden in ["instructions", "resourcesRoot", "pathBase"] {
            if mapping.contains_key(serde_yaml::Value::String(forbidden.to_string())) {
                bail!("Aggregate catalog contains a legacy member route");
            }
        }
        let id = member["id"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| anyhow!("Aggregate catalog member id is missing"))?;
        if !ids.insert(id) {
            bail!("Aggregate catalog contains duplicate member ids");
        }
        if member["description"]
            .as_str()
            .is_none_or(|value| value.trim().is_empty())
        {
            bail!("Aggregate catalog member description is missing");
        }
    }
    Ok(())
}

fn commit_projection_files(
    plan: &mut ProjectionPlan,
    ssot_root: &Path,
    agents_root: &Path,
) -> Result<()> {
    let mut candidates = BTreeSet::new();
    for directory in &plan.member_directories {
        candidates.insert(ssot_root.join(directory));
        candidates.insert(agents_root.join(directory));
    }
    candidates.extend(plan.replaced_projection_paths.iter().cloned());
    candidates.insert(plan.final_path.clone());
    if let Some(path) = &plan.agents_final_path {
        candidates.insert(path.clone());
    }

    for (index, original) in candidates.into_iter().enumerate() {
        if original == plan.staging_path || !path_exists(&original) {
            continue;
        }
        let parent = original
            .parent()
            .ok_or_else(|| anyhow!("Cannot park root filesystem path"))?;
        let parked = parent.join(format!(".cc-switch-park-{}-{index}", plan.operation_id));
        if path_exists(&parked) {
            bail!("Expert aggregation parking path already exists");
        }
        fs::rename(&original, &parked).with_context(|| {
            format!("park Skill path {} before aggregation", original.display())
        })?;
        plan.parked_paths.push((original, parked));
    }

    fs::rename(&plan.staging_path, &plan.final_path)
        .context("activate aggregate Skill in the canonical store")?;
    plan.activated_paths.push(plan.final_path.clone());
    if let Some(agents_final) = &plan.agents_final_path {
        let temporary = agents_root.join(format!(".cc-switch-project-{}", plan.operation_id));
        if let Err(error) = copy_tree(&plan.final_path, &temporary, &mut CopyBudget::default()) {
            let _ = remove_path(&temporary);
            return Err(error);
        }
        if let Err(error) =
            fs::rename(&temporary, agents_final).context("activate aggregate Skill projection")
        {
            let _ = remove_path(&temporary);
            return Err(error);
        }
        plan.activated_paths.push(agents_final.clone());
    }
    Ok(())
}

fn rollback_projection_files(plan: &mut ProjectionPlan) {
    for path in plan.activated_paths.iter().rev() {
        if let Err(error) = remove_path(path) {
            log::error!("Failed to remove aggregate projection during rollback: {error}");
        }
    }
    for (original, parked) in plan.parked_paths.iter().rev() {
        if path_exists(parked) {
            if let Err(error) = fs::rename(parked, original) {
                log::error!(
                    "Failed to restore parked Skill {}: {error}",
                    original.display()
                );
            }
        }
    }
    if let Err(error) = remove_path(&plan.staging_path) {
        log::warn!("Failed to remove aggregate staging directory: {error}");
    }
}

fn cleanup_projection_parking(plan: &ProjectionPlan) {
    for (_, parked) in &plan.parked_paths {
        if let Err(error) = remove_path(parked) {
            log::warn!(
                "Failed to remove parked Skill after expert aggregation (backup retained): {error}"
            );
        }
    }
}

fn apply_app_projections(plans: &[ProjectionPlan]) -> Result<()> {
    for plan in plans {
        if let Some(previous) = &plan.previous_aggregate_skill {
            for app in previous.apps.enabled_apps() {
                SkillService::remove_from_app_unlocked(&previous.directory, &app)?;
            }
        }
        for skill in &plan.member_skills {
            for app in skill.apps.enabled_apps() {
                SkillService::remove_from_app_unlocked(&skill.directory, &app)?;
            }
        }
        for app in plan.aggregate_skill.apps.enabled_apps() {
            SkillService::sync_to_app_dir_unlocked(&plan.aggregate_skill.directory, &app)?;
        }
    }
    Ok(())
}

fn rollback_app_projections(plans: &[ProjectionPlan]) {
    for plan in plans.iter().rev() {
        for app in plan.aggregate_skill.apps.enabled_apps() {
            if let Err(error) =
                SkillService::remove_from_app_unlocked(&plan.aggregate_skill.directory, &app)
            {
                log::error!("Failed to remove aggregate app projection during rollback: {error}");
            }
        }
        if let Some(previous) = &plan.previous_aggregate_skill {
            for app in previous.apps.enabled_apps() {
                if let Err(error) =
                    SkillService::sync_to_app_dir_unlocked(&previous.directory, &app)
                {
                    log::error!("Failed to restore previous aggregate app projection: {error}");
                }
            }
        }
        for skill in &plan.member_skills {
            for app in skill.apps.enabled_apps() {
                if let Err(error) = SkillService::sync_to_app_dir_unlocked(&skill.directory, &app) {
                    log::error!("Failed to restore Skill app projection during rollback: {error}");
                }
            }
        }
    }
}

fn verify_review_files(review: &SkillScanReview) -> Result<()> {
    let home = get_home_dir();
    let canonical_home = home.canonicalize().unwrap_or_else(|_| home.clone());
    for file in &review.files {
        let relative = Path::new(&file.path);
        if !safe_relative_path(relative) {
            bail!("Scan review contains an unsafe file path");
        }
        let path = home.join(".agents").join(relative);
        let canonical = path
            .canonicalize()
            .with_context(|| format!("Scan review file no longer exists: {}", file.path))?;
        if !canonical.starts_with(&canonical_home) {
            bail!("Scan review file resolves outside the user profile");
        }
        let bytes = fs::read(&canonical)?;
        let hash = format!("{:x}", Sha256::digest(bytes));
        if hash != file.sha256 {
            bail!("Skills changed after scanning; scan again before applying expert teams");
        }
    }
    Ok(())
}

fn projection_directory(
    suggested_skill_name: Option<&str>,
    upstream_key: &str,
    members: &[String],
) -> Result<String> {
    if let Some(suggested) = suggested_skill_name {
        validate_aggregate_skill_name(suggested)?;
        return Ok(suggested.trim().to_string());
    }
    let repo = upstream_key.rsplit('/').next().unwrap_or("skills");
    let mut slug = slugify(repo);
    if slug.is_empty() {
        slug = "skills".to_string();
    }
    slug.push_str("-expert");
    if members.iter().any(|member| member == &slug) {
        let digest = format!("{:x}", Sha256::digest(upstream_key.as_bytes()));
        slug.push('-');
        slug.push_str(&digest[..8]);
    }
    slug.truncate(63);
    Ok(slug.trim_matches('-').to_string())
}

fn slugify(value: &str) -> String {
    let mut result = String::new();
    let mut previous_dash = false;
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            result.push(character.to_ascii_lowercase());
            previous_dash = false;
        } else if !previous_dash && !result.is_empty() {
            result.push('-');
            previous_dash = true;
        }
    }
    result.trim_matches('-').to_string()
}

fn parse_github_source_key(value: &str) -> Result<(&str, &str)> {
    let coordinates = value
        .strip_prefix("github:")
        .ok_or_else(|| anyhow!("Unsupported upstream source"))?;
    coordinates
        .split_once('/')
        .filter(|(owner, repo)| !owner.is_empty() && !repo.is_empty())
        .ok_or_else(|| anyhow!("Invalid GitHub upstream source"))
}

fn merge_apps(target: &mut SkillApps, source: &SkillApps) {
    target.claude |= source.claude;
    target.codex |= source.codex;
    target.gemini |= source.gemini;
    target.grokbuild |= source.grokbuild;
    target.opencode |= source.opencode;
    target.hermes |= source.hermes;
}

fn hash_directory(root: &Path) -> Result<String> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files)?;
    files.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = Sha256::new();
    for (relative, path) in files {
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        hasher.update(fs::read(path)?);
        hasher.update([0]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn read_existing_catalog(root: &Path) -> HashMap<String, ExistingCatalogMember> {
    let path = root.join("references").join("catalog.yaml");
    let Ok(content) = fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_yaml::from_str::<ExistingCatalog>(&content)
        .map(|catalog| {
            catalog
                .members
                .into_iter()
                .map(|member| (member.id.clone(), member))
                .collect()
        })
        .unwrap_or_default()
}

fn collect_files(root: &Path, current: &Path, files: &mut Vec<(String, PathBuf)>) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(current)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            bail!("Aggregate Skill contains an unexpected symlink");
        }
        if metadata.is_dir() {
            collect_files(root, &path, files)?;
        } else if metadata.is_file() {
            files.push((
                path.strip_prefix(root)?
                    .to_string_lossy()
                    .replace('\\', "/"),
                path,
            ));
        }
    }
    Ok(())
}

fn valid_directory(value: &str) -> bool {
    let mut components = Path::new(value).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    left.canonicalize().unwrap_or_else(|_| left.to_path_buf())
        == right.canonicalize().unwrap_or_else(|_| right.to_path_buf())
}

fn path_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn remove_path(path: &Path) -> Result<()> {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if metadata.file_type().is_symlink() || metadata.is_file() {
        fs::remove_file(path).or_else(|error| {
            if metadata.file_type().is_symlink() {
                fs::remove_dir(path).map_err(|_| error)
            } else {
                Err(error)
            }
        })?;
    } else if metadata.is_dir() {
        fs::remove_dir_all(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::{SkillChangeBatchRecord, SkillScanResultRecord};
    use crate::services::skill::SkillStorageLocation;
    use crate::services::skill_scan::SkillScanProviderSummary;
    use serde_json::json;
    use std::ffi::OsString;

    struct TestHomeGuard {
        previous_home: Option<OsString>,
        previous_location: SkillStorageLocation,
    }

    impl TestHomeGuard {
        fn new(home: &Path) -> Self {
            let previous_home = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", home);
            let previous_location = crate::settings::get_skill_storage_location();
            crate::settings::set_skill_storage_location(SkillStorageLocation::CcSwitch)
                .expect("set test storage location");
            Self {
                previous_home,
                previous_location,
            }
        }
    }

    impl Drop for TestHomeGuard {
        fn drop(&mut self) {
            let _ = crate::settings::set_skill_storage_location(self.previous_location);
            match &self.previous_home {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn write_member(root: &Path, directory: &str, name: &str) {
        write_member_with_resource(root, directory, name, "tool");
    }

    fn write_member_with_resource(root: &Path, directory: &str, name: &str, resource: &str) {
        let member = root.join(directory);
        fs::create_dir_all(member.join("scripts")).expect("create member");
        fs::write(
            member.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: test\n---\n\nRun scripts/tool.txt"),
        )
        .expect("write skill");
        fs::write(member.join("scripts/tool.txt"), resource).expect("write resource");
    }

    fn write_agents_lock(home: &Path, directories: &[&str]) {
        let skills = directories
            .iter()
            .map(|directory| {
                (
                    (*directory).to_string(),
                    json!({
                        "source": "owner/repo",
                        "sourceType": "github",
                        "skillPath": format!("skills/{directory}"),
                        "branch": "main"
                    }),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        let agents = home.join(".agents");
        fs::create_dir_all(&agents).expect("create agents root");
        fs::write(
            agents.join(".skill-lock.json"),
            serde_json::to_vec_pretty(&json!({ "skills": skills })).expect("serialize lock"),
        )
        .expect("write agents lock");
    }

    fn installed_skill(directory: &str, apps: SkillApps, now: i64) -> InstalledSkill {
        InstalledSkill {
            id: format!("skill:{directory}"),
            name: directory.to_string(),
            description: Some(format!("{directory} tasks")),
            directory: directory.to_string(),
            repo_owner: Some("owner".to_string()),
            repo_name: Some("repo".to_string()),
            repo_branch: Some("main".to_string()),
            readme_url: None,
            apps,
            installed_at: now,
            content_hash: None,
            updated_at: now,
        }
    }

    fn virtual_member(
        team_id: &str,
        directory: &str,
        source_key: &str,
        sort_index: i64,
    ) -> SkillExpertTeamMemberRecord {
        SkillExpertTeamMemberRecord {
            team_id: team_id.to_string(),
            skill_directory: directory.to_string(),
            skill_name: directory.to_string(),
            description: format!("{directory} tasks"),
            source_key: Some(source_key.to_string()),
            source_owner: None,
            source_repo: None,
            source_branch: None,
            source_skill_path: None,
            instruction_path: None,
            capabilities: vec![format!("{directory} capability")],
            sort_index,
        }
    }

    fn seed_virtual_team(
        db: &Database,
        team_id: &str,
        name: &str,
        members: &[(&str, &str)],
        now: i64,
    ) {
        let team = SkillExpertTeamRecord {
            id: team_id.to_string(),
            name: name.to_string(),
            description: format!("{name} capabilities"),
            categories: Vec::new(),
            kind: "virtual".to_string(),
            upstream_key: None,
            projection_directory: None,
            status: "active".to_string(),
            created_at: now,
            updated_at: now,
        };
        let member_records = members
            .iter()
            .enumerate()
            .map(|(index, (directory, source_key))| {
                virtual_member(
                    team_id,
                    directory,
                    source_key,
                    i64::try_from(index).expect("member index"),
                )
            })
            .collect::<Vec<_>>();
        db.commit_skill_expert_team_changes(&[team], &member_records, &[], &[], now)
            .expect("seed virtual team");
    }

    fn persist_review(
        db: &Database,
        batch_id: &str,
        suggestion_id: &str,
        members: &[(&str, &str, &str)],
        skill_name: &str,
        now: i64,
    ) -> ApplySkillExpertTeamsRequest {
        db.insert_skill_change_batch(&SkillChangeBatchRecord {
            id: batch_id.to_string(),
            status: "ready".to_string(),
            before_snapshot_json: "{}".to_string(),
            before_hash: format!("before-{batch_id}"),
            after_snapshot_json: Some("{}".to_string()),
            after_hash: Some(format!("after-{batch_id}")),
            latest_fingerprint: format!("fingerprint-{batch_id}"),
            changes_json: "[]".to_string(),
            first_event_at: now,
            last_event_at: now,
            ready_at: Some(now),
            created_at: now,
            updated_at: now,
        })
        .expect("insert change batch");

        let skills = members
            .iter()
            .map(|(directory, name, summary)| ScannedSkillSummary {
                directory: (*directory).to_string(),
                name: (*name).to_string(),
                summary: (*summary).to_string(),
                capabilities: vec![format!("{directory} capability")],
                source_key: "github:owner/repo".to_string(),
            })
            .collect::<Vec<_>>();
        let review = SkillScanReview {
            batch_id: batch_id.to_string(),
            status: "review".to_string(),
            provider: SkillScanProviderSummary {
                app_type: "codex".to_string(),
                provider_id: "provider".to_string(),
                provider_name: "Provider".to_string(),
                model_id: "model".to_string(),
                protocol: "openai_chat".to_string(),
            },
            manifest_hash: format!("manifest-{batch_id}"),
            files: Vec::new(),
            input_chars: 0,
            estimated_input_tokens: 0,
            estimated_input_cost: None,
            risk_summary: Default::default(),
            risk_findings: Vec::new(),
            skills,
            teams: vec![ExpertTeamSuggestion {
                id: suggestion_id.to_string(),
                kind: "upstream".to_string(),
                upstream_key: Some("github:owner/repo".to_string()),
                skill_name: Some(skill_name.to_string()),
                name: "Repo experts".to_string(),
                description: "Repository expert Skills".to_string(),
                categories: vec!["engineering".to_string()],
                member_directories: members
                    .iter()
                    .map(|(directory, _, _)| (*directory).to_string())
                    .collect(),
                reason: "same source".to_string(),
                changes_skill_directories: true,
            }],
            reconciled_virtual_team_ids: Vec::new(),
            completed_at: now + 1,
        };
        db.begin_skill_scan(&SkillScanResultRecord {
            batch_id: batch_id.to_string(),
            provider_app_type: "codex".to_string(),
            provider_id: "provider".to_string(),
            model_id: "model".to_string(),
            protocol: "openai_chat".to_string(),
            request_manifest_json: "[]".to_string(),
            manifest_hash: format!("manifest-{batch_id}"),
            input_chars: 0,
            estimated_input_tokens: 0,
            estimated_input_cost: None,
            result_json: None,
            error: None,
            started_at: now,
            completed_at: None,
        })
        .expect("begin scan");
        db.complete_skill_scan(
            batch_id,
            &serde_json::to_string(&review).expect("serialize review"),
            now + 1,
        )
        .expect("complete scan");

        ApplySkillExpertTeamsRequest {
            batch_id: batch_id.to_string(),
            selected_team_ids: vec![suggestion_id.to_string()],
        }
    }

    #[test]
    fn virtual_team_edit_updates_members_and_records_revision() {
        let db = Database::memory().expect("memory db");
        seed_virtual_team(
            &db,
            "team-edit",
            "Original team",
            &[("alpha", "github:alpha/repo"), ("beta", "github:beta/repo")],
            10,
        );
        let mut gamma = installed_skill("gamma", SkillApps::default(), 20);
        gamma.repo_owner = Some("gamma".to_string());
        gamma.repo_name = Some("repo".to_string());
        db.save_skill(&gamma).expect("save gamma candidate");

        let updated = update(
            &db,
            UpdateSkillExpertTeamRequest {
                team_id: "team-edit".to_string(),
                name: "Edited team".to_string(),
                description: "Edited cross-source capabilities".to_string(),
                member_directories: Some(vec!["beta".to_string(), "gamma".to_string()]),
            },
        )
        .expect("update virtual team");

        assert_eq!(updated.name, "Edited team");
        assert_eq!(
            updated
                .members
                .iter()
                .map(|member| member.skill_directory.as_str())
                .collect::<Vec<_>>(),
            ["beta", "gamma"]
        );
        let revision_items = revisions(&db, "team-edit").expect("list revisions");
        assert_eq!(revision_items.len(), 1);
        assert_eq!(revision_items[0].operation, "edit");
        assert_eq!(
            db.get_skill_classification("expert_team", "team-edit")
                .expect("classification")
                .expect("classification row")
                .status,
            "stale"
        );
    }

    #[test]
    fn merge_archives_source_virtual_teams_atomically() {
        let db = Database::memory().expect("memory db");
        seed_virtual_team(
            &db,
            "team-a",
            "Team A",
            &[("alpha", "github:a/repo"), ("beta", "github:b/repo")],
            10,
        );
        seed_virtual_team(
            &db,
            "team-b",
            "Team B",
            &[("gamma", "github:b/repo"), ("delta", "github:c/repo")],
            20,
        );

        let merged = merge_virtual(
            &db,
            MergeSkillExpertTeamsRequest {
                team_ids: vec!["team-a".to_string(), "team-b".to_string()],
                name: "Merged team".to_string(),
                description: "Merged cross-source capabilities".to_string(),
            },
        )
        .expect("merge virtual teams");

        assert_eq!(merged.members.len(), 4);
        assert_eq!(merged.status, "active");
        for team_id in ["team-a", "team-b"] {
            assert_eq!(
                db.get_skill_expert_team(team_id)
                    .expect("source team")
                    .expect("source team row")
                    .status,
                "archived"
            );
            assert_eq!(
                revisions(&db, team_id).expect("merge revision")[0].operation,
                "merge"
            );
        }
    }

    #[test]
    fn split_enforces_member_and_source_boundaries() {
        let db = Database::memory().expect("memory db");
        seed_virtual_team(
            &db,
            "team-split",
            "Split team",
            &[
                ("alpha", "github:a/repo"),
                ("beta", "github:a/repo"),
                ("gamma", "github:b/repo"),
                ("delta", "github:c/repo"),
            ],
            10,
        );

        let error = split_virtual(
            &db,
            SplitSkillExpertTeamRequest {
                team_id: "team-split".to_string(),
                member_directories: vec!["alpha".to_string(), "beta".to_string()],
                name: "Invalid team".to_string(),
                description: "Same-source selection".to_string(),
            },
        )
        .expect_err("same-source split must fail");
        assert!(error.to_string().contains("at least two sources"));
        assert!(revisions(&db, "team-split")
            .expect("no failed revision")
            .is_empty());

        let teams = split_virtual(
            &db,
            SplitSkillExpertTeamRequest {
                team_id: "team-split".to_string(),
                member_directories: vec!["alpha".to_string(), "gamma".to_string()],
                name: "New team".to_string(),
                description: "A valid cross-source split".to_string(),
            },
        )
        .expect("split virtual team");
        assert_eq!(teams.len(), 2);
        assert!(teams.iter().all(|team| team.members.len() == 2));
        assert_eq!(
            revisions(&db, "team-split").expect("split revision")[0].operation,
            "split"
        );
    }

    #[test]
    fn archived_virtual_team_can_be_restored_from_revision() {
        let db = Database::memory().expect("memory db");
        seed_virtual_team(
            &db,
            "team-archive",
            "Archive team",
            &[("alpha", "github:a/repo"), ("beta", "github:b/repo")],
            10,
        );

        archive_virtual(&db, "team-archive").expect("archive virtual team");
        assert_eq!(
            db.get_skill_expert_team("team-archive")
                .expect("archived team")
                .expect("archived team row")
                .status,
            "archived"
        );
        let archive_revision =
            revisions(&db, "team-archive").expect("archive revision")[0].revision;
        let restored =
            restore_revision(&db, "team-archive", archive_revision).expect("restore archived team");
        assert_eq!(restored.status, "active");
        assert_eq!(restored.members.len(), 2);
        assert_eq!(
            revisions(&db, "team-archive").expect("restored revisions")[0].operation,
            "restore"
        );
    }

    #[test]
    #[serial_test::serial]
    fn virtual_team_insights_report_routes_health_and_context_savings() {
        let temp = tempfile::tempdir().expect("tempdir");
        let _home = TestHomeGuard::new(temp.path());
        let agents_skills = temp.path().join(".agents").join("skills");
        write_member(&agents_skills, "alpha", "alpha");
        write_member(&agents_skills, "beta", "beta");
        for directory in ["alpha", "beta"] {
            fs::write(
                agents_skills.join(directory).join("SKILL.md"),
                format!(
                    "---\nname: {directory}\ndescription: test\n---\n\n{}",
                    "Detailed routing instructions. ".repeat(1_000)
                ),
            )
            .expect("write large instructions");
        }
        let db = Database::memory().expect("memory db");
        seed_virtual_team(
            &db,
            "team-health",
            "Healthy team",
            &[("alpha", "github:a/repo"), ("beta", "github:b/repo")],
            10,
        );

        let team = list(&db)
            .expect("list teams")
            .into_iter()
            .find(|team| team.id == "team-health")
            .expect("health team");
        assert_eq!(team.insights.health_status, "healthy");
        assert!(team.insights.health_issues.is_empty());
        assert!(team.insights.routes.iter().all(|route| route.available));
        assert!(team
            .insights
            .routes
            .iter()
            .all(|route| route.estimated_tokens > 0));
        assert!(team.insights.context_budget.estimated_saved_tokens > 0);
        assert_eq!(
            team.insights.context_budget.routed_peak_tokens,
            team.insights.context_budget.catalog_tokens
                + team
                    .insights
                    .routes
                    .iter()
                    .map(|route| route.estimated_tokens)
                    .max()
                    .expect("largest member")
        );
    }

    #[test]
    #[serial_test::serial]
    fn aggregate_projection_is_catalog_only_and_drops_legacy_members() {
        let temp = tempfile::tempdir().expect("tempdir");
        let _home = TestHomeGuard::new(temp.path());
        let agents = temp.path().join("agents");
        let ssot = temp.path().join("ssot");
        let staging = ssot.join("staging");
        let existing = ssot.join("repo-expert");
        let backup = temp.path().join("backup");
        fs::create_dir_all(&agents).expect("agents");
        fs::create_dir_all(&ssot).expect("ssot");
        fs::create_dir_all(backup.join("originals")).expect("backup");
        fs::create_dir_all(existing.join("members/legacy")).expect("legacy aggregate");
        fs::write(
            existing.join("members/legacy/instructions.md"),
            "---\nname: legacy\ndescription: legacy\n---\n",
        )
        .expect("legacy member");
        write_member(&agents, "alpha", "alpha");
        write_member(&agents, "beta", "beta");
        let summaries = [
            ScannedSkillSummary {
                directory: "alpha".to_string(),
                name: "Alpha".to_string(),
                summary: "Alpha tasks".to_string(),
                capabilities: vec!["alpha".to_string()],
                source_key: "github:owner/repo".to_string(),
            },
            ScannedSkillSummary {
                directory: "beta".to_string(),
                name: "Beta".to_string(),
                summary: "Beta tasks".to_string(),
                capabilities: vec!["beta".to_string()],
                source_key: "github:owner/repo".to_string(),
            },
        ];
        let suggestion = ExpertTeamSuggestion {
            id: "team".to_string(),
            kind: "upstream".to_string(),
            upstream_key: Some("github:owner/repo".to_string()),
            skill_name: Some("product-expert".to_string()),
            name: "Repo experts".to_string(),
            description: "Repository expert Skills".to_string(),
            categories: vec!["engineering".to_string()],
            member_directories: vec!["alpha".to_string(), "beta".to_string()],
            reason: "same source".to_string(),
            changes_skill_directories: true,
        };

        build_aggregate_directory(
            &staging,
            &existing,
            &agents,
            &ssot,
            "team",
            "repo-expert",
            &suggestion,
            &summaries.iter().collect::<Vec<_>>(),
            "github:owner/repo",
            None,
            None,
            Some(&backup),
        )
        .expect("build aggregate");

        assert!(staging.join("SKILL.md").is_file());
        assert!(staging.join("references/catalog.yaml").is_file());
        assert!(!staging.join("members").exists());
        assert!(backup.join("originals/alpha/SKILL.md").is_file());
        assert!(backup.join("originals/alpha/scripts/tool.txt").is_file());
        let catalog: serde_yaml::Value = serde_yaml::from_str(
            &fs::read_to_string(staging.join("references/catalog.yaml")).expect("read catalog"),
        )
        .expect("parse catalog");
        assert_eq!(catalog["version"], 2);
        assert_eq!(catalog["members"][0]["description"], "Alpha tasks");
        assert!(catalog["pathBase"].is_null());
        assert!(catalog["members"][0]["instructions"].is_null());
        assert!(catalog["members"][0]["resourcesRoot"].is_null());
        assert_eq!(
            catalog["members"][0]["sourceHash"]
                .as_str()
                .expect("source hash")
                .len(),
            64
        );
        assert!(catalog["members"][0]["sourceTokens"]
            .as_u64()
            .is_some_and(|tokens| tokens > 0));
        assert!(!fs::read_to_string(staging.join("SKILL.md"))
            .expect("read aggregate skill")
            .contains("members/"));
        let reference_files = fs::read_dir(staging.join("references"))
            .expect("read references")
            .map(|entry| {
                entry
                    .expect("reference entry")
                    .file_name()
                    .to_string_lossy()
                    .to_string()
            })
            .collect::<Vec<_>>();
        assert_eq!(reference_files, ["catalog.yaml"]);
        validate_catalog_only_aggregate(&staging, "repo-expert")
            .expect("validate compact aggregate");
    }

    #[test]
    fn projection_directory_uses_skill_compatible_slug() {
        assert_eq!(
            projection_directory(None, "github:Owner/My Skills", &[]).expect("fallback name"),
            "my-skills-expert"
        );
        assert_eq!(
            projection_directory(Some("feishu-expert"), "github:larksuite/cli", &[])
                .expect("business-domain name"),
            "feishu-expert"
        );
        assert!(projection_directory(Some("cli-expert"), "github:larksuite/cli", &[]).is_err());
    }

    #[test]
    #[serial_test::serial]
    fn upstream_discovery_uses_formal_root_and_rejects_invalid_fixtures() {
        let temp = tempfile::tempdir().expect("tempdir");
        let _home = TestHomeGuard::new(temp.path());
        write_agents_lock(temp.path(), &["lark-doc", "lark-base"]);
        let repository = temp.path().join("repository");

        write_member(&repository.join("skills"), "lark-doc", "lark-doc");
        write_member(&repository.join("skills"), "lark-new", "lark-new");
        let invalid = repository.join("skills/bad-skill-no-frontmatter");
        fs::create_dir_all(&invalid).expect("create invalid fixture");
        fs::write(invalid.join("SKILL.md"), "No frontmatter").expect("write invalid fixture");

        write_member(
            &repository.join("scripts/skill-format-check/tests"),
            "good-skill",
            "good-skill",
        );
        write_member(
            &repository.join("internal/qualitygate/skillscan/testdata/skills"),
            "lark-demo",
            "lark-demo",
        );
        write_member(
            &repository.join("tests/cli_e2e/skills"),
            "cli-e2e-testcase-writer",
            "cli-e2e-testcase-writer",
        );

        let mut old_member = virtual_member("team", "lark-doc", "github:owner/repo", 0);
        old_member.source_skill_path = Some("skills/lark-doc/SKILL.md".to_string());
        let repo = SkillRepo {
            owner: "owner".to_string(),
            name: "repo".to_string(),
            branch: "main".to_string(),
            enabled: true,
        };

        let candidates = discover_upstream_skills(
            &SkillService,
            &repository,
            &repo,
            "github:owner/repo",
            &[old_member],
        )
        .expect("discover formal Skills");
        let directories = candidates
            .iter()
            .map(|candidate| candidate.discovered.directory.as_str())
            .collect::<Vec<_>>();
        assert_eq!(directories, ["skills/lark-doc", "skills/lark-new"]);
        assert!(candidates.iter().all(|candidate| !candidate
            .metadata
            .description
            .trim()
            .is_empty()));
    }

    #[test]
    #[serial_test::serial]
    fn aggregate_projection_updates_added_modified_and_removed_members() {
        let temp = tempfile::tempdir().expect("tempdir");
        let _home = TestHomeGuard::new(temp.path());
        let agents_skills = temp.path().join(".agents").join("skills");
        fs::create_dir_all(&agents_skills).expect("create agents skills");
        write_member_with_resource(&agents_skills, "alpha", "alpha", "alpha-v1");
        write_member_with_resource(&agents_skills, "beta", "beta", "beta-v1");
        write_member_with_resource(&agents_skills, "gamma", "gamma", "gamma-v1");
        write_agents_lock(temp.path(), &["alpha", "beta", "gamma"]);

        let db = Database::memory().expect("memory db");
        for directory in ["alpha", "beta", "gamma"] {
            db.save_skill(&installed_skill(directory, SkillApps::default(), 10))
                .expect("save member");
        }
        let initial = apply(
            &db,
            persist_review(
                &db,
                "batch-initial",
                "team-initial",
                &[
                    ("alpha", "Alpha", "Alpha tasks"),
                    ("beta", "Beta", "Beta tasks"),
                    ("gamma", "Gamma", "Gamma tasks"),
                ],
                "product-expert",
                20,
            ),
        )
        .expect("apply initial aggregate");
        assert_eq!(initial.projection_directories, ["product-expert"]);
        assert_eq!(initial.backup_paths.len(), 1);
        assert!(Path::new(&initial.backup_paths[0]).is_dir());

        let aggregate = temp
            .path()
            .join(".cc-switch")
            .join("skills")
            .join("product-expert");
        assert!(!aggregate.join("members").exists());
        assert!(!agents_skills.join("alpha").exists());
        let initial_catalog = read_existing_catalog(&aggregate);
        assert_eq!(initial_catalog.len(), 3);
        assert!(initial_catalog
            .values()
            .all(|member| member.source_hash.is_some() && member.source_tokens > 0));

        write_member_with_resource(&agents_skills, "beta", "beta", "beta-v2");
        write_member_with_resource(&agents_skills, "delta", "delta", "delta-v1");
        write_agents_lock(temp.path(), &["beta", "gamma", "delta"]);
        db.save_skill(&installed_skill("beta", SkillApps::default(), 30))
            .expect("save updated beta");
        db.save_skill(&installed_skill("delta", SkillApps::default(), 30))
            .expect("save added delta");

        let updated = apply(
            &db,
            persist_review(
                &db,
                "batch-update",
                "team-update",
                &[
                    ("beta", "Beta", "Beta tasks v2"),
                    ("gamma", "Gamma", "Gamma tasks"),
                    ("delta", "Delta", "Delta tasks"),
                ],
                "workspace-expert",
                40,
            ),
        )
        .expect("apply updated aggregate");

        assert_eq!(updated.projection_directories, ["workspace-expert"]);
        assert_eq!(updated.backup_paths.len(), 1);
        assert!(Path::new(&updated.backup_paths[0]).is_dir());
        assert!(!aggregate.exists());
        let renamed_aggregate = temp
            .path()
            .join(".cc-switch")
            .join("skills")
            .join("workspace-expert");
        assert!(!renamed_aggregate.join("members").exists());

        let catalog: serde_yaml::Value = serde_yaml::from_str(
            &fs::read_to_string(renamed_aggregate.join("references/catalog.yaml"))
                .expect("read catalog"),
        )
        .expect("parse catalog");
        let catalog_members = catalog["members"]
            .as_sequence()
            .expect("catalog members")
            .iter()
            .map(|member| member["id"].as_str().expect("member id"))
            .collect::<Vec<_>>();
        assert_eq!(catalog_members, ["beta", "gamma", "delta"]);
        assert!(catalog["members"]
            .as_sequence()
            .expect("catalog members")
            .iter()
            .all(|member| member["instructions"].is_null()
                && member["resourcesRoot"].is_null()
                && member["sourceHash"].as_str().is_some()));

        let teams = list(&db).expect("list teams");
        assert_eq!(teams.len(), 1);
        assert_eq!(teams[0].id, "team-initial");
        assert_eq!(
            teams[0]
                .members
                .iter()
                .map(|member| member.skill_directory.as_str())
                .collect::<Vec<_>>(),
            ["beta", "gamma", "delta"]
        );
        assert!(teams[0]
            .members
            .iter()
            .all(|member| { member.instruction_path.as_deref() == Some(AGGREGATE_CATALOG_PATH) }));
        let installed = db.get_all_installed_skills().expect("installed skills");
        assert_eq!(installed.len(), 1);
        assert!(installed.contains_key("expert:team-initial"));
        assert!(temp
            .path()
            .join(".cc-switch/skill-expert-backups/batch-initial/team-initial")
            .is_dir());
        assert!(temp
            .path()
            .join(".cc-switch/skill-expert-backups/batch-update/team-initial")
            .is_dir());

        write_member_with_resource(&agents_skills, "gamma", "gamma", "gamma-v2");
        write_agents_lock(temp.path(), &["gamma"]);
        db.save_skill(&installed_skill("gamma", SkillApps::default(), 50))
            .expect("save remaining gamma");

        apply(
            &db,
            persist_review(
                &db,
                "batch-single",
                "team-single-suggestion",
                &[("gamma", "Gamma", "Gamma tasks v2")],
                "workspace-expert",
                60,
            ),
        )
        .expect("shrink existing aggregate to one member");

        assert!(!renamed_aggregate.join("members").exists());
        let compact_catalog = read_existing_catalog(&renamed_aggregate);
        assert_eq!(compact_catalog.len(), 1);
        assert!(compact_catalog.contains_key("gamma"));
        let teams = list(&db).expect("list single-member team");
        assert_eq!(teams.len(), 1);
        assert_eq!(teams[0].id, "team-initial");
        assert_eq!(teams[0].members.len(), 1);
        assert_eq!(teams[0].members[0].skill_directory, "gamma");
        let installed = db.get_all_installed_skills().expect("installed skills");
        assert_eq!(installed.len(), 1);
        assert!(installed.contains_key("expert:team-initial"));
        assert!(temp
            .path()
            .join(".cc-switch/skill-expert-backups/batch-single/team-initial")
            .is_dir());
    }

    #[test]
    #[serial_test::serial]
    fn projection_failure_restores_original_skills_without_committing_database() {
        let temp = tempfile::tempdir().expect("tempdir");
        let _home = TestHomeGuard::new(temp.path());
        let agents_skills = temp.path().join(".agents").join("skills");
        fs::create_dir_all(&agents_skills).expect("create agents skills");
        write_member_with_resource(&agents_skills, "alpha", "alpha", "alpha-v1");
        write_member_with_resource(&agents_skills, "beta", "beta", "beta-v1");
        write_agents_lock(temp.path(), &["alpha", "beta"]);

        let db = Database::memory().expect("memory db");
        let apps = SkillApps {
            claude: true,
            ..SkillApps::default()
        };
        db.save_skill(&installed_skill("alpha", apps.clone(), 10))
            .expect("save alpha");
        db.save_skill(&installed_skill("beta", apps, 10))
            .expect("save beta");
        fs::write(temp.path().join(".claude"), "blocks skills directory")
            .expect("create projection blocker");

        let error = apply(
            &db,
            persist_review(
                &db,
                "batch-rollback",
                "team-rollback",
                &[
                    ("alpha", "Alpha", "Alpha tasks"),
                    ("beta", "Beta", "Beta tasks"),
                ],
                "product-expert",
                20,
            ),
        )
        .expect_err("app projection should fail");
        assert!(!error.to_string().is_empty());

        assert_eq!(
            fs::read_to_string(agents_skills.join("alpha/scripts/tool.txt"))
                .expect("alpha restored"),
            "alpha-v1"
        );
        assert_eq!(
            fs::read_to_string(agents_skills.join("beta/scripts/tool.txt")).expect("beta restored"),
            "beta-v1"
        );
        assert!(!agents_skills.join("product-expert").exists());
        assert!(!temp
            .path()
            .join(".cc-switch/skills/product-expert")
            .exists());
        assert!(temp
            .path()
            .join(".cc-switch/skill-expert-backups/batch-rollback/team-rollback")
            .is_dir());

        let installed = db.get_all_installed_skills().expect("installed skills");
        assert_eq!(installed.len(), 2);
        assert!(installed.contains_key("skill:alpha"));
        assert!(installed.contains_key("skill:beta"));
        assert!(list(&db).expect("list teams").is_empty());
        assert_eq!(
            db.get_skill_change_batch("batch-rollback")
                .expect("get batch")
                .expect("batch exists")
                .status,
            "review"
        );
    }
}
