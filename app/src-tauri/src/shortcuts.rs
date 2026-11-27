use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_specta::Event;

use crate::{
    settings::{self, Settings},
    turns::Turns,
};

pub const MAIN_WINDOW: &str = "main";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction {
    CaptureScreen,
    ToggleRecording,
    ToggleScreenShareHiding,
    NewConversation,
    CancelTurn,
}

impl ShortcutAction {
    const DEFAULTS: [(Self, &'static str); 5] = [
        (Self::CaptureScreen, "CommandOrControl+Shift+S"),
        (Self::ToggleRecording, "CommandOrControl+Shift+Space"),
        (Self::ToggleScreenShareHiding, "CommandOrControl+Shift+H"),
        (Self::NewConversation, "CommandOrControl+Shift+N"),
        (Self::CancelTurn, "CommandOrControl+Shift+X"),
    ];
}

/// Sent to the UI for actions it performs.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Event)]
pub struct ShortcutTriggered {
    pub action: ShortcutAction,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    pub action: ShortcutAction,
    pub accelerator: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct ShortcutRegistry(Mutex<Vec<ShortcutStatus>>);

pub fn register_defaults(app: &AppHandle) {
    let statuses = ShortcutAction::DEFAULTS
        .iter()
        .map(|&(action, accelerator)| {
            let registered = app.global_shortcut().on_shortcut(accelerator, move |app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    perform(app, action);
                }
            });
            ShortcutStatus { action, accelerator: accelerator.to_owned(), error: registered.err().map(|e| e.to_string()) }
        })
        .collect();
    *app.state::<ShortcutRegistry>().0.lock().expect("shortcut registry poisoned") = statuses;
}

fn perform(app: &AppHandle, action: ShortcutAction) {
    match action {
        ShortcutAction::ToggleScreenShareHiding => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let current = app.state::<Turns>().store().settings().await.unwrap_or_default();
                let toggled = Settings { hide_from_screen_sharing: !current.hide_from_screen_sharing, ..current };
                if let Err(error) = settings::save(&app, toggled).await {
                    eprintln!("could not toggle screen-share hiding: {error}");
                }
            });
        }
        ShortcutAction::CaptureScreen | ShortcutAction::ToggleRecording => {
            let _ = ShortcutTriggered { action }.emit(app);
        }
        ShortcutAction::NewConversation | ShortcutAction::CancelTurn => {
            show_main_window(app);
            let _ = ShortcutTriggered { action }.emit(app);
        }
    }
}

/// Brings the window back from any hidden state: window hidden, app hidden, or minimized.
pub fn show_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else { return };
    #[cfg(target_os = "macos")]
    let _ = app.show();
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

#[tauri::command]
#[specta::specta]
pub fn shortcut_status(registry: State<'_, ShortcutRegistry>) -> Vec<ShortcutStatus> {
    registry.0.lock().expect("shortcut registry poisoned").clone()
}
