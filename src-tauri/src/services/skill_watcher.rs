//! Persistent change batching for `~/.agents/skills` and `.skill-lock.json`.

use crate::config::get_home_dir;
use crate::database::{Database, SkillChangeBatchRecord, SkillWatchStateRecord};
use anyhow::{Context, Result};
use chrono::Utc;
use once_cell::sync::OnceCell;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;

pub const SKILLS_CHANGE_BATCH_READY_EVENT: &str = "skills-change-batch-ready";

static ACTIVE_WATCHER: OnceCell<Arc<SkillWatcher>> = OnceCell::new();

#[derive(Debug, Clone)]
struct SkillWatcherConfig {
    poll_interval: Duration,
    quiet_period: Duration,
    stability_interval: Duration,
    content_audit_interval: Duration,
}

impl Default for SkillWatcherConfig {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_secs(2),
            quiet_period: Duration::from_secs(60),
            stability_interval: Duration::from_secs(1),
            content_audit_interval: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct SkillSnapshotEntry {
    kind: String,
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link_target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct SkillSnapshot {
    version: u8,
    entries: BTreeMap<String, SkillSnapshotEntry>,
    skill_hashes: BTreeMap<String, String>,
}

impl SkillSnapshot {
    fn empty() -> Self {
        Self {
            version: 1,
            entries: BTreeMap::new(),
            skill_hashes: BTreeMap::new(),
        }
    }

    fn rebuild_skill_hashes(&mut self) {
        let mut grouped: BTreeMap<String, Vec<(&str, &SkillSnapshotEntry)>> = BTreeMap::new();
        for (path, entry) in &self.entries {
            let Some(relative) = path.strip_prefix("skills/") else {
                continue;
            };
            let skill = relative
                .split_once('/')
                .map(|(skill, _)| skill)
                .unwrap_or(relative);
            if !skill.is_empty() {
                grouped
                    .entry(skill.to_string())
                    .or_default()
                    .push((path, entry));
            }
        }

        self.skill_hashes = grouped
            .into_iter()
            .map(|(skill, entries)| {
                let mut hasher = Sha256::new();
                let prefix = format!("skills/{skill}");
                for (path, entry) in entries {
                    let relative_path = path
                        .strip_prefix(&prefix)
                        .unwrap_or(path)
                        .trim_start_matches('/');
                    hash_snapshot_entry(&mut hasher, relative_path, entry);
                }
                (skill, format!("{:x}", hasher.finalize()))
            })
            .collect();
    }

    fn hash(&self) -> Result<String> {
        let encoded = serde_json::to_vec(self).context("serialize Skills snapshot")?;
        Ok(format!("{:x}", Sha256::digest(encoded)))
    }

    fn to_json(&self) -> Result<String> {
        serde_json::to_string(self).context("serialize Skills snapshot")
    }

    fn from_json(value: &str) -> Result<Self> {
        serde_json::from_str(value).context("parse persisted Skills snapshot")
    }
}

#[derive(Debug, Clone)]
struct HashedSnapshot {
    snapshot: SkillSnapshot,
    hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillChange {
    pub kind: String,
    pub skill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_skill: Option<String>,
    pub changed_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillChangeBatchSummary {
    pub id: String,
    pub status: String,
    pub changes: Vec<SkillChange>,
    pub first_event_at: i64,
    pub last_event_at: i64,
    pub ready_at: Option<i64>,
}

impl TryFrom<SkillChangeBatchRecord> for SkillChangeBatchSummary {
    type Error = anyhow::Error;

    fn try_from(record: SkillChangeBatchRecord) -> Result<Self> {
        let changes = serde_json::from_str(&record.changes_json)
            .context("parse persisted Skills change list")?;
        Ok(Self {
            id: record.id,
            status: record.status,
            changes,
            first_event_at: record.first_event_at,
            last_event_at: record.last_event_at,
            ready_at: record.ready_at,
        })
    }
}

enum WatcherControl {
    SelfWriteFinished { before: Option<HashedSnapshot> },
}

struct SkillWatcher {
    db: Arc<Database>,
    home: PathBuf,
    config: SkillWatcherConfig,
    suppression_depth: AtomicUsize,
    self_write_before: Mutex<Option<HashedSnapshot>>,
    control_tx: mpsc::UnboundedSender<WatcherControl>,
}

pub struct SkillWriteGuard {
    watcher: Arc<SkillWatcher>,
}

impl Drop for SkillWriteGuard {
    fn drop(&mut self) {
        if self
            .watcher
            .suppression_depth
            .fetch_sub(1, Ordering::AcqRel)
            != 1
        {
            return;
        }

        let before = self
            .watcher
            .self_write_before
            .lock()
            .map(|mut value| value.take())
            .unwrap_or_else(|error| {
                log::error!("Skills watcher self-write snapshot lock poisoned: {error}");
                None
            });

        if self
            .watcher
            .control_tx
            .send(WatcherControl::SelfWriteFinished { before })
            .is_err()
        {
            log::warn!("Skills watcher stopped before self-write baseline refresh");
        }
    }
}

/// Marks a CC Switch-owned filesystem mutation. The watcher folds the mutation
/// into its baseline instead of presenting it as an external change.
pub fn begin_self_write() -> Option<SkillWriteGuard> {
    if crate::settings::get_skills_external_management() {
        return None;
    }
    let watcher = ACTIVE_WATCHER.get()?.clone();
    if watcher.suppression_depth.fetch_add(1, Ordering::AcqRel) == 0 {
        let before = match build_content_snapshot(&watcher.home) {
            Ok(snapshot) => Some(snapshot),
            Err(error) => {
                log::error!("Failed to snapshot Skills before CC Switch write: {error:#}");
                None
            }
        };
        match watcher.self_write_before.lock() {
            Ok(mut value) => *value = before,
            Err(error) => {
                log::error!("Skills watcher self-write snapshot lock poisoned: {error}")
            }
        }
    }
    Some(SkillWriteGuard { watcher })
}

pub fn start(db: Arc<Database>, app_handle: AppHandle) {
    let (control_tx, control_rx) = mpsc::unbounded_channel();
    let watcher = Arc::new(SkillWatcher {
        db,
        home: get_home_dir(),
        config: SkillWatcherConfig::default(),
        suppression_depth: AtomicUsize::new(0),
        self_write_before: Mutex::new(None),
        control_tx,
    });

    if ACTIVE_WATCHER.set(watcher.clone()).is_err() {
        log::warn!("Skills watcher already started; duplicate start ignored");
        return;
    }

    tauri::async_runtime::spawn(async move {
        if let Err(error) = run_watcher(watcher, control_rx, Some(app_handle)).await {
            log::error!("Skills watcher stopped: {error:#}");
        }
    });
}

struct WatchRuntime {
    fingerprint: String,
    collecting: Option<SkillChangeBatchRecord>,
    last_content_audit: Instant,
}

async fn run_watcher(
    watcher: Arc<SkillWatcher>,
    mut control_rx: mpsc::UnboundedReceiver<WatcherControl>,
    app_handle: Option<AppHandle>,
) -> Result<()> {
    let mut runtime = None;
    let mut interval = tokio::time::interval(watcher.config.poll_interval);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval.tick().await;

    loop {
        tokio::select! {
            _ = interval.tick() => {
                if crate::settings::get_skills_external_management() {
                    runtime = None;
                    continue;
                }
                if runtime.is_none() {
                    runtime = Some(initialize_runtime(&watcher)?);
                }
                if watcher.suppression_depth.load(Ordering::Acquire) == 0 {
                    if let Err(error) = poll_once(&watcher, runtime.as_mut().expect("initialized watcher"), app_handle.as_ref()).await {
                        log::warn!("Skills watcher poll failed; retrying: {error:#}");
                    }
                }
            }
            control = control_rx.recv() => {
                let Some(control) = control else {
                    return Ok(());
                };
                if crate::settings::get_skills_external_management() {
                    runtime = None;
                    continue;
                }
                let Some(runtime) = runtime.as_mut() else { continue; };
                if let Err(error) = handle_control(&watcher, runtime, control).await {
                    log::warn!("Skills watcher control update failed; retrying on next poll: {error:#}");
                }
            }
        }
    }
}

fn initialize_runtime(watcher: &SkillWatcher) -> Result<WatchRuntime> {
    let _state_guard = crate::services::skill::skill_state_write_guard();
    if crate::settings::get_skills_external_management() {
        return Ok(WatchRuntime {
            fingerprint: String::new(),
            collecting: None,
            last_content_audit: Instant::now(),
        });
    }
    let fingerprint = compute_metadata_fingerprint(&watcher.home)?;
    let now = Utc::now().timestamp();
    let mut collecting = watcher.db.get_collecting_skill_change_batch()?;

    let state = match watcher.db.get_skill_watch_state()? {
        Some(state) if SkillSnapshot::from_json(&state.snapshot_json).is_ok() => state,
        Some(_) => {
            log::warn!("Persisted Skills watcher snapshot is invalid; rebuilding baseline");
            let current = build_content_snapshot(&watcher.home)?;
            let state = watch_state_from_snapshot(&current, &fingerprint, now)?;
            watcher.db.upsert_skill_watch_state(&state)?;
            if let Some(batch) = collecting.take() {
                let _ = watcher
                    .db
                    .set_skill_change_batch_status(&batch.id, "failed", now)?;
            }
            state
        }
        None => {
            let current = build_content_snapshot(&watcher.home)?;
            let state = watch_state_from_snapshot(&current, &fingerprint, now)?;
            watcher.db.upsert_skill_watch_state(&state)?;
            state
        }
    };

    if let Some(batch) = collecting.as_mut() {
        if batch.latest_fingerprint != fingerprint {
            watcher
                .db
                .touch_collecting_skill_change_batch(&batch.id, &fingerprint, now)?;
            batch.latest_fingerprint = fingerprint.clone();
            batch.last_event_at = now;
            batch.updated_at = now;
        }
    } else if state.fingerprint != fingerprint {
        collecting = Some(create_collecting_batch(watcher, &state, &fingerprint, now)?);
    }

    Ok(WatchRuntime {
        fingerprint,
        collecting,
        last_content_audit: Instant::now(),
    })
}

async fn poll_once(
    watcher: &SkillWatcher,
    runtime: &mut WatchRuntime,
    app_handle: Option<&AppHandle>,
) -> Result<()> {
    if crate::settings::get_skills_external_management() {
        return Ok(());
    }
    let fingerprint = compute_metadata_fingerprint(&watcher.home)?;
    let now = Utc::now().timestamp();

    if fingerprint != runtime.fingerprint {
        observe_change(watcher, runtime, fingerprint, now)?;
        return Ok(());
    }

    if runtime.collecting.is_none()
        && runtime.last_content_audit.elapsed() >= watcher.config.content_audit_interval
    {
        runtime.last_content_audit = Instant::now();
        let current = build_content_snapshot_async(watcher.home.clone()).await?;
        let _state_guard = crate::services::skill::skill_state_write_guard();
        if crate::settings::get_skills_external_management() {
            return Ok(());
        }
        let state = watcher
            .db
            .get_skill_watch_state()?
            .context("Skills watcher baseline is missing")?;
        if current.hash != state.snapshot_hash {
            runtime.collecting = Some(create_collecting_batch(
                watcher,
                &state,
                &runtime.fingerprint,
                now,
            )?);
            return Ok(());
        }
    }

    let Some(batch) = runtime.collecting.as_ref() else {
        return Ok(());
    };
    let quiet_seconds = watcher.config.quiet_period.as_secs() as i64;
    if now.saturating_sub(batch.last_event_at) < quiet_seconds {
        return Ok(());
    }

    let first = build_content_snapshot_async(watcher.home.clone()).await?;
    tokio::time::sleep(watcher.config.stability_interval).await;
    if watcher.suppression_depth.load(Ordering::Acquire) > 0 {
        return Ok(());
    }
    let second = build_content_snapshot_async(watcher.home.clone()).await?;
    let _state_guard = crate::services::skill::skill_state_write_guard();
    if crate::settings::get_skills_external_management() {
        return Ok(());
    }
    let confirmed_fingerprint = compute_metadata_fingerprint(&watcher.home)?;

    if first.hash != second.hash || confirmed_fingerprint != runtime.fingerprint {
        let batch = runtime
            .collecting
            .as_mut()
            .context("collecting Skills batch disappeared")?;
        watcher
            .db
            .touch_collecting_skill_change_batch(&batch.id, &confirmed_fingerprint, now)?;
        batch.latest_fingerprint = confirmed_fingerprint.clone();
        batch.last_event_at = now;
        batch.updated_at = now;
        runtime.fingerprint = confirmed_fingerprint;
        return Ok(());
    }

    let batch = runtime
        .collecting
        .as_ref()
        .context("collecting Skills batch disappeared")?;
    let before = SkillSnapshot::from_json(&batch.before_snapshot_json)?;
    let changes = diff_snapshots(&before, &second.snapshot);
    let status = if changes.is_empty() {
        "dismissed"
    } else {
        "ready"
    };
    let after_json = second.snapshot.to_json()?;
    let changes_json = serde_json::to_string(&changes).context("serialize Skills changes")?;
    let finalized = watcher.db.finalize_skill_change_batch(
        &batch.id,
        &after_json,
        &second.hash,
        &confirmed_fingerprint,
        &changes_json,
        status,
        now,
    )?;

    if finalized && status == "ready" {
        let summary = SkillChangeBatchSummary {
            id: batch.id.clone(),
            status: status.to_string(),
            changes,
            first_event_at: batch.first_event_at,
            last_event_at: batch.last_event_at,
            ready_at: Some(now),
        };
        if let Some(app_handle) = app_handle {
            if let Err(error) = app_handle.emit(SKILLS_CHANGE_BATCH_READY_EVENT, &summary) {
                log::warn!("Failed to emit Skills change batch event: {error}");
            }
        }
    }

    runtime.collecting = None;
    runtime.fingerprint = confirmed_fingerprint;
    runtime.last_content_audit = Instant::now();
    Ok(())
}

fn observe_change(
    watcher: &SkillWatcher,
    runtime: &mut WatchRuntime,
    fingerprint: String,
    now: i64,
) -> Result<()> {
    let _state_guard = crate::services::skill::skill_state_write_guard();
    if crate::settings::get_skills_external_management() {
        return Ok(());
    }
    if let Some(batch) = runtime.collecting.as_mut() {
        watcher
            .db
            .touch_collecting_skill_change_batch(&batch.id, &fingerprint, now)?;
        batch.latest_fingerprint = fingerprint.clone();
        batch.last_event_at = now;
        batch.updated_at = now;
    } else {
        let state = watcher
            .db
            .get_skill_watch_state()?
            .context("Skills watcher baseline is missing")?;
        runtime.collecting = Some(create_collecting_batch(watcher, &state, &fingerprint, now)?);
    }
    runtime.fingerprint = fingerprint;
    Ok(())
}

fn create_collecting_batch(
    watcher: &SkillWatcher,
    state: &SkillWatchStateRecord,
    fingerprint: &str,
    now: i64,
) -> Result<SkillChangeBatchRecord> {
    let batch = SkillChangeBatchRecord {
        id: uuid::Uuid::new_v4().to_string(),
        status: "collecting".to_string(),
        before_snapshot_json: state.snapshot_json.clone(),
        before_hash: state.snapshot_hash.clone(),
        after_snapshot_json: None,
        after_hash: None,
        latest_fingerprint: fingerprint.to_string(),
        changes_json: "[]".to_string(),
        first_event_at: now,
        last_event_at: now,
        ready_at: None,
        created_at: now,
        updated_at: now,
    };
    watcher.db.insert_skill_change_batch(&batch)?;
    Ok(batch)
}

async fn handle_control(
    watcher: &SkillWatcher,
    runtime: &mut WatchRuntime,
    control: WatcherControl,
) -> Result<()> {
    match control {
        WatcherControl::SelfWriteFinished { before } => {
            let after = build_content_snapshot_with_retry(watcher.home.clone(), 3).await?;
            let _state_guard = crate::services::skill::skill_state_write_guard();
            if crate::settings::get_skills_external_management() {
                return Ok(());
            }
            let fingerprint = compute_metadata_fingerprint(&watcher.home)?;
            let now = Utc::now().timestamp();
            if let (Some(batch), Some(before)) = (runtime.collecting.as_mut(), before) {
                let baseline = SkillSnapshot::from_json(&batch.before_snapshot_json)?;
                let merged =
                    merge_self_write_into_baseline(baseline, &before.snapshot, &after.snapshot);
                let merged_hash = merged.hash()?;
                let merged_json = merged.to_json()?;
                watcher.db.update_collecting_skill_change_baseline(
                    &batch.id,
                    &merged_json,
                    &merged_hash,
                    &fingerprint,
                    now,
                )?;
                batch.before_snapshot_json = merged_json;
                batch.before_hash = merged_hash;
                batch.latest_fingerprint = fingerprint.clone();
                batch.updated_at = now;
            } else if runtime.collecting.is_none() {
                let state = watch_state_from_snapshot(&after, &fingerprint, now)?;
                watcher.db.upsert_skill_watch_state(&state)?;
            } else {
                log::warn!(
                    "Could not exclude a CC Switch write from an active Skills batch because the pre-write snapshot failed"
                );
            }
            runtime.fingerprint = fingerprint;
            runtime.last_content_audit = Instant::now();
        }
    }
    Ok(())
}

async fn build_content_snapshot_async(home: PathBuf) -> Result<HashedSnapshot> {
    tauri::async_runtime::spawn_blocking(move || build_content_snapshot(&home))
        .await
        .context("join Skills snapshot task")?
}

async fn build_content_snapshot_with_retry(
    home: PathBuf,
    attempts: usize,
) -> Result<HashedSnapshot> {
    let attempts = attempts.max(1);
    for attempt in 1..=attempts {
        match build_content_snapshot_async(home.clone()).await {
            Ok(snapshot) => return Ok(snapshot),
            Err(error) if attempt < attempts => {
                log::debug!(
                    "Skills snapshot attempt {attempt}/{attempts} failed after self-write: {error:#}"
                );
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("at least one Skills snapshot attempt is required")
}

fn watch_state_from_snapshot(
    snapshot: &HashedSnapshot,
    fingerprint: &str,
    updated_at: i64,
) -> Result<SkillWatchStateRecord> {
    Ok(SkillWatchStateRecord {
        snapshot_json: snapshot.snapshot.to_json()?,
        snapshot_hash: snapshot.hash.clone(),
        fingerprint: fingerprint.to_string(),
        updated_at,
    })
}

fn merge_self_write_into_baseline(
    mut baseline: SkillSnapshot,
    before: &SkillSnapshot,
    after: &SkillSnapshot,
) -> SkillSnapshot {
    let paths: BTreeSet<&String> = before.entries.keys().chain(after.entries.keys()).collect();
    for path in paths {
        if before.entries.get(path) == after.entries.get(path) {
            continue;
        }
        match after.entries.get(path) {
            Some(entry) => {
                baseline.entries.insert(path.clone(), entry.clone());
            }
            None => {
                baseline.entries.remove(path);
            }
        }
    }
    baseline.rebuild_skill_hashes();
    baseline
}

fn diff_snapshots(before: &SkillSnapshot, after: &SkillSnapshot) -> Vec<SkillChange> {
    let mut removed: BTreeMap<String, String> = before
        .skill_hashes
        .iter()
        .filter(|(name, _)| !after.skill_hashes.contains_key(*name))
        .map(|(name, hash)| (name.clone(), hash.clone()))
        .collect();
    let mut added: BTreeMap<String, String> = after
        .skill_hashes
        .iter()
        .filter(|(name, _)| !before.skill_hashes.contains_key(*name))
        .map(|(name, hash)| (name.clone(), hash.clone()))
        .collect();
    let mut changes = Vec::new();

    let removed_names: Vec<String> = removed.keys().cloned().collect();
    for previous_name in removed_names {
        let Some(hash) = removed.get(&previous_name).cloned() else {
            continue;
        };
        let renamed_to = added
            .iter()
            .find(|(_, added_hash)| **added_hash == hash)
            .map(|(name, _)| name.clone());
        if let Some(name) = renamed_to {
            removed.remove(&previous_name);
            added.remove(&name);
            changes.push(SkillChange {
                kind: "renamed".to_string(),
                skill: Some(name.clone()),
                previous_skill: Some(previous_name.clone()),
                changed_files: changed_files_for_rename(before, after, &previous_name, &name),
            });
        }
    }

    for name in added.keys() {
        changes.push(SkillChange {
            kind: "added".to_string(),
            skill: Some(name.clone()),
            previous_skill: None,
            changed_files: files_for_skill(after, name),
        });
    }
    for name in removed.keys() {
        changes.push(SkillChange {
            kind: "removed".to_string(),
            skill: Some(name.clone()),
            previous_skill: None,
            changed_files: files_for_skill(before, name),
        });
    }
    for (name, before_hash) in &before.skill_hashes {
        if after
            .skill_hashes
            .get(name)
            .is_some_and(|after_hash| after_hash != before_hash)
        {
            changes.push(SkillChange {
                kind: "modified".to_string(),
                skill: Some(name.clone()),
                previous_skill: None,
                changed_files: changed_files_for_skill(before, after, name),
            });
        }
    }

    if before.entries.get(".skill-lock.json") != after.entries.get(".skill-lock.json") {
        changes.push(SkillChange {
            kind: "lock_updated".to_string(),
            skill: None,
            previous_skill: None,
            changed_files: vec![".skill-lock.json".to_string()],
        });
    }

    changes.sort_by(|left, right| {
        left.skill
            .as_deref()
            .unwrap_or("")
            .cmp(right.skill.as_deref().unwrap_or(""))
            .then_with(|| left.kind.cmp(&right.kind))
    });
    changes
}

fn files_for_skill(snapshot: &SkillSnapshot, skill: &str) -> Vec<String> {
    let prefix = format!("skills/{skill}");
    snapshot
        .entries
        .keys()
        .filter(|path| **path == prefix || path.starts_with(&format!("{prefix}/")))
        .cloned()
        .collect()
}

fn changed_files_for_skill(
    before: &SkillSnapshot,
    after: &SkillSnapshot,
    skill: &str,
) -> Vec<String> {
    let paths: BTreeSet<String> = files_for_skill(before, skill)
        .into_iter()
        .chain(files_for_skill(after, skill))
        .collect();
    paths
        .into_iter()
        .filter(|path| before.entries.get(path) != after.entries.get(path))
        .collect()
}

fn changed_files_for_rename(
    before: &SkillSnapshot,
    after: &SkillSnapshot,
    previous_skill: &str,
    skill: &str,
) -> Vec<String> {
    files_for_skill(before, previous_skill)
        .into_iter()
        .chain(files_for_skill(after, skill))
        .collect()
}

fn build_content_snapshot(home: &Path) -> Result<HashedSnapshot> {
    let mut snapshot = SkillSnapshot::empty();
    let mut visited = HashSet::new();
    let skills_dir = home.join(".agents").join("skills");
    if skills_dir.exists() {
        collect_snapshot_path(&skills_dir, "skills", &mut snapshot.entries, &mut visited)?;
    }

    let lock_path = home.join(".agents").join(".skill-lock.json");
    if lock_path.exists() {
        collect_snapshot_path(
            &lock_path,
            ".skill-lock.json",
            &mut snapshot.entries,
            &mut visited,
        )?;
    }

    snapshot.rebuild_skill_hashes();
    let hash = snapshot.hash()?;
    Ok(HashedSnapshot { snapshot, hash })
}

fn collect_snapshot_path(
    path: &Path,
    logical_path: &str,
    entries: &mut BTreeMap<String, SkillSnapshotEntry>,
    visited: &mut HashSet<PathBuf>,
) -> Result<()> {
    let link_metadata = fs::symlink_metadata(path)
        .with_context(|| format!("read metadata for {}", path.display()))?;
    let is_symlink = link_metadata.file_type().is_symlink();
    let metadata = fs::metadata(path).unwrap_or(link_metadata);
    let link_target = is_symlink
        .then(|| fs::read_link(path).ok())
        .flatten()
        .map(|value| value.to_string_lossy().replace('\\', "/"));

    let (kind, content_hash) = if metadata.is_dir() {
        (
            if is_symlink {
                "symlink_directory"
            } else {
                "directory"
            },
            None,
        )
    } else if metadata.is_file() {
        (
            if is_symlink { "symlink_file" } else { "file" },
            Some(hash_file(path)?),
        )
    } else {
        ("other", None)
    };

    entries.insert(
        logical_path.to_string(),
        SkillSnapshotEntry {
            kind: kind.to_string(),
            size: metadata.len(),
            content_hash,
            link_target,
        },
    );

    if metadata.is_dir() {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !visited.insert(canonical) {
            return Ok(());
        }
        let mut children = fs::read_dir(path)
            .with_context(|| format!("read directory {}", path.display()))?
            .collect::<std::io::Result<Vec<_>>>()?;
        children.sort_by_key(|entry| entry.file_name());
        for child in children {
            let child_name = child.file_name().to_string_lossy().to_string();
            let child_logical = format!("{logical_path}/{child_name}");
            collect_snapshot_path(&child.path(), &child_logical, entries, visited)?;
        }
    }
    Ok(())
}

#[derive(Debug)]
struct MetadataEntry {
    path: String,
    kind: &'static str,
    size: u64,
    modified_nanos: u128,
    link_target: Option<String>,
}

fn compute_metadata_fingerprint(home: &Path) -> Result<String> {
    let mut entries = Vec::new();
    let mut visited = HashSet::new();
    let skills_dir = home.join(".agents").join("skills");
    if skills_dir.exists() {
        collect_metadata_path(&skills_dir, "skills", &mut entries, &mut visited)?;
    } else {
        entries.push(MetadataEntry {
            path: "skills".to_string(),
            kind: "missing",
            size: 0,
            modified_nanos: 0,
            link_target: None,
        });
    }

    let lock_path = home.join(".agents").join(".skill-lock.json");
    if lock_path.exists() {
        collect_metadata_path(&lock_path, ".skill-lock.json", &mut entries, &mut visited)?;
    } else {
        entries.push(MetadataEntry {
            path: ".skill-lock.json".to_string(),
            kind: "missing",
            size: 0,
            modified_nanos: 0,
            link_target: None,
        });
    }

    entries.sort_by(|left, right| left.path.cmp(&right.path));
    let mut hasher = Sha256::new();
    for entry in entries {
        hasher.update(entry.path.as_bytes());
        hasher.update([0]);
        hasher.update(entry.kind.as_bytes());
        hasher.update([0]);
        hasher.update(entry.size.to_le_bytes());
        hasher.update(entry.modified_nanos.to_le_bytes());
        if let Some(target) = entry.link_target {
            hasher.update(target.as_bytes());
        }
        hasher.update([0]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn collect_metadata_path(
    path: &Path,
    logical_path: &str,
    entries: &mut Vec<MetadataEntry>,
    visited: &mut HashSet<PathBuf>,
) -> Result<()> {
    let link_metadata = fs::symlink_metadata(path)
        .with_context(|| format!("read metadata for {}", path.display()))?;
    let is_symlink = link_metadata.file_type().is_symlink();
    let metadata = fs::metadata(path).unwrap_or(link_metadata);
    let kind = if metadata.is_dir() {
        if is_symlink {
            "symlink_directory"
        } else {
            "directory"
        }
    } else if metadata.is_file() {
        if is_symlink {
            "symlink_file"
        } else {
            "file"
        }
    } else {
        "other"
    };
    let modified_nanos = metadata
        .modified()
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let link_target = is_symlink
        .then(|| fs::read_link(path).ok())
        .flatten()
        .map(|value| value.to_string_lossy().replace('\\', "/"));
    entries.push(MetadataEntry {
        path: logical_path.to_string(),
        kind,
        size: metadata.len(),
        modified_nanos,
        link_target,
    });

    if metadata.is_dir() {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !visited.insert(canonical) {
            return Ok(());
        }
        let mut children = fs::read_dir(path)
            .with_context(|| format!("read directory {}", path.display()))?
            .collect::<std::io::Result<Vec<_>>>()?;
        children.sort_by_key(|entry| entry.file_name());
        for child in children {
            let child_name = child.file_name().to_string_lossy().to_string();
            let child_logical = format!("{logical_path}/{child_name}");
            collect_metadata_path(&child.path(), &child_logical, entries, visited)?;
        }
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .with_context(|| format!("read {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn hash_snapshot_entry(hasher: &mut Sha256, path: &str, entry: &SkillSnapshotEntry) {
    hasher.update(path.as_bytes());
    hasher.update([0]);
    hasher.update(entry.kind.as_bytes());
    hasher.update([0]);
    hasher.update(entry.size.to_le_bytes());
    if let Some(hash) = &entry.content_hash {
        hasher.update(hash.as_bytes());
    }
    hasher.update([0]);
    if let Some(target) = &entry.link_target {
        hasher.update(target.as_bytes());
    }
    hasher.update([0]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    fn write_skill(home: &Path, name: &str, body: &str) {
        let dir = home.join(".agents").join("skills").join(name);
        fs::create_dir_all(&dir).expect("create skill directory");
        let mut file = File::create(dir.join("SKILL.md")).expect("create SKILL.md");
        file.write_all(body.as_bytes()).expect("write SKILL.md");
    }

    fn test_watcher(
        home: &Path,
        db: Arc<Database>,
    ) -> (SkillWatcher, mpsc::UnboundedReceiver<WatcherControl>) {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        (
            SkillWatcher {
                db,
                home: home.to_path_buf(),
                config: SkillWatcherConfig {
                    poll_interval: Duration::from_millis(10),
                    quiet_period: Duration::ZERO,
                    stability_interval: Duration::ZERO,
                    content_audit_interval: Duration::from_secs(3600),
                },
                suppression_depth: AtomicUsize::new(0),
                self_write_before: Mutex::new(None),
                control_tx,
            },
            control_rx,
        )
    }

    #[test]
    fn snapshot_diff_groups_skill_and_lock_changes() {
        let temp = TempDir::new().expect("temp dir");
        write_skill(temp.path(), "alpha", "alpha v1");
        write_skill(temp.path(), "removed", "removed");
        let agents = temp.path().join(".agents");
        fs::write(agents.join(".skill-lock.json"), "{}").expect("write lock");
        let before = build_content_snapshot(temp.path()).expect("before snapshot");

        fs::write(
            agents.join("skills").join("alpha").join("SKILL.md"),
            "alpha v2",
        )
        .expect("update alpha");
        fs::remove_dir_all(agents.join("skills").join("removed")).expect("remove skill");
        write_skill(temp.path(), "added", "added");
        fs::write(agents.join(".skill-lock.json"), "{\"skills\":{}}").expect("update lock");
        let after = build_content_snapshot(temp.path()).expect("after snapshot");

        let changes = diff_snapshots(&before.snapshot, &after.snapshot);
        assert!(changes
            .iter()
            .any(|change| change.kind == "modified" && change.skill.as_deref() == Some("alpha")));
        assert!(changes
            .iter()
            .any(|change| change.kind == "added" && change.skill.as_deref() == Some("added")));
        assert!(changes
            .iter()
            .any(|change| change.kind == "removed" && change.skill.as_deref() == Some("removed")));
        assert!(changes.iter().any(|change| change.kind == "lock_updated"));
    }

    #[test]
    fn snapshot_diff_detects_skill_rename_by_content() {
        let temp = TempDir::new().expect("temp dir");
        write_skill(temp.path(), "old-name", "same body");
        let before = build_content_snapshot(temp.path()).expect("before snapshot");
        fs::rename(
            temp.path().join(".agents/skills/old-name"),
            temp.path().join(".agents/skills/new-name"),
        )
        .expect("rename skill");
        let after = build_content_snapshot(temp.path()).expect("after snapshot");

        let changes = diff_snapshots(&before.snapshot, &after.snapshot);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, "renamed");
        assert_eq!(changes[0].previous_skill.as_deref(), Some("old-name"));
        assert_eq!(changes[0].skill.as_deref(), Some("new-name"));
    }

    #[test]
    fn self_write_merge_keeps_preexisting_external_change() {
        let temp = TempDir::new().expect("temp dir");
        write_skill(temp.path(), "external", "v1");
        write_skill(temp.path(), "managed", "v1");
        let baseline = build_content_snapshot(temp.path())
            .expect("baseline")
            .snapshot;

        write_skill(temp.path(), "external", "v2");
        let before_self_write = build_content_snapshot(temp.path())
            .expect("before self write")
            .snapshot;
        write_skill(temp.path(), "managed", "v2");
        let after_self_write = build_content_snapshot(temp.path())
            .expect("after self write")
            .snapshot;

        let merged =
            merge_self_write_into_baseline(baseline, &before_self_write, &after_self_write);
        let changes = diff_snapshots(&merged, &after_self_write);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].skill.as_deref(), Some("external"));
        assert_eq!(changes[0].kind, "modified");
    }

    #[test]
    fn metadata_fingerprint_covers_skills_and_lock_file() {
        let temp = TempDir::new().expect("temp dir");
        let empty = compute_metadata_fingerprint(temp.path()).expect("empty fingerprint");
        write_skill(temp.path(), "alpha", "alpha");
        let with_skill = compute_metadata_fingerprint(temp.path()).expect("skill fingerprint");
        assert_ne!(empty, with_skill);

        fs::write(temp.path().join(".agents/.skill-lock.json"), "{}").expect("write lock file");
        let with_lock = compute_metadata_fingerprint(temp.path()).expect("lock fingerprint");
        assert_ne!(with_skill, with_lock);
    }

    #[tokio::test]
    async fn quiet_change_is_persisted_and_finalized_once() {
        let temp = TempDir::new().expect("temp dir");
        let db = Arc::new(Database::memory().expect("database"));
        let (watcher, _control_rx) = test_watcher(temp.path(), db.clone());
        let mut runtime = initialize_runtime(&watcher).expect("initialize watcher");

        write_skill(temp.path(), "alpha", "alpha");
        poll_once(&watcher, &mut runtime, None)
            .await
            .expect("observe change");
        assert!(db
            .get_collecting_skill_change_batch()
            .expect("load collecting batch")
            .is_some());

        poll_once(&watcher, &mut runtime, None)
            .await
            .expect("finalize change");
        assert!(db
            .get_collecting_skill_change_batch()
            .expect("load collecting batch")
            .is_none());
        let ready = db
            .get_ready_skill_change_batches()
            .expect("load ready batches");
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].status, "ready");
    }

    #[tokio::test]
    async fn collecting_batch_resumes_after_runtime_restart() {
        let temp = TempDir::new().expect("temp dir");
        let db = Arc::new(Database::memory().expect("database"));
        let (watcher, _control_rx) = test_watcher(temp.path(), db.clone());
        let mut runtime = initialize_runtime(&watcher).expect("initialize watcher");

        write_skill(temp.path(), "alpha", "alpha");
        poll_once(&watcher, &mut runtime, None)
            .await
            .expect("observe change");
        let original = runtime.collecting.clone().expect("collecting batch");

        let resumed = initialize_runtime(&watcher).expect("resume watcher");
        let resumed_batch = resumed.collecting.expect("resumed collecting batch");
        assert_eq!(resumed_batch.id, original.id);
        assert_eq!(resumed_batch.last_event_at, original.last_event_at);
    }

    #[tokio::test]
    async fn content_audit_detects_change_when_metadata_fingerprint_is_unchanged() {
        let temp = TempDir::new().expect("temp dir");
        let db = Arc::new(Database::memory().expect("database"));
        let (mut watcher, _control_rx) = test_watcher(temp.path(), db);
        watcher.config.content_audit_interval = Duration::ZERO;
        write_skill(temp.path(), "alpha", "v1");
        let mut runtime = initialize_runtime(&watcher).expect("initialize watcher");

        write_skill(temp.path(), "alpha", "v2");
        runtime.fingerprint = compute_metadata_fingerprint(temp.path())
            .expect("pretend metadata fingerprint was already observed");
        poll_once(&watcher, &mut runtime, None)
            .await
            .expect("run content audit");

        assert!(runtime.collecting.is_some());
    }
}
