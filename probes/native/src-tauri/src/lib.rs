// Phase 0.4 throwaway probe. Runs a fixed scenario at startup, writes results JSON, then exits.
use std::{path::PathBuf, process::Command, thread, time::Duration};

use serde_json::{json, Value};
use tauri::Manager;
use swift_rs::{swift, Bool, Int, SRString};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

swift!(fn permission_status() -> SRString);
swift!(fn request_screen_access() -> Bool);
swift!(fn capture_display(path: &SRString, exclude_self: Bool) -> SRString);
swift!(fn record_system_audio(path: &SRString, seconds: Int) -> SRString);
swift!(fn record_microphone(path: &SRString, seconds: Int) -> SRString);

fn parse(raw: SRString) -> Value {
    serde_json::from_str(raw.as_str()).unwrap_or_else(|e| json!({ "parseError": e.to_string() }))
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(std::env::var("PROBE_OUT").expect("PROBE_OUT must point to an output directory"));
    std::fs::create_dir_all(&dir).expect("create PROBE_OUT");
    dir
}

fn path_arg(dir: &PathBuf, name: &str) -> SRString {
    SRString::from(dir.join(name).to_string_lossy().as_ref())
}

fn scenario(dir: PathBuf, shortcuts: Value) -> Value {
    let mut results = json!({ "shortcuts": shortcuts, "permissionsBefore": parse(unsafe { permission_status() }) });

    if std::env::var("PROBE_SCREEN").is_ok() {
        results["screenRequest"] = json!(unsafe { request_screen_access() });
        results["screenshotExcludingSelf"] = parse(unsafe { capture_display(&path_arg(&dir, "excl.png"), true.into()) });
        results["screenshotIncludingSelf"] = parse(unsafe { capture_display(&path_arg(&dir, "incl.png"), false.into()) });
    }

    if let Ok(fixture) = std::env::var("PROBE_SYSTEM_AUDIO_FIXTURE") {
        let player = thread::spawn(move || {
            thread::sleep(Duration::from_millis(1500));
            Command::new("afplay").arg(fixture).status().map(|s| s.success()).unwrap_or(false)
        });
        results["systemAudio"] = parse(unsafe { record_system_audio(&path_arg(&dir, "system.caf"), 9) });
        results["fixturePlayed"] = json!(player.join().unwrap_or(false));
    }

    if std::env::var("PROBE_MIC").is_ok() {
        results["microphone"] = parse(unsafe { record_microphone(&path_arg(&dir, "mic.caf"), 4) });
    }

    results["permissionsAfter"] = parse(unsafe { permission_status() });
    results
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|_, shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                println!("shortcut pressed: {shortcut:?}");
            }
        }).build())
        .setup(|app| {
            let shortcuts = app.global_shortcut();
            let mut registered = serde_json::Map::new();
            for accelerator in ["CommandOrControl+Shift+S", "CommandOrControl+Shift+Space", "CommandOrControl+Space"] {
                let outcome = match shortcuts.register(accelerator) {
                    Ok(()) => json!("ok"),
                    Err(e) => json!(e.to_string()),
                };
                registered.insert(accelerator.into(), outcome);
            }
            let duplicate = shortcuts.register("CommandOrControl+Shift+S").map_err(|e| e.to_string());
            registered.insert("duplicateRegistration".into(), json!(format!("{duplicate:?}")));

            let window = app.get_webview_window("main").expect("main window");
            if std::env::var("PROBE_PROTECT").is_ok() {
                window.set_content_protected(true)?;
            }
            if std::env::var("PROBE_NO_WINDOW").is_ok() {
                window.hide()?;
            }
            if let Ok(seconds) = std::env::var("PROBE_HOLD_SECONDS") {
                let handle = app.handle().clone();
                let seconds: u64 = seconds.parse().unwrap_or(15);
                thread::spawn(move || {
                    thread::sleep(Duration::from_secs(seconds));
                    handle.exit(0);
                });
                return Ok(());
            }

            let handle = app.handle().clone();
            let dir = out_dir();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(2));
                let results = scenario(dir.clone(), Value::Object(registered));
                std::fs::write(dir.join("results.json"), serde_json::to_string_pretty(&results).unwrap()).ok();
                handle.exit(0);
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
