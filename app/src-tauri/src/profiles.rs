use std::path::Path;

use tauri::State;

use crate::{
    documents,
    error::{AppError, AppResult},
    model::{Conversation, Profile, ProfileDocument},
    turns::Turns,
};

#[tauri::command]
#[specta::specta]
pub async fn list_profiles(turns: State<'_, Turns>) -> AppResult<Vec<Profile>> {
    turns.store().list_profiles().await
}

#[tauri::command]
#[specta::specta]
pub async fn create_profile(turns: State<'_, Turns>, name: String) -> AppResult<Profile> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::InvalidInput("profile name is empty".into()));
    }
    turns.store().create_profile(name).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_profile(turns: State<'_, Turns>, profile: Profile) -> AppResult<Profile> {
    turns.store().update_profile(&profile).await
}

/// Conversations using the profile keep their history and continue without it.
#[tauri::command]
#[specta::specta]
pub async fn delete_profile(turns: State<'_, Turns>, profile_id: String) -> AppResult<()> {
    turns.store().delete_profile(&profile_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_conversation_profile(
    turns: State<'_, Turns>,
    conversation_id: String,
    profile_id: Option<String>,
) -> AppResult<Conversation> {
    turns.store().set_conversation_profile(&conversation_id, profile_id.as_deref()).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_profile_documents(turns: State<'_, Turns>, profile_id: String) -> AppResult<Vec<ProfileDocument>> {
    turns.store().list_profile_documents(&profile_id).await
}

/// Extracts the file locally and indexes its text; the original file is never modified.
#[tauri::command]
#[specta::specta]
pub async fn add_profile_document(turns: State<'_, Turns>, profile_id: String, path: String) -> AppResult<ProfileDocument> {
    turns.store().profile(&profile_id).await?;
    let text = {
        let path = path.clone();
        tauri::async_runtime::spawn_blocking(move || documents::extract(Path::new(&path))).await.map_err(|e| AppError::InvalidInput(e.to_string()))??
    };
    turns.store().add_profile_document(&profile_id, &path, &text).await
}

/// Removes the document and its index entries, so later turns can no longer quote it.
#[tauri::command]
#[specta::specta]
pub async fn remove_profile_document(turns: State<'_, Turns>, document_id: String) -> AppResult<()> {
    turns.store().remove_profile_document(&document_id).await
}
