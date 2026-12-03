use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_specta::Event;

use crate::{
    settings,
};

pub const MAIN_WINDOW: &str = "main";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction {
    CaptureScreen,
    ToggleRecording,
    ToggleScreenShareHiding,
    ToggleClickThrough,
    NewConversation,
    CancelTurn,
}

impl ShortcutAction {
    const DEFAULTS: [(Self, &'static str); 6] = [
        (Self::CaptureScreen, "CommandOrControl+Shift+S"),
        (Self::ToggleRecording, "CommandOrControl+Shift+Space"),
        (Self::ToggleScreenShareHiding, "CommandOrControl+Shift+H"),
        (Self::ToggleClickThrough, "CommandOrControl+Shift+U"),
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

/// Look up the action at keypress time so two actions can exchange registered keys.
fn bind(app: &AppHandle, accelerator: &str) -> Result<(), String> {
    app.global_shortcut().on_shortcut(accelerator, |app, key, event| {
        if event.state() != ShortcutState::Pressed {
            return;
        }
        let registry = app.state::<ShortcutRegistry>();
        let action = registry.0.lock().expect("shortcut registry poisoned").iter()
            .find(|status| status.error.is_none() && parse(&status.accelerator) == Ok((key.mods, key.key)))
            .map(|status| status.action);
        if let Some(action) = action {
            perform(app, action);
        }
    }).map_err(|e| format!("macOS refused {accelerator}: {e}"))
}

pub fn register(app: &AppHandle, bindings: &[ShortcutBinding]) {
    let statuses = effective(bindings).into_iter().map(|binding| {
        let error = bind(app, &binding.accelerator).err();
        ShortcutStatus { action: binding.action, accelerator: binding.accelerator, error }
    }).collect();
    *app.state::<ShortcutRegistry>().0.lock().expect("shortcut registry poisoned") = statuses;
}

pub struct ShortcutChange {
    statuses: Vec<ShortcutStatus>,
    added: Vec<String>,
    removed: Vec<String>,
}

impl ShortcutChange {
    /// Reserve replacements before releasing any working key. A rejected batch only releases its additions.
    fn prepare(
        previous: &[ShortcutStatus],
        bindings: &[ShortcutBinding],
        mut reserve: impl FnMut(&str) -> Result<(), String>,
        mut release: impl FnMut(&str),
    ) -> Result<Self, String> {
        let mut added = Vec::<String>::new();
        let mut statuses = Vec::new();
        for binding in bindings {
            let key = parse(&binding.accelerator);
            let existing = previous.iter().find(|old| {
                parse(&old.accelerator) == key && (old.error.is_none() || old.action == binding.action)
            });
            if existing.is_none() {
                if let Err(error) = reserve(&binding.accelerator) {
                    for key in &added { release(key); }
                    return Err(error);
                }
                added.push(binding.accelerator.clone());
            }
            statuses.push(ShortcutStatus {
                action: binding.action,
                accelerator: binding.accelerator.clone(),
                error: existing.and_then(|old| old.error.clone()),
            });
        }
        let removed = previous.iter()
            .filter(|old| old.error.is_none() && !bindings.iter().any(|new| parse(&old.accelerator) == parse(&new.accelerator)))
            .map(|old| old.accelerator.clone()).collect();
        Ok(Self { statuses, added, removed })
    }

    pub fn reserve(app: &AppHandle, bindings: &[ShortcutBinding]) -> Result<Self, String> {
        let previous = shortcut_status(app.state());
        Self::prepare(&previous, bindings, |key| bind(app, key), |key| release(app, key))
    }

    pub fn cancel(self, app: &AppHandle) {
        for key in self.added { release(app, &key); }
    }

    pub fn commit(self, app: &AppHandle) {
        *app.state::<ShortcutRegistry>().0.lock().expect("shortcut registry poisoned") = self.statuses;
        for key in self.removed { release(app, &key); }
    }
}

fn release(app: &AppHandle, key: &str) {
    if let Err(error) = app.global_shortcut().unregister(key) {
        eprintln!("could not release global shortcut {key}: {error}");
    }
}

fn perform(app: &AppHandle, action: ShortcutAction) {
    match action {
        ShortcutAction::ToggleScreenShareHiding => toggle_setting(app, |s| &mut s.hide_from_screen_sharing),
        ShortcutAction::ToggleClickThrough => toggle_setting(app, |s| &mut s.click_through),
        ShortcutAction::CaptureScreen | ShortcutAction::ToggleRecording => {
            let _ = ShortcutTriggered { action }.emit(app);
        }
        ShortcutAction::NewConversation | ShortcutAction::CancelTurn => {
            show_main_window(app);
            let _ = ShortcutTriggered { action }.emit(app);
        }
    }
}

pub fn toggle_setting(app: &AppHandle, flag: fn(&mut settings::Settings) -> &mut bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = settings::toggle(&app, flag).await {
            eprintln!("could not change the setting: {error}");
        }
    });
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
    fn failed_batch_releases_only_new_keys_and_swaps_reuse_working_keys() {
        let mut bindings = default_bindings();
        let previous: Vec<_> = bindings.iter().map(|b| ShortcutStatus {
            action: b.action, accelerator: b.accelerator.clone(), error: None,
        }).collect();
        let (first, rest) = bindings.split_at_mut(1);
        std::mem::swap(&mut first[0].accelerator, &mut rest[0].accelerator);
        let swapped = ShortcutChange::prepare(&previous, &bindings, |_| panic!("already reserved"), |_| panic!("still needed")).unwrap();
        assert!(swapped.removed.is_empty());
        assert_eq!(swapped.statuses[0].accelerator, previous[1].accelerator);
        assert_eq!(swapped.statuses[0].action, previous[0].action);

        bindings[0].accelerator = "Alt+KeyK".into();
        bindings[1].accelerator = "Alt+KeyL".into();
        let mut released = Vec::new();
        let rejected = ShortcutChange::prepare(&previous, &bindings, |key| {
            if key == "Alt+KeyL" { return Err("occupied".into()); }
            Ok(())
        }, |key| released.push(key.to_owned()));
        assert_eq!(rejected.err().as_deref(), Some("occupied"));
        assert_eq!(released, ["Alt+KeyK"]);
    }

    #[test]
    fn missing_actions_fall_back_to_their_defaults() {
        let saved = vec![ShortcutBinding { action: ShortcutAction::CancelTurn, accelerator: "Alt+KeyX".into() }];
        let bindings = effective(&saved);
        assert_eq!(bindings.len(), ShortcutAction::DEFAULTS.len());
        assert!(bindings.contains(&saved[0]));
    }
}
