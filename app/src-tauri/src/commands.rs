use tauri::{ipc::Channel, State};

use crate::{
    error::AppResult,
    model::{Conversation, ConversationDetail, ProviderKind, SubmittedTurn, TurnEvent},
    turns::Turns,
};

#[tauri::command]
#[specta::specta]
pub async fn list_conversations(turns: State<'_, Turns>) -> AppResult<Vec<Conversation>> {
    turns.store().list_conversations().await
}

#[tauri::command]
#[specta::specta]
pub async fn create_conversation(turns: State<'_, Turns>, provider: ProviderKind) -> AppResult<Conversation> {
    turns.store().create_conversation(provider).await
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
    on_event: Channel<TurnEvent>,
) -> AppResult<SubmittedTurn> {
    turns
        .submit(&conversation_id, &text, move |event| {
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
