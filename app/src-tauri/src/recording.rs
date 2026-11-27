//! Records the microphone, system audio, or both mixed, then transcribes locally. Audio never leaves the Mac; only a transcript is sent.
use std::{path::PathBuf, sync::Mutex, time::Duration};

use serde::{Deserialize, Serialize};
use swift_rs::{swift, Int, SRString};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::{
    error::{AppError, AppResult},
    settings::Settings,
    speech,
    turns::Turns,
};

swift!(fn audio_start(source: Int, raw_path: &SRString) -> SRString);
swift!(fn audio_status() -> SRString);
swift!(fn audio_stop(wav_path: &SRString) -> SRString);
swift!(fn audio_discard());

/// Peak amplitude below which a recording counts as silence; whisper invents words for silent input.
const SILENCE_PEAK: f64 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum RecordingSource {
    /// Microphone and system audio mixed into one track.
    Both,
    System,
    Microphone,
}

impl RecordingSource {
    pub const ALL: [Self; 3] = [Self::Both, Self::System, Self::Microphone];

    fn swift_code(self) -> Int {
        match self {
            Self::System => 0,
            Self::Microphone => 1,
            Self::Both => 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "outcome")]
pub enum RecordingFinished {
    Transcript { conversation_id: String, text: String, source: RecordingSource, seconds: f64 },
    Silent { conversation_id: String },
    Canceled { conversation_id: String },
    Failed { conversation_id: String, message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct RecordingEvent {
    pub finished: RecordingFinished,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatus {
    pub phase: RecordingPhase,
    pub source: Option<RecordingSource>,
    pub conversation_id: Option<String>,
    pub seconds: f64,
    pub level: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum RecordingPhase {
    Idle,
    Recording,
    Transcribing,
}

struct Active {
    id: u64,
    conversation_id: String,
    source: RecordingSource,
    phase: RecordingPhase,
    /// False until the native recorder has started; starting can block on the microphone permission prompt.
    started: bool,
}

#[derive(Default)]
pub struct Recorder {
    active: Mutex<Option<Active>>,
    next_id: Mutex<u64>,
}

#[derive(Deserialize)]
struct SwiftResult {
    ok: bool,
    error: Option<String>,
    seconds: Option<f64>,
    peak: Option<f64>,
    level: Option<f64>,
}

fn call(raw: SRString) -> SwiftResult {
    serde_json::from_str(raw.as_str()).unwrap_or(SwiftResult { ok: false, error: Some("bridge".into()), seconds: None, peak: None, level: None })
}

fn audio_dir(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app.path().app_data_dir().map_err(|e| AppError::Speech(e.to_string()))?.join("audio");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Speech(e.to_string()))?;
    Ok(dir)
}

pub fn models_dir(app: &AppHandle) -> AppResult<PathBuf> {
    Ok(app.path().app_data_dir().map_err(|e| AppError::Speech(e.to_string()))?.join("models"))
}

fn start_error(code: Option<&str>) -> AppError {
    let message = match code {
        Some("microphonePermissionDenied") => {
            "Microphone permission is off. Turn it on in System Settings → Privacy & Security → Microphone."
        }
        Some("noMicrophone") => "No microphone is available.",
        Some("systemAudioUnavailable") => {
            "System audio could not be recorded. Check System Settings → Privacy & Security → Screen & System Audio Recording."
        }
        Some("alreadyRecording") => "A recording is already running.",
        _ => "Recording could not start.",
    };
    AppError::Speech(message.into())
}

#[tauri::command]
#[specta::specta]
pub async fn start_recording(
    app: AppHandle,
    recorder: State<'_, Recorder>,
    turns: State<'_, Turns>,
    conversation_id: String,
    source: RecordingSource,
) -> AppResult<()> {
    turns.store().conversation(&conversation_id).await?;
    let settings: Settings = turns.store().settings().await?;
    let raw = audio_dir(&app)?.join(uuid::Uuid::now_v7().to_string());
    let id = {
        let mut active = recorder.active.lock().expect("recorder poisoned");
        if active.is_some() {
            return Err(start_error(Some("alreadyRecording")));
        }
        let mut next = recorder.next_id.lock().expect("recorder poisoned");
        *next += 1;
        *active = Some(Active { id: *next, conversation_id, source, phase: RecordingPhase::Recording, started: false });
        *next
    };
    let path = raw.to_string_lossy().into_owned();
    let started = tauri::async_runtime::spawn_blocking(move || call(unsafe { audio_start(source.swift_code(), &SRString::from(path.as_str())) }))
        .await
        .map_err(|e| AppError::Speech(e.to_string()))?;
    {
        let mut active = recorder.active.lock().expect("recorder poisoned");
        let ours = active.as_mut().filter(|a| a.id == id);
        match (started.ok, ours) {
            (true, Some(current)) => current.started = true,
            // Canceled while starting: the cancel was already reported, so only the audio is dropped.
            (true, None) => {
                drop(active);
                unsafe { audio_discard() };
                return Ok(());
            }
            (false, ours) => {
                if ours.is_some() {
                    active.take();
                }
                return Err(start_error(started.error.as_deref()));
            }
        }
    }

    let cap = Duration::from_secs(u64::from(settings.recording_cap_seconds));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(cap).await;
        let still_running = app.state::<Recorder>().active.lock().expect("recorder poisoned").as_ref().is_some_and(|a| a.id == id && a.phase == RecordingPhase::Recording);
        if still_running {
            finish(app, settings).await;
        }
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn stop_recording(app: AppHandle, turns: State<'_, Turns>) -> AppResult<()> {
    let settings = turns.store().settings().await?;
    tauri::async_runtime::spawn(finish(app, settings));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn cancel_recording(app: AppHandle, recorder: State<'_, Recorder>) -> bool {
    let canceled = {
        let mut active = recorder.active.lock().expect("recorder poisoned");
        match active.as_ref() {
            Some(a) if a.phase == RecordingPhase::Recording => active.take(),
            _ => None,
        }
    };
    let Some(canceled) = canceled else { return false };
    // A recorder that has not started yet is discarded by `start_recording` when its start returns.
    if canceled.started {
        unsafe { audio_discard() };
    }
    let _ = RecordingEvent { finished: RecordingFinished::Canceled { conversation_id: canceled.conversation_id } }.emit(&app);
    true
}

#[tauri::command]
#[specta::specta]
pub fn recording_status(recorder: State<'_, Recorder>) -> RecordingStatus {
    let active = recorder.active.lock().expect("recorder poisoned");
    let Some(active) = active.as_ref() else {
        return RecordingStatus { phase: RecordingPhase::Idle, source: None, conversation_id: None, seconds: 0.0, level: 0.0 };
    };
    let live = call(unsafe { audio_status() });
    RecordingStatus {
        phase: active.phase,
        source: Some(active.source),
        conversation_id: Some(active.conversation_id.clone()),
        seconds: live.seconds.unwrap_or_default(),
        level: live.level.unwrap_or_default(),
    }
}

/// Stops, converts, gates silence, transcribes and deletes the audio; reports exactly one `RecordingEvent`.
async fn finish(app: AppHandle, settings: Settings) {
    let (conversation_id, source) = {
        let recorder = app.state::<Recorder>();
        let mut active = recorder.active.lock().expect("recorder poisoned");
        let Some(current) = active.as_mut().filter(|a| a.phase == RecordingPhase::Recording && a.started) else { return };
        current.phase = RecordingPhase::Transcribing;
        (current.conversation_id.clone(), current.source)
    };
    let finished = transcribe_recording(&app, &settings, conversation_id.clone(), source)
        .await
        .unwrap_or_else(|error| RecordingFinished::Failed { conversation_id, message: error.to_string() });
    app.state::<Recorder>().active.lock().expect("recorder poisoned").take();
    let _ = RecordingEvent { finished }.emit(&app);
}

async fn transcribe_recording(
    app: &AppHandle,
    settings: &Settings,
    conversation_id: String,
    source: RecordingSource,
) -> AppResult<RecordingFinished> {
    let wav = audio_dir(app)?.join(format!("{}.wav", uuid::Uuid::now_v7()));
    let path = wav.to_string_lossy().into_owned();
    let stopped = tauri::async_runtime::spawn_blocking(move || call(unsafe { audio_stop(&SRString::from(path.as_str())) }))
        .await
        .map_err(|e| AppError::Speech(e.to_string()))?;
    if !stopped.ok {
        let _ = std::fs::remove_file(&wav);
        return Err(AppError::Speech("the recording could not be converted".into()));
    }
    let seconds = stopped.seconds.unwrap_or_default();
    if stopped.peak.unwrap_or_default() < SILENCE_PEAK {
        let _ = std::fs::remove_file(&wav);
        return Ok(RecordingFinished::Silent { conversation_id });
    }
    let transcript = speech::transcribe(&models_dir(app)?, settings.speech_model, &wav, settings.transcription_language, &settings.transcription_vocabulary).await;
    let _ = std::fs::remove_file(&wav);
    let text = transcript?;
    if text.is_empty() {
        return Ok(RecordingFinished::Silent { conversation_id });
    }
    Ok(RecordingFinished::Transcript { conversation_id, text, source, seconds })
}

#[tauri::command]
#[specta::specta]
pub async fn speech_status(app: AppHandle, turns: State<'_, Turns>) -> AppResult<speech::SpeechStatus> {
    let model = turns.store().settings().await?.speech_model;
    Ok(speech::status(&models_dir(&app)?, model))
}

#[tauri::command]
#[specta::specta]
pub async fn download_speech_model(app: AppHandle, turns: State<'_, Turns>) -> AppResult<speech::SpeechStatus> {
    let model = turns.store().settings().await?.speech_model;
    let dir = models_dir(&app)?;
    speech::download_model(&dir, model).await?;
    Ok(speech::status(&dir, model))
}

/// Deletes audio left behind by a crash or forced quit.
pub fn clean_abandoned_audio(app: &AppHandle) {
    if let Ok(dir) = audio_dir(app) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}
