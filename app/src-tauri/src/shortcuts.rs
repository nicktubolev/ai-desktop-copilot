use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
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

/// Shortcuts that macOS or nearly every app already owns.
const RESERVED: &[&str] = &[
    "CommandOrControl+Space",
    "Control+Space",
    "CommandOrControl+Tab",
    "CommandOrControl+Q",
    "CommandOrControl+W",
    "CommandOrControl+H",
    "CommandOrControl+M",
    "CommandOrControl+A",
    "CommandOrControl+C",
    "CommandOrControl+V",
    "CommandOrControl+X",
    "CommandOrControl+Z",
    "CommandOrControl+Shift+3",
    "CommandOrControl+Shift+4",
    "CommandOrControl+Shift+5",
    "CommandOrControl+Alt+Escape",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutBinding {
    pub action: ShortcutAction,
    /// Tauri accelerator, for example `CommandOrControl+Shift+S`.
    pub accelerator: String,
}

pub fn default_bindings() -> Vec<ShortcutBinding> {
    ShortcutAction::DEFAULTS.iter().map(|&(action, accelerator)| ShortcutBinding { action, accelerator: accelerator.to_owned() }).collect()
}

/// One binding per action: the saved one, or the default for actions added after the settings were saved.
pub fn effective(bindings: &[ShortcutBinding]) -> Vec<ShortcutBinding> {
    default_bindings()
        .into_iter()
        .map(|default| bindings.iter().find(|binding| binding.action == default.action).cloned().unwrap_or(default))
        .collect()
}

fn parse(accelerator: &str) -> Result<(Modifiers, Code), String> {
    let shortcut: Shortcut = accelerator.parse().map_err(|_| format!("{accelerator} is not a valid shortcut"))?;
    Ok((shortcut.mods, shortcut.key))
}

/// Rejects shortcuts that are invalid, lack a Command/Control/Option modifier, belong to the system, or repeat.
pub fn validate(bindings: &[ShortcutBinding]) -> Result<(), String> {
    let reserved: Vec<_> = RESERVED.iter().filter_map(|accelerator| parse(accelerator).ok()).collect();
    let mut seen = Vec::new();
    for binding in effective(bindings) {
        let parsed = parse(&binding.accelerator)?;
        if !parsed.0.intersects(Modifiers::SUPER | Modifiers::CONTROL | Modifiers::ALT) {
            return Err(format!("{} needs Command, Control or Option", binding.accelerator));
        }
        if reserved.contains(&parsed) {
            return Err(format!("{} is reserved by macOS or other apps", binding.accelerator));
        }
        if seen.contains(&parsed) {
            return Err(format!("{} is used for two actions", binding.accelerator));
        }
        seen.push(parsed);
    }
    Ok(())
}

/// Replaces every app shortcut with `bindings`; failures are kept for `shortcut_status`.
pub fn register(app: &AppHandle, bindings: &[ShortcutBinding]) {
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let statuses = effective(bindings)
        .into_iter()
        .map(|ShortcutBinding { action, accelerator }| {
            let registered = shortcuts.on_shortcut(accelerator.as_str(), move |app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    perform(app, action);
                }
            });
            ShortcutStatus { action, accelerator, error: registered.err().map(|e| e.to_string()) }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn with(action: ShortcutAction, accelerator: &str) -> Vec<ShortcutBinding> {
        let mut bindings = default_bindings();
        bindings.iter_mut().filter(|b| b.action == action).for_each(|b| b.accelerator = accelerator.to_owned());
        bindings
    }

    #[test]
    fn defaults_are_valid_and_bad_bindings_are_rejected_with_a_reason() {
        assert_eq!(validate(&default_bindings()), Ok(()));
        assert_eq!(validate(&with(ShortcutAction::CaptureScreen, "Alt+Shift+KeyK")), Ok(()));
        let cases = [
            ("Shift+KeyK", "needs Command"),
            ("Command+Space", "reserved"),
            ("Command+Shift+Digit4", "reserved"),
            ("CommandOrControl+Shift+N", "two actions"),
            ("Command+Nope", "not a valid"),
        ];
        for (accelerator, reason) in cases {
            let error = validate(&with(ShortcutAction::CaptureScreen, accelerator)).unwrap_err();
            assert!(error.contains(reason), "{accelerator}: {error}");
        }
    }

    #[test]
    fn missing_actions_fall_back_to_their_defaults() {
        let saved = vec![ShortcutBinding { action: ShortcutAction::CancelTurn, accelerator: "Alt+KeyX".into() }];
        let bindings = effective(&saved);
        assert_eq!(bindings.len(), ShortcutAction::DEFAULTS.len());
        assert!(bindings.contains(&saved[0]));
    }
}
