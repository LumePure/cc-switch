//! File-level update analysis and persisted update policy for Skills.

use crate::database::{Database, SkillUpdatePolicyRecord};
use crate::services::skill_risk::{scan_directory, summarize, SkillRiskFinding, SkillRiskSummary};
use anyhow::{bail, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_DIFF_FILES: usize = 20_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillFileChange {
    pub path: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdatePolicy {
    pub skill_id: String,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored_hash: Option<String>,
    pub trusted: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdateAnalysis {
    pub file_changes: Vec<SkillFileChange>,
    pub local_risk_summary: SkillRiskSummary,
    pub remote_risk_summary: SkillRiskSummary,
    pub remote_risk_findings: Vec<SkillRiskFinding>,
    pub high_risk_delta: i64,
}

pub fn get_policy(db: &Database, skill_id: &str) -> Result<SkillUpdatePolicy> {
    Ok(db
        .get_skill_update_policy(skill_id)?
        .map(Into::into)
        .unwrap_or_else(|| SkillUpdatePolicy {
            skill_id: skill_id.to_string(),
            mode: "review".to_string(),
            pinned_ref: None,
            ignored_hash: None,
            trusted: false,
            updated_at: 0,
        }))
}

pub fn save_policy(db: &Database, mut policy: SkillUpdatePolicy) -> Result<SkillUpdatePolicy> {
    let _state_guard = crate::services::skill::skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()?;

    policy.skill_id = policy.skill_id.trim().to_string();
    if policy.skill_id.is_empty() {
        bail!("Skill update policy requires a Skill id");
    }
    policy.mode = policy.mode.trim().to_ascii_lowercase();
    if !matches!(
        policy.mode.as_str(),
        "review" | "auto" | "pinned" | "ignore"
    ) {
        bail!("Unknown Skill update policy mode: {}", policy.mode);
    }
    policy.pinned_ref = normalize_optional(policy.pinned_ref);
    policy.ignored_hash = normalize_optional(policy.ignored_hash);
    if policy.mode == "pinned" && policy.pinned_ref.is_none() {
        bail!("Pinned Skill update policy requires a branch, tag, or commit ref");
    }
    if policy.mode != "pinned" {
        policy.pinned_ref = None;
    }
    if policy.mode != "ignore" {
        policy.ignored_hash = None;
    }
    policy.updated_at = Utc::now().timestamp();
    db.save_skill_update_policy(&SkillUpdatePolicyRecord::from(&policy))?;
    Ok(policy)
}

pub fn analyze(skill_directory: &str, local: &Path, remote: &Path) -> SkillUpdateAnalysis {
    let file_changes = diff_directories(local, remote);
    let local_findings = scan_directory(skill_directory, local);
    let remote_risk_findings = scan_directory(skill_directory, remote);
    let local_risk_summary = summarize(&local_findings);
    let remote_risk_summary = summarize(&remote_risk_findings);
    let high_risk_delta = i64::try_from(remote_risk_summary.high).unwrap_or(i64::MAX)
        - i64::try_from(local_risk_summary.high).unwrap_or(i64::MAX);
    SkillUpdateAnalysis {
        file_changes,
        local_risk_summary,
        remote_risk_summary,
        remote_risk_findings,
        high_risk_delta,
    }
}

fn diff_directories(local: &Path, remote: &Path) -> Vec<SkillFileChange> {
    let local_files = file_hashes(local);
    let remote_files = file_hashes(remote);
    let mut removed = BTreeMap::new();
    let mut added = BTreeMap::new();
    let mut changes = Vec::new();

    for (path, hash) in &local_files {
        match remote_files.get(path) {
            None => {
                removed.insert(path.clone(), hash.clone());
            }
            Some(remote_hash) if remote_hash != hash => changes.push(SkillFileChange {
                path: path.clone(),
                kind: "modified".to_string(),
                previous_path: None,
            }),
            _ => {}
        }
    }
    for (path, hash) in &remote_files {
        if !local_files.contains_key(path) {
            added.insert(path.clone(), hash.clone());
        }
    }

    let mut removed_by_hash: HashMap<&str, Vec<&str>> = HashMap::new();
    for (path, hash) in &removed {
        removed_by_hash
            .entry(hash.as_str())
            .or_default()
            .push(path.as_str());
    }
    let mut renamed_removed = BTreeSet::new();
    let mut renamed_added = BTreeSet::new();
    for (new_path, hash) in &added {
        let Some(candidates) = removed_by_hash.get(hash.as_str()) else {
            continue;
        };
        let Some(previous_path) = candidates
            .iter()
            .find(|path| !renamed_removed.contains(**path))
        else {
            continue;
        };
        renamed_removed.insert((*previous_path).to_string());
        renamed_added.insert(new_path.clone());
        changes.push(SkillFileChange {
            path: new_path.clone(),
            kind: "renamed".to_string(),
            previous_path: Some((*previous_path).to_string()),
        });
    }
    for path in removed.keys() {
        if !renamed_removed.contains(path) {
            changes.push(SkillFileChange {
                path: path.clone(),
                kind: "removed".to_string(),
                previous_path: None,
            });
        }
    }
    for path in added.keys() {
        if !renamed_added.contains(path) {
            changes.push(SkillFileChange {
                path: path.clone(),
                kind: "added".to_string(),
                previous_path: None,
            });
        }
    }
    changes.sort_by(|left, right| left.path.cmp(&right.path).then(left.kind.cmp(&right.kind)));
    changes
}

fn file_hashes(root: &Path) -> BTreeMap<String, String> {
    if !root.is_dir() {
        return BTreeMap::new();
    }
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut queue = VecDeque::from([canonical_root.clone()]);
    let mut files = BTreeMap::new();
    while let Some(directory) = queue.pop_front() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if files.len() >= MAX_DIFF_FILES {
                return files;
            }
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if !ignored_directory(&path) {
                    queue.push_back(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let relative = path.strip_prefix(&canonical_root).unwrap_or(&path);
            let logical = relative.to_string_lossy().replace('\\', "/");
            files.insert(logical, format!("{:x}", Sha256::digest(bytes)));
        }
    }
    files
}

fn ignored_directory(path: &PathBuf) -> bool {
    path.file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|name| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                ".git" | "node_modules" | "target" | "dist" | "build" | ".venv"
            )
        })
}

