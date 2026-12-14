use crate::services::skill_expert::{
    self, ApplySkillExpertTeamsRequest, ApplySkillExpertTeamsResult, MergeSkillExpertTeamsRequest,
    SkillExpertTeam, SkillExpertTeamMember, SkillExpertTeamRevision, SplitSkillExpertTeamRequest,
    UpdateSkillExpertTeamRequest,
};
use crate::store::AppState;
use crate::SkillServiceState;
use tauri::State;

#[tauri::command]
pub fn get_skill_expert_teams(
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillExpertTeam>, String> {
    skill_expert::list(&app_state.db).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn apply_skill_expert_teams(
    request: ApplySkillExpertTeamsRequest,
    app_state: State<'_, AppState>,
) -> Result<ApplySkillExpertTeamsResult, String> {
    let db = app_state.db.clone();
    tokio::task::spawn_blocking(move || skill_expert::apply(&db, request))
        .await
        .map_err(|error| format!("Skills expert team task failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn get_skill_expert_member_candidates(
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillExpertTeamMember>, String> {
    skill_expert::member_candidates(&app_state.db).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn update_skill_expert_team(
    request: UpdateSkillExpertTeamRequest,
    app_state: State<'_, AppState>,
) -> Result<SkillExpertTeam, String> {
    let db = app_state.db.clone();
    tokio::task::spawn_blocking(move || skill_expert::update(&db, request))
        .await
        .map_err(|error| format!("Skills expert-team update task failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn merge_skill_expert_teams(
    request: MergeSkillExpertTeamsRequest,
    app_state: State<'_, AppState>,
) -> Result<SkillExpertTeam, String> {
    let db = app_state.db.clone();
    tokio::task::spawn_blocking(move || skill_expert::merge_virtual(&db, request))
        .await
        .map_err(|error| format!("Skills expert-team merge task failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn split_skill_expert_team(
    request: SplitSkillExpertTeamRequest,
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillExpertTeam>, String> {
    let db = app_state.db.clone();
    tokio::task::spawn_blocking(move || skill_expert::split_virtual(&db, request))
        .await
        .map_err(|error| format!("Skills expert-team split task failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn archive_skill_expert_team(
    team_id: String,
    app_state: State<'_, AppState>,
) -> Result<bool, String> {
    let db = app_state.db.clone();
    tokio::task::spawn_blocking(move || skill_expert::archive_virtual(&db, &team_id))
        .await
        .map_err(|error| format!("Skills expert-team archive task failed: {error}"))?
        .map(|()| true)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn get_skill_expert_team_revisions(
    team_id: String,
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillExpertTeamRevision>, String> {
    skill_expert::revisions(&app_state.db, &team_id).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn restore_skill_expert_team_revision(
    team_id: String,
    revision: i64,
    app_state: State<'_, AppState>,
) -> Result<SkillExpertTeam, String> {
    let db = app_state.db.clone();
    tokio::task::spawn_blocking(move || skill_expert::restore_revision(&db, &team_id, revision))
        .await
        .map_err(|error| format!("Skills expert-team restore task failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn rebuild_skill_expert_team(
    team_id: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<SkillExpertTeam, String> {
    skill_expert::rebuild_upstream(&service.0, &app_state.db, &team_id)
        .await
        .map_err(|error| error.to_string())
}
