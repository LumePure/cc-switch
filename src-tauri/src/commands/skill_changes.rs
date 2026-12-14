use crate::services::skill_watcher::SkillChangeBatchSummary;
use crate::store::AppState;
use chrono::Utc;
use tauri::State;

#[tauri::command]
pub fn get_pending_skill_change_batches(
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillChangeBatchSummary>, String> {
    if crate::settings::get_skills_external_management() {
        return Ok(Vec::new());
    }
    app_state
        .db
        .get_actionable_skill_change_batches()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|record| SkillChangeBatchSummary::try_from(record).map_err(|error| error.to_string()))
        .collect()
}

#[tauri::command]
pub fn dismiss_skill_change_batch(
    id: String,
    app_state: State<'_, AppState>,
) -> Result<(), String> {
    let _state_guard = crate::services::skill::skill_state_write_guard();
    crate::services::skill::ensure_internal_skill_management()
        .map_err(|error| error.to_string())?;
    let actionable = app_state
        .db
        .get_actionable_skill_change_batches()
        .map_err(|error| error.to_string())?
        .into_iter()
        .any(|batch| batch.id == id);
    if !actionable {
        return Err(format!("Skills change batch is not pending: {id}"));
    }

    let changed = app_state
        .db
        .set_skill_change_batch_status(&id, "dismissed", Utc::now().timestamp())
        .map_err(|error| error.to_string())?;
    if !changed {
        return Err(format!("Skills change batch not found: {id}"));
    }
    Ok(())
}
