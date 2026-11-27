use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::{error::AppResult, recording::RecordingSource, shortcuts::MAIN_WINDOW, speech::TranscriptionLanguage, turns::Turns};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Asks macOS to leave the window out of screen sharing and recording. Capture tools may ignore it.
    pub hide_from_screen_sharing: bool,
    /// Sends a screenshot to the provider right after capture instead of leaving it as a draft.
    pub auto_submit_screenshots: bool,
    pub recording_source: RecordingSource,
    pub transcription_language: TranscriptionLanguage,
    /// Sends a successful transcript right away instead of placing it in the composer for review.
    pub auto_submit_transcripts: bool,
    /// Recording stops automatically after this many seconds.
    pub recording_cap_seconds: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hide_from_screen_sharing: false,
            auto_submit_screenshots: true,
            recording_source: RecordingSource::System,
            transcription_language: TranscriptionLanguage::Auto,
            auto_submit_transcripts: true,
            recording_cap_seconds: 300,
        }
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
