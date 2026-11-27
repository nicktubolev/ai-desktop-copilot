use tauri::{ipc::Channel, State};

use crate::{
    error::AppResult,
    error::AppError,
    model::{Conversation, ConversationDetail, Project, ProviderKind, ProviderModel, ProviderSession, ExternalActivity, Reconciliation, SubmittedTurn, TurnEvent},
    turns::Turns,
};

#[tauri::command]
#[specta::specta]
pub async fn list_conversations(turns: State<'_, Turns>) -> AppResult<Vec<Conversation>> {
    turns.store().list_conversations().await
}

#[tauri::command]
#[specta::specta]
pub async fn create_conversation(
    turns: State<'_, Turns>,
    provider: ProviderKind,
    model: Option<String>,
) -> AppResult<Conversation> {
    turns.store().create_conversation(provider, model).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_provider_sessions(turns: State<'_, Turns>, provider: ProviderKind) -> AppResult<Vec<ProviderSession>> {
    turns.providers().list_sessions(provider).await.map_err(|e| AppError::Provider(e.to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn list_models(turns: State<'_, Turns>, provider: ProviderKind) -> AppResult<Vec<ProviderModel>> {
    turns.providers().list_models(provider).await.map_err(|e| AppError::Provider(e.to_string()))
}

/// Approves a directory as a read-only project root. The path comes from the native folder picker.
#[tauri::command]
#[specta::specta]
pub async fn add_project(turns: State<'_, Turns>, path: String) -> AppResult<Project> {
    let root = std::path::Path::new(&path).canonicalize().map_err(|e| AppError::InvalidInput(format!("{path}: {e}")))?;
    if !root.is_dir() {
        return Err(AppError::InvalidInput(format!("{path} is not a folder")));
    }
    let name = root.file_name().map_or_else(|| root.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    turns.store().add_project(&name, &root.to_string_lossy()).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_projects(turns: State<'_, Turns>) -> AppResult<Vec<Project>> {
    turns.store().list_projects().await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_project(turns: State<'_, Turns>, project_id: String) -> AppResult<()> {
    turns.store().remove_project(&project_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_conversation_project(
    turns: State<'_, Turns>,
    conversation_id: String,
    project_id: Option<String>,
) -> AppResult<Conversation> {
    turns.store().set_conversation_project(&conversation_id, project_id.as_deref()).await
}

/// Continues a session from the provider's own client; earlier history stays with the provider.
#[tauri::command]
#[specta::specta]
pub async fn import_provider_session(
    turns: State<'_, Turns>,
    provider: ProviderKind,
    session_id: String,
    title: String,
) -> AppResult<Conversation> {
    turns.store().import_session(provider, &session_id, &title).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_conversation(turns: State<'_, Turns>, conversation_id: String) -> AppResult<ConversationDetail> {
    turns.store().conversation_detail(&conversation_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn submit_turn(
    turns: State<'_, Turns>,
    conversation_id: String,
    text: String,
    attachment_ids: Vec<String>,
    on_event: Channel<TurnEvent>,
) -> AppResult<SubmittedTurn> {
    turns
        .submit(&conversation_id, &text, &attachment_ids, move |event| {
            // The window may be gone; the turn is already persisted, so a dropped event loses nothing.
            let _ = on_event.send(event);
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_turn(turns: State<'_, Turns>, attempt_id: String) -> AppResult<bool> {
    Ok(turns.cancel(&attempt_id).await)
}

#[tauri::command]
#[specta::specta]
pub async fn reconcile_turn(turns: State<'_, Turns>, attempt_id: String) -> AppResult<Reconciliation> {
    turns.reconcile(&attempt_id).await
}

/// Returns how many turns made in the provider's own client were added; `None` when the provider cannot read history.
#[tauri::command]
#[specta::specta]
pub async fn refresh_conversation(turns: State<'_, Turns>, conversation_id: String) -> AppResult<Option<u32>> {
    let added = turns.refresh_from_provider(&conversation_id).await?;
    Ok(added.map(|count| u32::try_from(count).unwrap_or(u32::MAX)))
}

#[tauri::command]
#[specta::specta]
pub async fn check_external_activity(turns: State<'_, Turns>, conversation_id: String) -> AppResult<ExternalActivity> {
    turns.external_activity(&conversation_id).await
}
