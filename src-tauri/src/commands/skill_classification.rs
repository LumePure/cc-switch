use crate::services::skill_classification::{
    self, ClassifySkillEntitiesRequest, ClassifySkillEntitiesResult,
    SaveSkillClassificationRequest, SkillCategoryDefinition, SkillClassification,
};
use crate::store::AppState;
use tauri::State;

#[tauri::command]
pub fn get_skill_category_definitions() -> Vec<SkillCategoryDefinition> {
    skill_classification::category_definitions()
}

#[tauri::command]
pub fn get_skill_classifications(
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillClassification>, String> {
    skill_classification::list(&app_state.db).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn save_skill_classification(
    request: SaveSkillClassificationRequest,
    app_state: State<'_, AppState>,
) -> Result<SkillClassification, String> {
    skill_classification::save_manual(&app_state.db, request).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn classify_skill_entities(
    request: ClassifySkillEntitiesRequest,
    app_state: State<'_, AppState>,
) -> Result<ClassifySkillEntitiesResult, String> {
    let db = app_state.db.clone();
    skill_classification::classify(&db, request)
        .await
        .map_err(|error| error.to_string())
}
