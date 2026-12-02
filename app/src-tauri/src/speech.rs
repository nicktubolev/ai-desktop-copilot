//! Offline transcription with the whisper.cpp CLI and an explicitly downloaded model.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;

use crate::error::{AppError, AppResult};

const WHISPER_CANDIDATES: &[&str] = &["/opt/homebrew/bin/whisper-cli", "/usr/local/bin/whisper-cli"];

/// Longest vocabulary hint passed to whisper; its prompt window is small and longer hints crowd out context.
pub const MAX_VOCABULARY_CHARS: usize = 400;

/// Whisper model, each downloaded explicitly and checked against its published size and SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SpeechModel {
    Tiny,
    Base,
    Small,
    Medium,
    LargeTurbo,
}

impl SpeechModel {
    pub const ALL: [Self; 5] = [Self::Tiny, Self::Base, Self::Small, Self::Medium, Self::LargeTurbo];

    fn file(self) -> &'static str {
        match self {
            Self::Tiny => "ggml-tiny.bin",
            Self::Base => "ggml-base.bin",
            Self::Small => "ggml-small.bin",
            Self::Medium => "ggml-medium.bin",
            Self::LargeTurbo => "ggml-large-v3-turbo-q8_0.bin",
        }
    }

    fn size(self) -> u64 {
        match self {
            Self::Tiny => 77_691_713,
            Self::Base => 147_951_465,
            Self::Small => 487_601_967,
            Self::Medium => 1_533_763_059,
            Self::LargeTurbo => 874_188_075,
        }
    }

    fn sha256(self) -> &'static str {
        match self {
            Self::Tiny => "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
            Self::Base => "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
            Self::Small => "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
            Self::Medium => "6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208",
            Self::LargeTurbo => "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1",
        }
    }

    fn url(self) -> String {
        format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}", self.file())
    }
}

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

pub fn status(models_dir: &Path, model: SpeechModel) -> SpeechStatus {
    SpeechStatus {
        whisper_installed: whisper_binary().is_some(),
        model_installed: models_dir.join(model.file()).exists(),
        model_download_bytes: model.size(),
    }
}

/// Downloads the model to a temporary file and keeps it only if size and SHA-256 match.
pub async fn download_model(models_dir: &Path, model: SpeechModel) -> AppResult<()> {
    std::fs::create_dir_all(models_dir).map_err(|e| AppError::Speech(e.to_string()))?;
    let partial = models_dir.join(format!("{}.partial", model.file()));
    let downloaded = Command::new("/usr/bin/curl")
        .args(["--fail", "--location", "--silent", "--show-error", "--retry", "3", "--continue-at", "-", "--output"])
        .arg(&partial)
        .arg(model.url())
        .status()
        .await
        .map_err(|e| AppError::Speech(e.to_string()))?;
    if !downloaded.success() {
        return Err(AppError::Speech("model download failed; try again".into()));
    }
    let verified = tokio::task::spawn_blocking({
        let partial = partial.clone();
        move || verify(&partial, model)
    })
    .await
    .map_err(|e| AppError::Speech(e.to_string()))?;
    if !verified {
        let _ = std::fs::remove_file(&partial);
        return Err(AppError::Speech("downloaded model failed its checksum and was deleted".into()));
    }
    std::fs::rename(&partial, models_dir.join(model.file())).map_err(|e| AppError::Speech(e.to_string()))
}

/// Streams the file through SHA-256; the medium model is too large to read into memory.
fn verify(path: &Path, model: SpeechModel) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    if file.metadata().map(|m| m.len()).ok() != Some(model.size()) {
        return false;
    }
    let mut hasher = Sha256::new();
    if std::io::copy(&mut file, &mut hasher).is_err() {
        return false;
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>() == model.sha256()
}

/// `vocabulary` (names and terms likely to be said) is passed as whisper's initial prompt.
pub async fn transcribe(
    models_dir: &Path,
    model: SpeechModel,
    wav: &PathBuf,
    language: TranscriptionLanguage,
    vocabulary: &str,
) -> AppResult<String> {
    let binary = whisper_binary().ok_or_else(|| AppError::Speech("whisper.cpp is not installed (brew install whisper-cpp)".into()))?;
    let model_path = models_dir.join(model.file());
    if !model_path.exists() {
        return Err(AppError::Speech("download the selected speech model in Settings first".into()));
    }
    let mut command = Command::new(binary);
    command.arg("-m").arg(&model_path).args(["-l", language.whisper_code(), "-nt", "-np"]);
    let vocabulary: String = vocabulary.trim().chars().take(MAX_VOCABULARY_CHARS).collect();
    if !vocabulary.is_empty() {
        command.arg("--prompt").arg(vocabulary);
    }
    let output = command
        .arg("-f")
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
        assert!(!verify(&path, SpeechModel::Base));
        std::fs::remove_file(path).ok();
    }

    /// Uses the Phase 0 fixtures and model: `cargo test -- --ignored transcribes`.
    #[tokio::test]
    #[ignore = "needs whisper-cli and probes/whisper/models/ggml-base.bin"]
    async fn transcribes_ukrainian_fixture_offline() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../probes/whisper");
        let text = transcribe(&root.join("models"), SpeechModel::Base, &root.join("fixtures/uk.wav"), TranscriptionLanguage::Auto, "Kyiv").await.unwrap();
        assert!(text.contains("Синя Гавань"), "got {text:?}");
    }
}
