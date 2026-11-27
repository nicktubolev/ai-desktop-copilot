//! Offline transcription with the whisper.cpp CLI and an explicitly downloaded model.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;

use crate::error::{AppError, AppResult};

const WHISPER_CANDIDATES: &[&str] = &["/opt/homebrew/bin/whisper-cli", "/usr/local/bin/whisper-cli"];

pub const MODEL_FILE: &str = "ggml-base.bin";
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
const MODEL_SIZE: u64 = 147_951_465;
const MODEL_SHA256: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum TranscriptionLanguage {
    Auto,
    En,
    Uk,
    Pl,
}

impl TranscriptionLanguage {
    pub const ALL: [Self; 4] = [Self::Auto, Self::En, Self::Uk, Self::Pl];

    fn whisper_code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::En => "en",
            Self::Uk => "uk",
            Self::Pl => "pl",
        }
    }
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SpeechStatus {
    pub whisper_installed: bool,
    pub model_installed: bool,
    pub model_download_bytes: u64,
}

fn whisper_binary() -> Option<&'static Path> {
    WHISPER_CANDIDATES.iter().map(Path::new).find(|path| path.exists())
}

pub fn status(models_dir: &Path) -> SpeechStatus {
    SpeechStatus {
        whisper_installed: whisper_binary().is_some(),
        model_installed: models_dir.join(MODEL_FILE).exists(),
        model_download_bytes: MODEL_SIZE,
    }
}

/// Downloads the model to a temporary file and keeps it only if size and SHA-256 match.
pub async fn download_model(models_dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(models_dir).map_err(|e| AppError::Speech(e.to_string()))?;
    let partial = models_dir.join(format!("{MODEL_FILE}.partial"));
    let downloaded = Command::new("/usr/bin/curl")
        .args(["--fail", "--location", "--silent", "--show-error", "--retry", "3", "--continue-at", "-", "--output"])
        .arg(&partial)
        .arg(MODEL_URL)
        .status()
        .await
        .map_err(|e| AppError::Speech(e.to_string()))?;
    if !downloaded.success() {
        return Err(AppError::Speech("model download failed; try again".into()));
    }
    let verified = tokio::task::spawn_blocking({
        let partial = partial.clone();
        move || verify(&partial)
    })
    .await
    .map_err(|e| AppError::Speech(e.to_string()))?;
    if !verified {
        let _ = std::fs::remove_file(&partial);
        return Err(AppError::Speech("downloaded model failed its checksum and was deleted".into()));
    }
    std::fs::rename(&partial, models_dir.join(MODEL_FILE)).map_err(|e| AppError::Speech(e.to_string()))
}

fn verify(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else { return false };
    if bytes.len() as u64 != MODEL_SIZE {
        return false;
    }
    let digest = Sha256::digest(&bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect::<String>() == MODEL_SHA256
}

pub async fn transcribe(models_dir: &Path, wav: &PathBuf, language: TranscriptionLanguage) -> AppResult<String> {
    let binary = whisper_binary().ok_or_else(|| AppError::Speech("whisper.cpp is not installed (brew install whisper-cpp)".into()))?;
    let model = models_dir.join(MODEL_FILE);
    if !model.exists() {
        return Err(AppError::Speech("download the speech model in Settings first".into()));
    }
    let output = Command::new(binary)
        .arg("-m")
        .arg(&model)
        .args(["-l", language.whisper_code(), "-nt", "-np", "-f"])
        .arg(wav)
        .output()
        .await
        .map_err(|e| AppError::Speech(e.to_string()))?;
    if !output.status.success() {
        return Err(AppError::Speech("transcription failed".into()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_model_fails_verification() {
        let path = std::env::temp_dir().join(format!("partial-{}.bin", uuid::Uuid::now_v7()));
        std::fs::write(&path, b"not a model").unwrap();
        assert!(!verify(&path));
        std::fs::remove_file(path).ok();
    }

    /// Uses the Phase 0 fixtures and model: `cargo test -- --ignored transcribes`.
    #[tokio::test]
    #[ignore = "needs whisper-cli and probes/whisper/models/ggml-base.bin"]
    async fn transcribes_ukrainian_fixture_offline() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../probes/whisper");
        let text = transcribe(&root.join("models"), &root.join("fixtures/uk.wav"), TranscriptionLanguage::Auto).await.unwrap();
        assert!(text.contains("Синя Гавань"), "got {text:?}");
    }
}
