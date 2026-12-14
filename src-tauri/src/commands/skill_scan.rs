use crate::services::skill_scan::{
    self, SkillScanConfig, SkillScanPreflight, SkillScanProviderOption, SkillScanReview,
};
use crate::store::AppState;
use tauri::State;

#[tauri::command]
pub fn get_skill_scan_config(
    app_state: State<'_, AppState>,
) -> Result<Option<SkillScanConfig>, String> {
    skill_scan::get_config(&app_state.db).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn save_skill_scan_config(
    config: SkillScanConfig,
    app_state: State<'_, AppState>,
) -> Result<SkillScanConfig, String> {
    skill_scan::save_config(&app_state.db, config).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn list_skill_scan_provider_options(
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillScanProviderOption>, String> {
    skill_scan::list_provider_options(&app_state.db).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn preview_skill_change_scan(
    batch_id: String,
    app_state: State<'_, AppState>,
) -> Result<SkillScanPreflight, String> {
    skill_scan::preflight(&app_state.db, &batch_id).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn scan_skill_change_batch(
    batch_id: String,
    expected_manifest_hash: String,
    app_state: State<'_, AppState>,
) -> Result<SkillScanReview, String> {
    skill_scan::scan(app_state.db.clone(), batch_id, expected_manifest_hash)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn get_skill_scan_review(
    batch_id: String,
    app_state: State<'_, AppState>,
) -> Result<Option<SkillScanReview>, String> {
    skill_scan::get_review(&app_state.db, &batch_id).map_err(|error| error.to_string())
}
