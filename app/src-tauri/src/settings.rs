use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::{error::AppResult, shortcuts::MAIN_WINDOW, turns::Turns};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Asks macOS to leave the window out of screen sharing and recording. Capture tools may ignore it.
    pub hide_from_screen_sharing: bool,
    /// Sends a screenshot to the provider right after capture instead of leaving it as a draft.
    pub auto_submit_screenshots: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { hide_from_screen_sharing: false, auto_submit_screenshots: true }
    }
}

/// Pushes settings that live outside the webview to the native window.
pub fn apply(app: &AppHandle, settings: &Settings) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.set_content_protected(settings.hide_from_screen_sharing);
    }
}

pub async fn save(app: &AppHandle, settings: Settings) -> AppResult<Settings> {
    app.state::<Turns>().store().save_settings(&settings).await?;
    apply(app, &settings);
    let _ = settings.clone().emit(app);
    Ok(settings)
}

#[tauri::command]
#[specta::specta]
pub async fn get_settings(turns: State<'_, Turns>) -> AppResult<Settings> {
    turns.store().settings().await
}

#[tauri::command]
#[specta::specta]
pub async fn update_settings(app: AppHandle, settings: Settings) -> AppResult<Settings> {
    save(&app, settings).await
}
