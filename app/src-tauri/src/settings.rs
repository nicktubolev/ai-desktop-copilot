use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::{
    error::{AppError, AppResult},
    provider::ResponseEffort,
    recording::RecordingSource,
    shortcuts::{self, default_bindings, ShortcutBinding, MAIN_WINDOW},
    speech::{SpeechModel, TranscriptionLanguage, MAX_VOCABULARY_CHARS},
    turns::Turns,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Asks macOS to leave the window out of screen sharing and recording. Capture tools may ignore it.
    pub hide_from_screen_sharing: bool,
    /// Sends a screenshot to the provider right after capture instead of leaving it as a draft.
    pub auto_submit_screenshots: bool,
    pub recording_source: RecordingSource,
    pub space_to_record: bool,
    pub transcription_language: TranscriptionLanguage,
    pub speech_model: SpeechModel,
    /// Names and terms likely to be said, given to whisper as a hint.
    pub transcription_vocabulary: String,
    /// Sends a successful transcript right away instead of placing it in the composer for review.
    pub auto_submit_transcripts: bool,
    /// Recording stops automatically after this many seconds.
    pub recording_cap_seconds: u32,
    /// Pins the window above other apps, on every Space and over full-screen apps.
    pub always_on_top: bool,
    /// Clicks and scrolling pass through the window to the app underneath; only the shortcut or the menu bar turns it off.
    pub click_through: bool,
    pub response_effort: ResponseEffort,
    pub theme: Theme,
    /// Window background opacity in percent; text and controls stay opaque.
    pub window_opacity: u8,
    /// Hides the Dock icon; the app stays reachable from the menu bar.
    pub menu_bar_only: bool,
    pub shortcuts: Vec<ShortcutBinding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hide_from_screen_sharing: true,
            auto_submit_screenshots: true,
            recording_source: RecordingSource::Both,
            space_to_record: false,
            transcription_language: TranscriptionLanguage::Auto,
            speech_model: SpeechModel::LargeTurbo,
            transcription_vocabulary: String::new(),
            auto_submit_transcripts: true,
            recording_cap_seconds: 300,
            always_on_top: true,
            click_through: false,
            response_effort: ResponseEffort::Low,
            theme: Theme::System,
            window_opacity: 10,
            menu_bar_only: false,
            shortcuts: default_bindings(),
        }
    }
}

/// Pushes settings that live outside the webview to the native window.
pub const MIN_WINDOW_OPACITY: u8 = 10;

swift_rs::swift!(fn set_window_pinned(address: swift_rs::Int, pinned: swift_rs::Bool));
swift_rs::swift!(fn set_window_material_alpha(address: swift_rs::Int, alpha: f64));

fn apply_native(window: &tauri::WebviewWindow, pinned: bool, opacity: u8) {
    #[cfg(target_os = "macos")]
    {
        let Ok(ns_window) = window.ns_window() else { return };
        let address = ns_window as swift_rs::Int;
        let alpha = f64::from(opacity) / 100.0;
        // AppKit window properties must change on the main thread.
        let _ = window.run_on_main_thread(move || unsafe {
            set_window_pinned(address, pinned);
            set_window_material_alpha(address, alpha);
        });
    }
}

/// Shows or hides the Dock icon. Call only when the setting changes: repeated toggles make macOS leave duplicate Dock icons.
pub fn apply_dock_visibility(app: &AppHandle, menu_bar_only: bool) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(!menu_bar_only);
}

pub fn apply(app: &AppHandle, settings: &Settings) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.set_content_protected(settings.hide_from_screen_sharing);
        let _ = window.set_ignore_cursor_events(settings.click_through);
        apply_native(&window, settings.always_on_top, settings.window_opacity);
        // The webview's prefers-color-scheme follows the window appearance, so this themes the UI too.
        let _ = window.set_theme(match settings.theme {
            Theme::System => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        });
    }
}

static SAVE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Flips one on/off setting from outside the window (a shortcut or the menu bar).
pub async fn toggle(app: &AppHandle, flag: fn(&mut Settings) -> &mut bool) -> AppResult<Settings> {
    let _guard = SAVE_LOCK.lock().await;
    let mut settings = app.state::<Turns>().store().settings().await?;
    let value = flag(&mut settings);
    *value = !*value;
    save(app, settings).await
}

async fn save(app: &AppHandle, mut settings: Settings) -> AppResult<Settings> {
    settings.shortcuts = shortcuts::effective(&settings.shortcuts);
    settings.window_opacity = settings.window_opacity.clamp(MIN_WINDOW_OPACITY, 100);
    settings.transcription_vocabulary = settings.transcription_vocabulary.chars().take(MAX_VOCABULARY_CHARS).collect();
    shortcuts::validate(&settings.shortcuts).map_err(AppError::InvalidInput)?;
    let store = app.state::<Turns>().store().clone();
    let previous = store.settings().await?;
    let change = (previous.shortcuts != settings.shortcuts)
        .then(|| shortcuts::ShortcutChange::reserve(app, &settings.shortcuts))
        .transpose().map_err(AppError::InvalidInput)?;
    if let Err(error) = store.save_settings(&settings).await {
        if let Some(change) = change { change.cancel(app); }
        return Err(error);
    }
    if let Some(change) = change { change.commit(app); }
    apply(app, &settings);
    if previous.menu_bar_only != settings.menu_bar_only {
        apply_dock_visibility(app, settings.menu_bar_only);
    }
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
    let _guard = SAVE_LOCK.lock().await;
    save(&app, settings).await
}
