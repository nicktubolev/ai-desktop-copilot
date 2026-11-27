use serde::Deserialize;
use swift_rs::{swift, SRString};
use tauri::{AppHandle, Manager, State};

use crate::{
    error::{AppError, AppResult},
    model::{Attachment, AttachmentKind},
    turns::Turns,
};

const SCREEN_PERMISSION_HELP: &str = "Screen Recording permission is off. Turn on AI Desktop Copilot in System Settings → Privacy & Security → Screen & System Audio Recording, then reopen the app. Nothing was sent.";

swift!(fn capture_display_png(path: &SRString) -> SRString);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CaptureResult {
    ok: bool,
    width: Option<i64>,
    height: Option<i64>,
    error: Option<String>,
    detail: Option<String>,
}

/// Captures the display under the pointer as an unsent draft attachment of `conversation_id`.
#[tauri::command]
#[specta::specta]
pub async fn capture_screen(app: AppHandle, turns: State<'_, Turns>, conversation_id: String) -> AppResult<Attachment> {
    // Pins the destination before capturing, so a deleted conversation fails here rather than after the capture.
    turns.store().conversation(&conversation_id).await?;
    let dir = app.path().app_data_dir().map_err(|e| AppError::Capture(e.to_string()))?.join("attachments");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Capture(e.to_string()))?;
    let path = dir.join(format!("{}.png", uuid::Uuid::now_v7()));
    let path_string = path.to_string_lossy().into_owned();

    let raw = tauri::async_runtime::spawn_blocking({
        let path = path_string.clone();
        move || unsafe { capture_display_png(&SRString::from(path.as_str())) }.to_string()
    })
    .await
    .map_err(|e| AppError::Capture(e.to_string()))?;
    let result: CaptureResult = serde_json::from_str(&raw).map_err(|e| AppError::Capture(e.to_string()))?;

    match (result.ok, result.width, result.height) {
        (true, Some(width), Some(height)) => {
            turns.store().add_attachment(&conversation_id, AttachmentKind::Screenshot, &path_string, width, height).await
        }
        _ => {
            let _ = std::fs::remove_file(&path);
            match result.error.as_deref() {
                Some("permissionDenied") => Err(AppError::ScreenPermissionDenied(SCREEN_PERMISSION_HELP.into())),
                other => Err(AppError::Capture(result.detail.or(other.map(str::to_owned)).unwrap_or_else(|| "unknown".into()))),
            }
        }
    }
}