fn normalize_optional(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}

impl From<SkillUpdatePolicyRecord> for SkillUpdatePolicy {
    fn from(record: SkillUpdatePolicyRecord) -> Self {
        Self {
            skill_id: record.skill_id,
            mode: record.mode,
            pinned_ref: record.pinned_ref,
            ignored_hash: record.ignored_hash,
            trusted: record.trusted,
            updated_at: record.updated_at,
        }
    }
}

impl From<&SkillUpdatePolicy> for SkillUpdatePolicyRecord {
    fn from(policy: &SkillUpdatePolicy) -> Self {
        Self {
            skill_id: policy.skill_id.clone(),
            mode: policy.mode.clone(),
            pinned_ref: policy.pinned_ref.clone(),
            ignored_hash: policy.ignored_hash.clone(),
            trusted: policy.trusted,
            updated_at: policy.updated_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_renames_by_content_hash() {
        let local = tempfile::tempdir().expect("local");
        let remote = tempfile::tempdir().expect("remote");
        fs::write(local.path().join("old.md"), "same").expect("write local");
        fs::write(remote.path().join("new.md"), "same").expect("write remote");
        assert_eq!(
            diff_directories(local.path(), remote.path()),
            vec![SkillFileChange {
                path: "new.md".to_string(),
                kind: "renamed".to_string(),
                previous_path: Some("old.md".to_string()),
            }]
        );
    }

    #[test]
    fn analysis_reports_file_changes_and_new_high_risk_findings() {
        let local = tempfile::tempdir().expect("local");
        let remote = tempfile::tempdir().expect("remote");
        fs::write(local.path().join("SKILL.md"), "safe instructions").expect("write local skill");
        fs::write(local.path().join("removed.txt"), "removed").expect("write removed file");
        fs::write(remote.path().join("SKILL.md"), "updated instructions")
            .expect("write remote skill");
        fs::write(
            remote.path().join("run.ps1"),
            "Invoke-Expression $env:COMMAND",
        )
        .expect("write risky script");

        let analysis = analyze("sample", local.path(), remote.path());
        assert_eq!(
            analysis
                .file_changes
                .iter()
                .map(|change| (change.path.as_str(), change.kind.as_str()))
                .collect::<Vec<_>>(),
            [
                ("SKILL.md", "modified"),
                ("removed.txt", "removed"),
                ("run.ps1", "added"),
            ]
        );
        assert_eq!(analysis.local_risk_summary.high, 0);
        assert_eq!(analysis.remote_risk_summary.high, 1);
        assert_eq!(analysis.high_risk_delta, 1);
        assert!(analysis
            .remote_risk_findings
            .iter()
            .any(|finding| finding.category == "dangerous-command"));
        assert!(analysis
            .remote_risk_findings
            .iter()
            .all(|finding| !finding.indicator.contains("COMMAND")));
    }
}
