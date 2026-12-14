//! Skills file-change watcher persistence.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::{params, OptionalExtension};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillWatchStateRecord {
    pub snapshot_json: String,
    pub snapshot_hash: String,
    pub fingerprint: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillChangeBatchRecord {
    pub id: String,
    pub status: String,
    pub before_snapshot_json: String,
    pub before_hash: String,
    pub after_snapshot_json: Option<String>,
    pub after_hash: Option<String>,
    pub latest_fingerprint: String,
    pub changes_json: String,
    pub first_event_at: i64,
    pub last_event_at: i64,
    pub ready_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Database {
    pub(crate) fn get_skill_watch_state(&self) -> Result<Option<SkillWatchStateRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT snapshot_json, snapshot_hash, fingerprint, updated_at
             FROM skill_watch_state WHERE id = 1",
            [],
            |row| {
                Ok(SkillWatchStateRecord {
                    snapshot_json: row.get(0)?,
                    snapshot_hash: row.get(1)?,
                    fingerprint: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub(crate) fn upsert_skill_watch_state(
        &self,
        state: &SkillWatchStateRecord,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO skill_watch_state
                (id, snapshot_json, snapshot_hash, fingerprint, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                snapshot_json = excluded.snapshot_json,
                snapshot_hash = excluded.snapshot_hash,
                fingerprint = excluded.fingerprint,
                updated_at = excluded.updated_at",
            params![
                state.snapshot_json,
                state.snapshot_hash,
                state.fingerprint,
                state.updated_at
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub(crate) fn get_collecting_skill_change_batch(
        &self,
    ) -> Result<Option<SkillChangeBatchRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT id, status, before_snapshot_json, before_hash,
                    after_snapshot_json, after_hash, latest_fingerprint,
                    changes_json, first_event_at, last_event_at, ready_at,
                    created_at, updated_at
             FROM skill_change_batches
             WHERE status = 'collecting'
             ORDER BY created_at ASC
             LIMIT 1",
            [],
            map_skill_change_batch,
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub(crate) fn insert_skill_change_batch(
        &self,
        batch: &SkillChangeBatchRecord,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO skill_change_batches (
                id, status, before_snapshot_json, before_hash,
                after_snapshot_json, after_hash, latest_fingerprint,
                changes_json, first_event_at, last_event_at, ready_at,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                batch.id,
                batch.status,
                batch.before_snapshot_json,
                batch.before_hash,
                batch.after_snapshot_json,
                batch.after_hash,
                batch.latest_fingerprint,
                batch.changes_json,
                batch.first_event_at,
                batch.last_event_at,
                batch.ready_at,
                batch.created_at,
                batch.updated_at,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub(crate) fn touch_collecting_skill_change_batch(
        &self,
        id: &str,
        fingerprint: &str,
        last_event_at: i64,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let changed = conn
            .execute(
                "UPDATE skill_change_batches
                 SET latest_fingerprint = ?2, last_event_at = ?3, updated_at = ?3
                 WHERE id = ?1 AND status = 'collecting'",
                params![id, fingerprint, last_event_at],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(changed == 1)
    }

    pub(crate) fn update_collecting_skill_change_baseline(
        &self,
        id: &str,
        before_snapshot_json: &str,
        before_hash: &str,
        fingerprint: &str,
        updated_at: i64,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let changed = conn
            .execute(
                "UPDATE skill_change_batches
                 SET before_snapshot_json = ?2, before_hash = ?3,
                     latest_fingerprint = ?4, updated_at = ?5
                 WHERE id = ?1 AND status = 'collecting'",
                params![
                    id,
                    before_snapshot_json,
                    before_hash,
                    fingerprint,
                    updated_at
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(changed == 1)
    }

    // These fields map directly to the two writes in one atomic batch transition.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finalize_skill_change_batch(
        &self,
        batch_id: &str,
        after_snapshot_json: &str,
        after_hash: &str,
        fingerprint: &str,
        changes_json: &str,
        status: &str,
        ready_at: i64,
    ) -> Result<bool, AppError> {
        if !matches!(status, "ready" | "dismissed") {
            return Err(AppError::Config(format!(
                "invalid finalized skill change batch status: {status}"
            )));
        }

        let mut conn = lock_conn!(self.conn);
        let transaction = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        let changed = transaction
            .execute(
                "UPDATE skill_change_batches
                 SET status = ?2, after_snapshot_json = ?3, after_hash = ?4,
                     latest_fingerprint = ?5, changes_json = ?6,
                     ready_at = ?7, updated_at = ?7
                 WHERE id = ?1 AND status = 'collecting'",
                params![
                    batch_id,
                    status,
                    after_snapshot_json,
                    after_hash,
                    fingerprint,
                    changes_json,
                    ready_at
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        if changed == 1 {
            transaction
                .execute(
                    "INSERT INTO skill_watch_state
                        (id, snapshot_json, snapshot_hash, fingerprint, updated_at)
                     VALUES (1, ?1, ?2, ?3, ?4)
                     ON CONFLICT(id) DO UPDATE SET
                        snapshot_json = excluded.snapshot_json,
                        snapshot_hash = excluded.snapshot_hash,
                        fingerprint = excluded.fingerprint,
                        updated_at = excluded.updated_at",
                    params![after_snapshot_json, after_hash, fingerprint, ready_at],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        transaction
            .commit()
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(changed == 1)
    }

    #[cfg(test)]
    pub(crate) fn get_ready_skill_change_batches(
        &self,
    ) -> Result<Vec<SkillChangeBatchRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut statement = conn
            .prepare(
                "SELECT id, status, before_snapshot_json, before_hash,
                        after_snapshot_json, after_hash, latest_fingerprint,
                        changes_json, first_event_at, last_event_at, ready_at,
                        created_at, updated_at
                 FROM skill_change_batches
                 WHERE status = 'ready'
                 ORDER BY ready_at ASC, created_at ASC",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = statement
            .query_map([], map_skill_change_batch)
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub(crate) fn get_actionable_skill_change_batches(
        &self,
    ) -> Result<Vec<SkillChangeBatchRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut statement = conn
            .prepare(
                "SELECT id, status, before_snapshot_json, before_hash,
                        after_snapshot_json, after_hash, latest_fingerprint,
                        changes_json, first_event_at, last_event_at, ready_at,
                        created_at, updated_at
                 FROM skill_change_batches
                 WHERE status IN ('ready', 'review', 'failed')
                 ORDER BY ready_at ASC, created_at ASC",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = statement
            .query_map([], map_skill_change_batch)
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub(crate) fn get_skill_change_batch(
        &self,
        id: &str,
    ) -> Result<Option<SkillChangeBatchRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT id, status, before_snapshot_json, before_hash,
                    after_snapshot_json, after_hash, latest_fingerprint,
                    changes_json, first_event_at, last_event_at, ready_at,
                    created_at, updated_at
             FROM skill_change_batches WHERE id = ?1",
            [id],
            map_skill_change_batch,
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub(crate) fn set_skill_change_batch_status(
        &self,
        id: &str,
        status: &str,
        updated_at: i64,
    ) -> Result<bool, AppError> {
        const ALLOWED_STATUSES: &[&str] = &[
            "ready",
            "scanning",
            "review",
            "applied",
            "dismissed",
            "failed",
        ];
        if !ALLOWED_STATUSES.contains(&status) {
            return Err(AppError::Config(format!(
                "invalid skill change batch status: {status}"
            )));
        }

        let conn = lock_conn!(self.conn);
        let changed = conn
            .execute(
                "UPDATE skill_change_batches SET status = ?2, updated_at = ?3
                 WHERE id = ?1",
                params![id, status, updated_at],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(changed == 1)
    }
}

fn map_skill_change_batch(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillChangeBatchRecord> {
    Ok(SkillChangeBatchRecord {
        id: row.get(0)?,
        status: row.get(1)?,
        before_snapshot_json: row.get(2)?,
        before_hash: row.get(3)?,
        after_snapshot_json: row.get(4)?,
        after_hash: row.get(5)?,
        latest_fingerprint: row.get(6)?,
        changes_json: row.get(7)?,
        first_event_at: row.get(8)?,
        last_event_at: row.get(9)?,
        ready_at: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_and_finalizes_skill_change_batch() {
        let db = Database::memory().expect("create database");
        let state = SkillWatchStateRecord {
            snapshot_json: "{\"version\":1,\"entries\":{},\"skillHashes\":{}}".to_string(),
            snapshot_hash: "before-hash".to_string(),
            fingerprint: "before-fingerprint".to_string(),
            updated_at: 10,
        };
        db.upsert_skill_watch_state(&state).expect("save state");
        assert_eq!(db.get_skill_watch_state().expect("load state"), Some(state));

        let batch = SkillChangeBatchRecord {
            id: "batch-1".to_string(),
            status: "collecting".to_string(),
            before_snapshot_json: "before-json".to_string(),
            before_hash: "before-hash".to_string(),
            after_snapshot_json: None,
            after_hash: None,
            latest_fingerprint: "fingerprint-1".to_string(),
            changes_json: "[]".to_string(),
            first_event_at: 20,
            last_event_at: 20,
            ready_at: None,
            created_at: 20,
            updated_at: 20,
        };
        db.insert_skill_change_batch(&batch).expect("insert batch");
        assert_eq!(
            db.get_collecting_skill_change_batch()
                .expect("load collecting batch"),
            Some(batch)
        );

        assert!(db
            .touch_collecting_skill_change_batch("batch-1", "fingerprint-2", 30)
            .expect("touch batch"));
        assert!(db
            .finalize_skill_change_batch(
                "batch-1",
                "after-json",
                "after-hash",
                "fingerprint-2",
                "[{\"kind\":\"added\"}]",
                "ready",
                40,
            )
            .expect("finalize batch"));

        let ready = db
            .get_ready_skill_change_batches()
            .expect("load ready batches");
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].id, "batch-1");
        assert_eq!(ready[0].after_hash.as_deref(), Some("after-hash"));
        assert_eq!(
            db.get_skill_watch_state()
                .expect("load finalized state")
                .expect("state exists")
                .snapshot_hash,
            "after-hash"
        );
    }
}
