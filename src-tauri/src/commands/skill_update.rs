use crate::services::skill_update::{self, SkillUpdatePolicy};
use crate::store::AppState;
use tauri::State;

#[tauri::command]
pub fn get_skill_update_policy(
    skill_id: String,
    app_state: State<'_, AppState>,
) -> Result<SkillUpdatePolicy, String> {
    skill_update::get_policy(&app_state.db, &skill_id).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn save_skill_update_policy(
    policy: SkillUpdatePolicy,
    app_state: State<'_, AppState>,
) -> Result<SkillUpdatePolicy, String> {
    skill_update::save_policy(&app_state.db, policy).map_err(|error| error.to_string())
}
