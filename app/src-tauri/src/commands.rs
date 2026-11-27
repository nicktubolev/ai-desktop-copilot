use tauri::{ipc::Channel, State};

use crate::{
    error::AppResult,
    error::AppError,
    model::{Conversation, ConversationDetail, ProviderKind, ProviderModel, ProviderSession, SubmittedTurn, TurnEvent},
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
