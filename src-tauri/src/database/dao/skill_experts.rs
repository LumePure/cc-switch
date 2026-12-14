//! Persistence for Skills expert teams and aggregate projections.

use crate::app_config::InstalledSkill;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SkillExpertTeamRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub categories: Vec<String>,
    pub kind: String,
    pub upstream_key: Option<String>,
    pub projection_directory: Option<String>,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SkillExpertTeamMemberRecord {
    pub team_id: String,
    pub skill_directory: String,
    pub skill_name: String,
    pub description: String,
    pub source_key: Option<String>,
    pub source_owner: Option<String>,
    pub source_repo: Option<String>,
    pub source_branch: Option<String>,
    pub source_skill_path: Option<String>,
    pub instruction_path: Option<String>,
    pub capabilities: Vec<String>,
    pub sort_index: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillExpertRevisionRecord {
    pub id: i64,
    pub team_id: String,
    pub revision: i64,
    pub snapshot_json: String,
    pub operation: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillExpertRevisionWrite {
    pub team_id: String,
    pub snapshot_json: String,
    pub operation: String,
    pub created_at: i64,
}

impl Database {
    pub(crate) fn get_active_skill_expert_teams(
        &self,
    ) -> Result<Vec<SkillExpertTeamRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut statement = conn
            .prepare(
                "SELECT id, name, description, kind, categories_json, upstream_key,
                        projection_directory, status, created_at, updated_at
                 FROM skill_expert_teams
                 WHERE status = 'active'
                 ORDER BY kind ASC, name ASC",
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        let rows = statement
            .query_map([], map_expert_team)
            .map_err(|error| AppError::Database(error.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn get_all_skill_expert_teams(
        &self,
    ) -> Result<Vec<SkillExpertTeamRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut statement = conn
            .prepare(
                "SELECT id, name, description, kind, categories_json, upstream_key,
                        projection_directory, status, created_at, updated_at
                 FROM skill_expert_teams
                 ORDER BY status ASC, kind ASC, name ASC",
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        let rows = statement
            .query_map([], map_expert_team)
            .map_err(|error| AppError::Database(error.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn get_skill_expert_team(
        &self,
        team_id: &str,
    ) -> Result<Option<SkillExpertTeamRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT id, name, description, kind, categories_json, upstream_key,
                    projection_directory, status, created_at, updated_at
             FROM skill_expert_teams
             WHERE id = ?1",
            [team_id],
            map_expert_team,
        )
        .optional()
        .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn get_skill_expert_team_by_upstream(
        &self,
        upstream_key: &str,
    ) -> Result<Option<SkillExpertTeamRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT id, name, description, kind, categories_json, upstream_key,
                    projection_directory, status, created_at, updated_at
             FROM skill_expert_teams
             WHERE kind = 'upstream' AND upstream_key = ?1 AND status = 'active'",
            [upstream_key],
            map_expert_team,
        )
        .optional()
        .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn get_skill_expert_team_members(
        &self,
        team_id: &str,
    ) -> Result<Vec<SkillExpertTeamMemberRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut statement = conn
            .prepare(
                "SELECT team_id, skill_directory, skill_name, description,
                        source_key, source_owner, source_repo, source_branch,
                        source_skill_path, instruction_path, capabilities_json, sort_index
                 FROM skill_expert_team_members
                 WHERE team_id = ?1
                 ORDER BY sort_index ASC, skill_directory ASC",
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        let rows = statement
            .query_map([team_id], map_expert_team_member)
            .map_err(|error| AppError::Database(error.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    // The slices form one atomic filesystem-to-database reconciliation payload.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_skill_expert_teams(
        &self,
        batch_id: &str,
        archived_virtual_team_ids: &[String],
        teams: &[SkillExpertTeamRecord],
        members: &[SkillExpertTeamMemberRecord],
        scanned_skill_directories: &[String],
        removed_skill_ids: &[String],
        aggregate_skills: &[InstalledSkill],
        applied_at: i64,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let transaction = conn
            .transaction()
            .map_err(|error| AppError::Database(error.to_string()))?;

        for directory in scanned_skill_directories {
            transaction
                .execute(
                    "INSERT INTO skill_classifications (
                        entity_kind, entity_id, status, source, locked,
                        taxonomy_version, updated_at
                     ) VALUES ('skill', ?1, 'unclassified', 'none', 0, 2, ?2)
                     ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                        status = CASE WHEN skill_classifications.locked = 1
                                      THEN skill_classifications.status ELSE 'stale' END,
                        updated_at = excluded.updated_at",
                    params![directory, applied_at],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
        }

        for team_id in archived_virtual_team_ids {
            transaction
                .execute(
                    "UPDATE skill_expert_teams
                     SET status = 'archived', updated_at = ?2
                     WHERE id = ?1 AND kind = 'virtual' AND status = 'active'",
                    params![team_id, applied_at],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
        }

        for team in teams {
            transaction
                .execute(
                    "INSERT INTO skill_expert_teams (
                        id, name, description, categories_json, kind, upstream_key,
                        projection_directory, status, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(id) DO UPDATE SET
                        name = excluded.name,
                        description = excluded.description,
                        categories_json = excluded.categories_json,
                        kind = excluded.kind,
                        upstream_key = excluded.upstream_key,
                        projection_directory = excluded.projection_directory,
                        status = excluded.status,
                        updated_at = excluded.updated_at",
                    params![
                        team.id,
                        team.name,
                        team.description,
                        serde_json::to_string(&team.categories)
                            .map_err(|error| AppError::Database(error.to_string()))?,
                        team.kind,
                        team.upstream_key,
                        team.projection_directory,
                        team.status,
                        team.created_at,
                        team.updated_at,
                    ],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
            transaction
                .execute(
                    "INSERT INTO skill_classifications (
                        entity_kind, entity_id, status, source, locked,
                        taxonomy_version, updated_at
                     ) VALUES ('expert_team', ?1, 'unclassified', 'none', 0, 2, ?2)
                     ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                        status = CASE WHEN skill_classifications.locked = 1
                                      THEN skill_classifications.status ELSE 'stale' END,
                        updated_at = excluded.updated_at",
                    params![team.id, applied_at],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
            transaction
                .execute(
                    "DELETE FROM skill_expert_team_members WHERE team_id = ?1",
                    [&team.id],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
        }

        for member in members {
            transaction
                .execute(
                    "INSERT INTO skill_expert_team_members (
                        team_id, skill_directory, skill_name, description,
                        source_key, source_owner, source_repo, source_branch,
                        source_skill_path, instruction_path, capabilities_json, sort_index
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        member.team_id,
                        member.skill_directory,
                        member.skill_name,
                        member.description,
                        member.source_key,
                        member.source_owner,
                        member.source_repo,
                        member.source_branch,
                        member.source_skill_path,
                        member.instruction_path,
                        serde_json::to_string(&member.capabilities)
                            .map_err(|error| AppError::Database(error.to_string()))?,
                        member.sort_index,
                    ],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
            transaction
                .execute(
                    "INSERT INTO skill_classifications (
                        entity_kind, entity_id, status, source, locked,
                        taxonomy_version, updated_at
                     ) VALUES ('skill', ?1, 'unclassified', 'none', 0, 2, ?2)
                     ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                        status = CASE WHEN skill_classifications.locked = 1
                                      THEN skill_classifications.status ELSE 'stale' END,
                        updated_at = excluded.updated_at",
                    params![member.skill_directory, applied_at],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
        }

        for skill_id in removed_skill_ids {
            transaction
                .execute("DELETE FROM skills WHERE id = ?1", [skill_id])
                .map_err(|error| AppError::Database(error.to_string()))?;
        }
        for skill in aggregate_skills {
            save_installed_skill_on_transaction(&transaction, skill)?;
        }

        let changed = transaction
            .execute(
                "UPDATE skill_change_batches
                 SET status = 'applied', updated_at = ?2
                 WHERE id = ?1 AND status = 'review'",
                params![batch_id, applied_at],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        if changed != 1 {
            return Err(AppError::Config(format!(
                "Skills scan review is no longer pending: {batch_id}"
            )));
        }

        transaction
            .commit()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn update_upstream_skill_expert_team(
        &self,
        team: &SkillExpertTeamRecord,
        members: &[SkillExpertTeamMemberRecord],
        aggregate_skill: &InstalledSkill,
        revision: &SkillExpertRevisionWrite,
        updated_at: i64,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let transaction = conn
            .transaction()
            .map_err(|error| AppError::Database(error.to_string()))?;
        insert_skill_expert_revision(&transaction, revision)?;
        let changed = transaction
            .execute(
                "UPDATE skill_expert_teams
                 SET name = ?2, description = ?3, categories_json = ?4,
                     projection_directory = ?5, updated_at = ?6
                 WHERE id = ?1 AND kind = 'upstream' AND status = 'active'",
                params![
                    team.id,
                    team.name,
                    team.description,
                    serde_json::to_string(&team.categories)
                        .map_err(|error| AppError::Database(error.to_string()))?,
                    team.projection_directory,
                    updated_at,
                ],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        if changed != 1 {
            return Err(AppError::Config(format!(
                "Upstream expert team is no longer active: {}",
                team.id
            )));
        }
        transaction
            .execute(
                "DELETE FROM skill_expert_team_members WHERE team_id = ?1",
                [&team.id],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        transaction
            .execute(
                "INSERT INTO skill_classifications (
                    entity_kind, entity_id, status, source, locked,
                    taxonomy_version, updated_at
                 ) VALUES ('expert_team', ?1, 'unclassified', 'none', 0, 2, ?2)
                 ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                    status = CASE WHEN skill_classifications.locked = 1
                                  THEN skill_classifications.status ELSE 'stale' END,
                    updated_at = excluded.updated_at",
                params![team.id, updated_at],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        for member in members {
            transaction
                .execute(
                    "INSERT INTO skill_expert_team_members (
                        team_id, skill_directory, skill_name, description,
                        source_key, source_owner, source_repo, source_branch,
                        source_skill_path, instruction_path, capabilities_json, sort_index
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        member.team_id,
                        member.skill_directory,
                        member.skill_name,
                        member.description,
                        member.source_key,
                        member.source_owner,
                        member.source_repo,
                        member.source_branch,
                        member.source_skill_path,
                        member.instruction_path,
                        serde_json::to_string(&member.capabilities)
                            .map_err(|error| AppError::Database(error.to_string()))?,
                        member.sort_index,
                    ],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
            transaction
                .execute(
                    "INSERT INTO skill_classifications (
                        entity_kind, entity_id, status, source, locked,
                        taxonomy_version, updated_at
                     ) VALUES ('skill', ?1, 'unclassified', 'none', 0, 2, ?2)
                     ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                        status = CASE WHEN skill_classifications.locked = 1
                                      THEN skill_classifications.status ELSE 'stale' END,
                        updated_at = excluded.updated_at",
                    params![member.skill_directory, updated_at],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
        }
        save_installed_skill_on_transaction(&transaction, aggregate_skill)?;
        transaction
            .commit()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn commit_skill_expert_team_changes(
        &self,
        teams: &[SkillExpertTeamRecord],
        members: &[SkillExpertTeamMemberRecord],
        archived_team_ids: &[String],
        revisions: &[SkillExpertRevisionWrite],
        updated_at: i64,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let transaction = conn
            .transaction()
            .map_err(|error| AppError::Database(error.to_string()))?;

        for revision in revisions {
            insert_skill_expert_revision(&transaction, revision)?;
        }

        for team_id in archived_team_ids {
            let changed = transaction
                .execute(
                    "UPDATE skill_expert_teams
                     SET status = 'archived', updated_at = ?2
                     WHERE id = ?1 AND kind = 'virtual' AND status = 'active'",
                    params![team_id, updated_at],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
            if changed != 1 {
                return Err(AppError::Config(format!(
                    "Virtual expert team is no longer active: {team_id}"
                )));
            }
        }

        for team in teams {
            transaction
                .execute(
                    "INSERT INTO skill_expert_teams (
                        id, name, description, categories_json, kind, upstream_key,
                        projection_directory, status, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(id) DO UPDATE SET
                        name = excluded.name,
                        description = excluded.description,
                        categories_json = excluded.categories_json,
                        kind = excluded.kind,
                        upstream_key = excluded.upstream_key,
                        projection_directory = excluded.projection_directory,
                        status = excluded.status,
                        updated_at = excluded.updated_at",
                    params![
                        team.id,
                        team.name,
                        team.description,
                        serde_json::to_string(&team.categories)
                            .map_err(|error| AppError::Database(error.to_string()))?,
                        team.kind,
                        team.upstream_key,
                        team.projection_directory,
                        team.status,
                        team.created_at,
                        team.updated_at,
                    ],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
            transaction
                .execute(
                    "DELETE FROM skill_expert_team_members WHERE team_id = ?1",
                    [&team.id],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
            transaction
                .execute(
                    "INSERT INTO skill_classifications (
                        entity_kind, entity_id, status, source, locked,
                        taxonomy_version, updated_at
                     ) VALUES ('expert_team', ?1, 'unclassified', 'none', 0, 2, ?2)
                     ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                        status = CASE WHEN skill_classifications.locked = 1
                                      THEN skill_classifications.status ELSE 'stale' END,
                        updated_at = excluded.updated_at",
                    params![team.id, updated_at],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
        }

        for member in members {
            transaction
                .execute(
                    "INSERT INTO skill_expert_team_members (
                        team_id, skill_directory, skill_name, description,
                        source_key, source_owner, source_repo, source_branch,
                        source_skill_path, instruction_path, capabilities_json, sort_index
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        member.team_id,
                        member.skill_directory,
                        member.skill_name,
                        member.description,
                        member.source_key,
                        member.source_owner,
                        member.source_repo,
                        member.source_branch,
                        member.source_skill_path,
                        member.instruction_path,
                        serde_json::to_string(&member.capabilities)
                            .map_err(|error| AppError::Database(error.to_string()))?,
                        member.sort_index,
                    ],
                )
                .map_err(|error| AppError::Database(error.to_string()))?;
        }

        transaction
            .commit()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn get_skill_expert_revisions(
        &self,
        team_id: &str,
    ) -> Result<Vec<SkillExpertRevisionRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut statement = conn
            .prepare(
                "SELECT id, team_id, revision, snapshot_json, operation, created_at
                 FROM skill_expert_team_revisions
                 WHERE team_id = ?1
                 ORDER BY revision DESC",
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        let rows = statement
            .query_map([team_id], |row| {
                Ok(SkillExpertRevisionRecord {
                    id: row.get(0)?,
                    team_id: row.get(1)?,
                    revision: row.get(2)?,
                    snapshot_json: row.get(3)?,
                    operation: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|error| AppError::Database(error.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| AppError::Database(error.to_string()))
    }
}

fn insert_skill_expert_revision(
    transaction: &Transaction<'_>,
    write: &SkillExpertRevisionWrite,
) -> Result<i64, AppError> {
    let revision: i64 = transaction
        .query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1
             FROM skill_expert_team_revisions WHERE team_id = ?1",
            [&write.team_id],
            |row| row.get(0),
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
    transaction
        .execute(
            "INSERT INTO skill_expert_team_revisions (
                team_id, revision, snapshot_json, operation, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                write.team_id,
                revision,
                write.snapshot_json,
                write.operation,
                write.created_at,
            ],
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
    Ok(revision)
}

fn save_installed_skill_on_transaction(
    transaction: &Transaction<'_>,
    skill: &InstalledSkill,
) -> Result<(), AppError> {
    transaction
        .execute(
            "INSERT OR REPLACE INTO skills
             (id, name, description, directory, repo_owner, repo_name, repo_branch,
              readme_url, enabled_claude, enabled_codex, enabled_gemini,
              enabled_grokbuild, enabled_opencode, enabled_hermes, installed_at,
              content_hash, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                     ?13, ?14, ?15, ?16, ?17)",
            params![
                skill.id,
                skill.name,
                skill.description,
                skill.directory,
                skill.repo_owner,
                skill.repo_name,
                skill.repo_branch,
                skill.readme_url,
                skill.apps.claude,
                skill.apps.codex,
                skill.apps.gemini,
                skill.apps.grokbuild,
                skill.apps.opencode,
                skill.apps.hermes,
                skill.installed_at,
                skill.content_hash,
                skill.updated_at,
            ],
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
    Ok(())
}

fn map_expert_team(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillExpertTeamRecord> {
    let categories_json: String = row.get(4)?;
    let categories = serde_json::from_str(&categories_json)
        .ok()
        .filter(|categories: &Vec<String>| !categories.is_empty())
        .unwrap_or_else(|| vec!["other".to_string()]);
    Ok(SkillExpertTeamRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        kind: row.get(3)?,
        categories,
        upstream_key: row.get(5)?,
        projection_directory: row.get(6)?,
        status: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn map_expert_team_member(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<SkillExpertTeamMemberRecord> {
    Ok(SkillExpertTeamMemberRecord {
        team_id: row.get(0)?,
        skill_directory: row.get(1)?,
        skill_name: row.get(2)?,
        description: row.get(3)?,
        source_key: row.get(4)?,
        source_owner: row.get(5)?,
        source_repo: row.get(6)?,
        source_branch: row.get(7)?,
        source_skill_path: row.get(8)?,
        instruction_path: row.get(9)?,
        capabilities: serde_json::from_str(&row.get::<_, String>(10)?).unwrap_or_default(),
        sort_index: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::SkillChangeBatchRecord;

    fn review_batch(id: &str, now: i64) -> SkillChangeBatchRecord {
        SkillChangeBatchRecord {
            id: id.to_string(),
            status: "review".to_string(),
            before_snapshot_json: "{}".to_string(),
            before_hash: format!("before-{id}"),
            after_snapshot_json: Some("{}".to_string()),
            after_hash: Some(format!("after-{id}")),
            latest_fingerprint: format!("fingerprint-{id}"),
            changes_json: "[]".to_string(),
            first_event_at: now,
            last_event_at: now,
            ready_at: Some(now),
            created_at: now,
            updated_at: now,
        }
    }

    fn virtual_team(id: &str, name: &str, now: i64) -> SkillExpertTeamRecord {
        SkillExpertTeamRecord {
            id: id.to_string(),
            name: name.to_string(),
            description: format!("{name} description"),
            categories: vec!["other".to_string()],
            kind: "virtual".to_string(),
            upstream_key: None,
            projection_directory: None,
            status: "active".to_string(),
            created_at: now,
            updated_at: now,
        }
    }

    fn member(team_id: &str, directory: &str) -> SkillExpertTeamMemberRecord {
        SkillExpertTeamMemberRecord {
            team_id: team_id.to_string(),
            skill_directory: directory.to_string(),
            skill_name: directory.to_string(),
            description: format!("{directory} description"),
            source_key: Some(format!("github:owner/{directory}")),
            source_owner: Some("owner".to_string()),
            source_repo: Some(directory.to_string()),
            source_branch: Some("main".to_string()),
            source_skill_path: Some(format!("skills/{directory}")),
            instruction_path: None,
            capabilities: vec![format!("{directory} capability")],
            sort_index: 0,
        }
    }

    #[test]
    fn apply_archives_only_reconciled_virtual_teams_and_can_reactivate() {
        let db = Database::memory().expect("memory db");
        db.insert_skill_change_batch(&review_batch("initial", 10))
            .expect("insert initial batch");
        db.apply_skill_expert_teams(
            "initial",
            &[],
            &[
                virtual_team("team-stale", "Stale", 10),
                virtual_team("team-untouched", "Untouched", 10),
            ],
            &[
                member("team-stale", "skill-a"),
                member("team-untouched", "skill-b"),
            ],
            &[],
            &[],
            &[],
            10,
        )
        .expect("seed virtual teams");

        db.insert_skill_change_batch(&review_batch("archive", 20))
            .expect("insert archive batch");
        db.apply_skill_expert_teams(
            "archive",
            &["team-stale".to_string()],
            &[],
            &[],
            &[],
            &[],
            &[],
            20,
        )
        .expect("archive stale team");
        let active = db.get_active_skill_expert_teams().expect("active teams");
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "team-untouched");

        db.insert_skill_change_batch(&review_batch("reactivate", 30))
            .expect("insert reactivate batch");
        db.apply_skill_expert_teams(
            "reactivate",
            &[],
            &[virtual_team("team-stale", "Refreshed", 30)],
            &[member("team-stale", "skill-c")],
            &[],
            &[],
            &[],
            30,
        )
        .expect("reactivate refreshed team");
        let active = db.get_active_skill_expert_teams().expect("active teams");
        assert_eq!(active.len(), 2);
        assert!(active
            .iter()
            .any(|team| team.id == "team-stale" && team.name == "Refreshed"));
    }
}
