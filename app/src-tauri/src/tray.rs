//! Menu bar icon: always present, so the window can be reopened when the Dock icon is hidden.
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle,
};
use tauri_specta::Event;

use crate::shortcuts::{show_main_window, toggle_setting, ShortcutAction, ShortcutTriggered};

const SHOW: &str = "show";
const NEW_CONVERSATION: &str = "new-conversation";
const CLICK_THROUGH: &str = "click-through";

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, SHOW, "Show AI Desktop Copilot", true, None::<&str>)?,
            &MenuItem::with_id(app, NEW_CONVERSATION, "New conversation", true, None::<&str>)?,
            &MenuItem::with_id(app, CLICK_THROUGH, "Turn click-through on or off", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some("Quit AI Desktop Copilot"))?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id("main").tooltip("AI Desktop Copilot").menu(&menu).on_menu_event(|app, event| {
        match event.id().as_ref() {
            SHOW => show_main_window(app),
            NEW_CONVERSATION => {
                show_main_window(app);
                let _ = ShortcutTriggered { action: ShortcutAction::NewConversation }.emit(app);
            }
            CLICK_THROUGH => toggle_setting(app, |s| &mut s.click_through),
            _ => {}
        }
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
