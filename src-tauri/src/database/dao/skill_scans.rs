//! Persistence for Skills LLM scan configuration and results.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::{params, OptionalExtension};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillScanConfigRecord {
    pub enabled: bool,
    pub app_type: String,
    pub provider_id: String,
    pub model_id: String,
    pub protocol: String,
    pub input_price_per_million: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillScanResultRecord {
    pub batch_id: String,
    pub provider_app_type: String,
    pub provider_id: String,
    pub model_id: String,
    pub protocol: String,
    pub request_manifest_json: String,
    pub manifest_hash: String,
    pub input_chars: i64,
    pub estimated_input_tokens: i64,
    pub estimated_input_cost: Option<String>,
    pub result_json: Option<String>,
    pub error: Option<String>,
    pub started_at: i64,
    pub completed_at: Option<i64>,
}

impl Database {
    pub(crate) fn get_skill_scan_config(&self) -> Result<Option<SkillScanConfigRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT enabled, app_type, provider_id, model_id, protocol,
                    input_price_per_million, updated_at
             FROM skill_scan_config WHERE id = 1",
            [],
            |row| {
                Ok(SkillScanConfigRecord {
                    enabled: row.get(0)?,
                    app_type: row.get(1)?,
                    provider_id: row.get(2)?,
                    model_id: row.get(3)?,
                    protocol: row.get(4)?,
                    input_price_per_million: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn save_skill_scan_config(
        &self,
        config: &SkillScanConfigRecord,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO skill_scan_config (
                id, enabled, app_type, provider_id, model_id, protocol,
                input_price_per_million, updated_at
             ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                enabled = excluded.enabled,
                app_type = excluded.app_type,
                provider_id = excluded.provider_id,
                model_id = excluded.model_id,
                protocol = excluded.protocol,
                input_price_per_million = excluded.input_price_per_million,
                updated_at = excluded.updated_at",
            params![
                config.enabled,
                config.app_type,
                config.provider_id,
                config.model_id,
                config.protocol,
                config.input_price_per_million,
                config.updated_at,
            ],
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
        Ok(())
    }

    pub(crate) fn get_skill_scan_result(
        &self,
        batch_id: &str,
    ) -> Result<Option<SkillScanResultRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT batch_id, provider_app_type, provider_id, model_id, protocol,
                    request_manifest_json, manifest_hash, input_chars,
                    estimated_input_tokens, estimated_input_cost, result_json,
                    error, started_at, completed_at
             FROM skill_scan_results WHERE batch_id = ?1",
            [batch_id],
            map_skill_scan_result,
        )
        .optional()
        .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn begin_skill_scan(&self, result: &SkillScanResultRecord) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let transaction = conn
            .transaction()
            .map_err(|error| AppError::Database(error.to_string()))?;

        let changed = transaction
            .execute(
                "UPDATE skill_change_batches
                 SET status = 'scanning', updated_at = ?2
                 WHERE id = ?1 AND status IN ('ready', 'failed', 'review')",
                params![result.batch_id, result.started_at],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        if changed != 1 {
            return Err(AppError::Config(format!(
                "Skills change batch is not ready for scanning: {}",
                result.batch_id
            )));
        }

        transaction
            .execute(
                "INSERT INTO skill_scan_results (
                    batch_id, provider_app_type, provider_id, model_id, protocol,
                    request_manifest_json, manifest_hash, input_chars,
                    estimated_input_tokens, estimated_input_cost, result_json,
                    error, started_at, completed_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, NULL, ?11, NULL)
                 ON CONFLICT(batch_id) DO UPDATE SET
                    provider_app_type = excluded.provider_app_type,
                    provider_id = excluded.provider_id,
                    model_id = excluded.model_id,
                    protocol = excluded.protocol,
                    request_manifest_json = excluded.request_manifest_json,
                    manifest_hash = excluded.manifest_hash,
                    input_chars = excluded.input_chars,
                    estimated_input_tokens = excluded.estimated_input_tokens,
                    estimated_input_cost = excluded.estimated_input_cost,
                    result_json = NULL,
                    error = NULL,
                    started_at = excluded.started_at,
                    completed_at = NULL",
                params![
                    result.batch_id,
                    result.provider_app_type,
                    result.provider_id,
                    result.model_id,
                    result.protocol,
                    result.request_manifest_json,
                    result.manifest_hash,
                    result.input_chars,
                    result.estimated_input_tokens,
                    result.estimated_input_cost,
                    result.started_at,
                ],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;

        transaction
            .commit()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn complete_skill_scan(
        &self,
        batch_id: &str,
        result_json: &str,
        completed_at: i64,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let transaction = conn
            .transaction()
            .map_err(|error| AppError::Database(error.to_string()))?;
        let updated_result = transaction
            .execute(
                "UPDATE skill_scan_results
                 SET result_json = ?2, error = NULL, completed_at = ?3
                 WHERE batch_id = ?1",
                params![batch_id, result_json, completed_at],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        let updated_batch = transaction
            .execute(
                "UPDATE skill_change_batches
                 SET status = 'review', updated_at = ?2
                 WHERE id = ?1 AND status = 'scanning'",
                params![batch_id, completed_at],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        if updated_result != 1 || updated_batch != 1 {
            return Err(AppError::Config(format!(
                "Skills scan state changed before completion: {batch_id}"
            )));
        }
        transaction
            .commit()
            .map_err(|error| AppError::Database(error.to_string()))
    }

    pub(crate) fn fail_skill_scan(
        &self,
        batch_id: &str,
        error_message: &str,
        completed_at: i64,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let transaction = conn
            .transaction()
            .map_err(|error| AppError::Database(error.to_string()))?;
        transaction
            .execute(
                "UPDATE skill_scan_results
                 SET result_json = NULL, error = ?2, completed_at = ?3
                 WHERE batch_id = ?1",
                params![batch_id, error_message, completed_at],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        transaction
            .execute(
                "UPDATE skill_change_batches
                 SET status = 'failed', updated_at = ?2
                 WHERE id = ?1 AND status = 'scanning'",
                params![batch_id, completed_at],
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        transaction
            .commit()
            .map_err(|error| AppError::Database(error.to_string()))
    }
}

fn map_skill_scan_result(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillScanResultRecord> {
    Ok(SkillScanResultRecord {
        batch_id: row.get(0)?,
        provider_app_type: row.get(1)?,
        provider_id: row.get(2)?,
        model_id: row.get(3)?,
        protocol: row.get(4)?,
        request_manifest_json: row.get(5)?,
        manifest_hash: row.get(6)?,
        input_chars: row.get(7)?,
        estimated_input_tokens: row.get(8)?,
        estimated_input_cost: row.get(9)?,
        result_json: row.get(10)?,
        error: row.get(11)?,
        started_at: row.get(12)?,
        completed_at: row.get(13)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::SkillChangeBatchRecord;

    fn insert_ready_batch(db: &Database) {
        db.insert_skill_change_batch(&SkillChangeBatchRecord {
            id: "batch-1".to_string(),
            status: "collecting".to_string(),
            before_snapshot_json: "{}".to_string(),
            before_hash: "before".to_string(),
            after_snapshot_json: None,
            after_hash: None,
            latest_fingerprint: "fingerprint".to_string(),
            changes_json: "[]".to_string(),
            first_event_at: 1,
            last_event_at: 1,
            ready_at: None,
            created_at: 1,
            updated_at: 1,
        })
        .expect("insert batch");
        db.set_skill_change_batch_status("batch-1", "ready", 2)
            .expect("ready batch");
    }

    #[test]
    fn scan_config_and_result_round_trip() {
        let db = Database::memory().expect("create database");
        let config = SkillScanConfigRecord {
            enabled: true,
            app_type: "codex".to_string(),
            provider_id: "provider-1".to_string(),
            model_id: "model-1".to_string(),
            protocol: "openai_chat".to_string(),
            input_price_per_million: Some("0.25".to_string()),
            updated_at: 10,
        };
        db.save_skill_scan_config(&config).expect("save config");
        assert_eq!(
            db.get_skill_scan_config().expect("load config"),
            Some(config)
        );

        insert_ready_batch(&db);
        let result = SkillScanResultRecord {
            batch_id: "batch-1".to_string(),
            provider_app_type: "codex".to_string(),
            provider_id: "provider-1".to_string(),
            model_id: "model-1".to_string(),
            protocol: "openai_chat".to_string(),
            request_manifest_json: "[]".to_string(),
            manifest_hash: "manifest".to_string(),
            input_chars: 400,
            estimated_input_tokens: 100,
            estimated_input_cost: Some("0.000025".to_string()),
            result_json: None,
            error: None,
            started_at: 20,
            completed_at: None,
        };
        db.begin_skill_scan(&result).expect("begin scan");
        db.complete_skill_scan("batch-1", "{\"skills\":[]}", 30)
            .expect("complete scan");
        let stored = db
            .get_skill_scan_result("batch-1")
            .expect("load result")
            .expect("result exists");
        assert_eq!(stored.result_json.as_deref(), Some("{\"skills\":[]}"));
        assert_eq!(stored.completed_at, Some(30));
    }
}
