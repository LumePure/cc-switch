//! Persistence for Skill classifications, scan summaries, update policies, and team revisions.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::{params, OptionalExtension};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SkillClassificationRecord {
    pub entity_kind: String,
    pub entity_id: String,
    pub primary_category: Option<String>,
    pub secondary_categories: Vec<String>,
    pub platform_tags: Vec<String>,
    pub capability_tags: Vec<String>,
    pub status: String,
    pub source: String,
    pub confidence: Option<f64>,
    pub reason: Option<String>,
    pub locked: bool,
    pub taxonomy_version: i64,
    pub content_hash: Option<String>,
    pub classified_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillSummaryCacheRecord {
    pub content_hash: String,
    pub prompt_version: i64,
    pub model_key: String,
    pub name: String,
    pub summary: String,
    pub capabilities: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillUpdatePolicyRecord {
    pub skill_id: String,
    pub mode: String,
    pub pinned_ref: Option<String>,
    pub ignored_hash: Option<String>,
    pub trusted: bool,
    pub updated_at: i64,
}

impl Database {
    pub(crate) fn get_skill_classifications(
        &self,
        entity_kind: &str,
    ) -> Result<Vec<SkillClassificationRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut statement = conn
            .prepare(
                "SELECT entity_kind, entity_id, primary_category, secondary_categories_json,
                        platform_tags_json, capability_tags_json, status, source, confidence,
                        reason, locked, taxonomy_version, content_hash, classified_at, updated_at
                 FROM skill_classifications
                 WHERE entity_kind = ?1
                 ORDER BY entity_id ASC",
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        let rows = statement
            .query_map([entity_kind], map_classification)
            .map_err(|error| AppError::Database(error.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn get_skill_classification(
        &self,
        entity_kind: &str,
        entity_id: &str,
    ) -> Result<Option<SkillClassificationRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT entity_kind, entity_id, primary_category, secondary_categories_json,
                    platform_tags_json, capability_tags_json, status, source, confidence,
                    reason, locked, taxonomy_version, content_hash, classified_at, updated_at
             FROM skill_classifications
             WHERE entity_kind = ?1 AND entity_id = ?2",
            params![entity_kind, entity_id],
            map_classification,
        )
        .optional()
        .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn save_skill_classification(
        &self,
        record: &SkillClassificationRecord,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO skill_classifications (
                entity_kind, entity_id, primary_category, secondary_categories_json,
                platform_tags_json, capability_tags_json, status, source, confidence,
                reason, locked, taxonomy_version, content_hash, classified_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                primary_category = excluded.primary_category,
                secondary_categories_json = excluded.secondary_categories_json,
                platform_tags_json = excluded.platform_tags_json,
                capability_tags_json = excluded.capability_tags_json,
                status = excluded.status,
                source = excluded.source,
                confidence = excluded.confidence,
                reason = excluded.reason,
                locked = excluded.locked,
                taxonomy_version = excluded.taxonomy_version,
                content_hash = excluded.content_hash,
                classified_at = excluded.classified_at,
                updated_at = excluded.updated_at",
            params![
                record.entity_kind,
                record.entity_id,
                record.primary_category,
                encode_strings(&record.secondary_categories)?,
                encode_strings(&record.platform_tags)?,
                encode_strings(&record.capability_tags)?,
                record.status,
                record.source,
                record.confidence,
                record.reason,
                record.locked,
                record.taxonomy_version,
                record.content_hash,
                record.classified_at,
                record.updated_at,
            ],
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
        Ok(())
    }

    pub(crate) fn mark_skill_classification_stale(
        &self,
        entity_kind: &str,
        entity_id: &str,
        content_hash: Option<&str>,
        updated_at: i64,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO skill_classifications (
                entity_kind, entity_id, status, source, locked, taxonomy_version,
                content_hash, updated_at
             ) VALUES (?1, ?2, 'unclassified', 'none', 0, 2, ?3, ?4)
             ON CONFLICT(entity_kind, entity_id) DO UPDATE SET
                status = CASE WHEN skill_classifications.locked = 1
                              THEN skill_classifications.status ELSE 'stale' END,
                content_hash = excluded.content_hash,
                updated_at = excluded.updated_at",
            params![entity_kind, entity_id, content_hash, updated_at],
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
        Ok(())
    }

    pub(crate) fn get_skill_summary_cache(
        &self,
        content_hash: &str,
        prompt_version: i64,
        model_key: &str,
    ) -> Result<Option<SkillSummaryCacheRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT content_hash, prompt_version, model_key, name, summary,
                    capabilities_json, created_at, updated_at
             FROM skill_summary_cache
             WHERE content_hash = ?1 AND prompt_version = ?2 AND model_key = ?3",
            params![content_hash, prompt_version, model_key],
            |row| {
                Ok(SkillSummaryCacheRecord {
                    content_hash: row.get(0)?,
                    prompt_version: row.get(1)?,
                    model_key: row.get(2)?,
                    name: row.get(3)?,
                    summary: row.get(4)?,
                    capabilities: decode_strings(row.get::<_, String>(5)?),
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            },
        )
        .optional()
        .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn save_skill_summary_cache(
        &self,
        record: &SkillSummaryCacheRecord,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO skill_summary_cache (
                content_hash, prompt_version, model_key, name, summary,
                capabilities_json, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(content_hash, prompt_version, model_key) DO UPDATE SET
                name = excluded.name,
                summary = excluded.summary,
                capabilities_json = excluded.capabilities_json,
                updated_at = excluded.updated_at",
            params![
                record.content_hash,
                record.prompt_version,
                record.model_key,
                record.name,
                record.summary,
                encode_strings(&record.capabilities)?,
                record.created_at,
                record.updated_at,
            ],
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
        Ok(())
    }

    pub(crate) fn get_skill_update_policy(
        &self,
        skill_id: &str,
    ) -> Result<Option<SkillUpdatePolicyRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT skill_id, mode, pinned_ref, ignored_hash, trusted, updated_at
             FROM skill_update_policies WHERE skill_id = ?1",
            [skill_id],
            |row| {
                Ok(SkillUpdatePolicyRecord {
                    skill_id: row.get(0)?,
                    mode: row.get(1)?,
                    pinned_ref: row.get(2)?,
                    ignored_hash: row.get(3)?,
                    trusted: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn save_skill_update_policy(
        &self,
        record: &SkillUpdatePolicyRecord,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO skill_update_policies (
                skill_id, mode, pinned_ref, ignored_hash, trusted, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(skill_id) DO UPDATE SET
                mode = excluded.mode,
                pinned_ref = excluded.pinned_ref,
                ignored_hash = excluded.ignored_hash,
                trusted = excluded.trusted,
                updated_at = excluded.updated_at",
            params![
                record.skill_id,
                record.mode,
                record.pinned_ref,
                record.ignored_hash,
                record.trusted,
                record.updated_at,
            ],
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
        Ok(())
    }
}

fn map_classification(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillClassificationRecord> {
    Ok(SkillClassificationRecord {
        entity_kind: row.get(0)?,
        entity_id: row.get(1)?,
        primary_category: row.get(2)?,
        secondary_categories: decode_strings(row.get::<_, String>(3)?),
        platform_tags: decode_strings(row.get::<_, String>(4)?),
        capability_tags: decode_strings(row.get::<_, String>(5)?),
        status: row.get(6)?,
        source: row.get(7)?,
        confidence: row.get(8)?,
        reason: row.get(9)?,
        locked: row.get(10)?,
        taxonomy_version: row.get(11)?,
        content_hash: row.get(12)?,
        classified_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn encode_strings(values: &[String]) -> Result<String, AppError> {
    serde_json::to_string(values).map_err(|error| AppError::Database(error.to_string()))
}

fn decode_strings(value: String) -> Vec<String> {
    serde_json::from_str(&value).unwrap_or_default()
}
