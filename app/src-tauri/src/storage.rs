//! App-owned files on disk. Only files inside the app's own folders are ever deleted.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Manager, State};

use crate::{
    error::{AppError, AppResult},
    store::{now_ms, Store},
    turns::Turns,
};

/// Unsent drafts older than this are treated as abandoned.
const DRAFT_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;

pub fn attachments_dir(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app.path().app_data_dir().map_err(|e| AppError::InvalidInput(e.to_string()))?.join("attachments");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::InvalidInput(format!("attachments folder: {e}")))?;
    Ok(dir)
}

/// Deletes each file that resolves inside `dir`; anything else is left alone.
pub fn remove_owned(dir: &Path, paths: &[String]) {
    let Ok(dir) = dir.canonicalize() else { return };
    for path in paths {
        let owned = Path::new(path).canonicalize().is_ok_and(|resolved| resolved.starts_with(&dir));
        if owned {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Drops abandoned drafts, then deletes files in `dir` that no attachment references.
pub async fn sweep(store: &Store, dir: &Path) -> AppResult<()> {
    let stale = store.discard_stale_drafts(now_ms() - DRAFT_LIFETIME_MS).await?;
    remove_owned(dir, &stale);
    let referenced: HashSet<PathBuf> = store.attachment_paths().await?.iter().filter_map(|p| Path::new(p).canonicalize().ok()).collect();
    let Ok(entries) = std::fs::read_dir(dir) else { return Ok(()) };
    let orphans: Vec<String> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.canonicalize().is_ok_and(|resolved| !referenced.contains(&resolved)))
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    remove_owned(dir, &orphans);
    Ok(())
}

/// Deletes the local copy only; the provider keeps its own session history.
#[tauri::command]
#[specta::specta]
pub async fn delete_conversation(app: AppHandle, turns: State<'_, Turns>, conversation_id: String) -> AppResult<()> {
    let paths = turns.delete_conversation(&conversation_id).await?;
    remove_owned(&attachments_dir(&app)?, &paths);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn discard_attachment(app: AppHandle, turns: State<'_, Turns>, attachment_id: String) -> AppResult<()> {
    let path = turns.store().discard_draft(&attachment_id).await?;
    remove_owned(&attachments_dir(&app)?, &[path]);
    Ok(())
}
