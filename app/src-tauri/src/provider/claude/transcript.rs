//! Read-only access to Claude Code's own session transcripts (`~/.claude/projects/<encoded cwd>/<session>.jsonl`).
//! The format is undocumented, so every reader here tolerates unknown records and missing fields. The app never
//! writes these files.
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde_json::Value;

use crate::{model::ProviderSession, provider::ProviderTurn};

/// Lines read per file when listing sessions; enough for the folder, first prompt and title without reading
/// long histories in full.
const LIST_SCAN_LINES: usize = 400;
const TITLE_CHARS: usize = 80;

pub fn projects_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".claude/projects"))
}

pub fn transcript(projects: &Path, session_id: &str) -> Option<PathBuf> {
    std::fs::read_dir(projects).ok()?.flatten().map(|dir| dir.path().join(format!("{session_id}.jsonl"))).find(|path| path.is_file())
}

/// The text of a prompt the user typed; `None` for tool results, meta records, side chains and command wrappers.
fn prompt_text(record: &Value) -> Option<String> {
    let flagged = ["isMeta", "isSidechain", "isCompactSummary", "isVisibleInTranscriptOnly"].iter().any(|flag| record[*flag] == true);
    if record["type"] != "user" || flagged {
        return None;
    }
    let content = &record["message"]["content"];
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => {
            let parts: Vec<&str> = blocks
                .iter()
                .filter_map(|block| match block["type"].as_str() {
                    Some("text") => block["text"].as_str(),
                    Some("image") => Some("[image]"),
                    _ => None,
                })
                .collect();
            parts.join("\n")
        }
        _ => return None,
    };
    // Slash commands and system notes are stored as tagged text, not as something the user wrote.
    let typed = !text.trim().is_empty() && !text.trim_start().starts_with('<');
    typed.then_some(text)
}

fn timestamp_ms(record: &Value) -> i64 {
    record["timestamp"]
        .as_str()
        .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
        .map_or(0, |time| time.timestamp_millis())
}

fn assistant_text(record: &Value) -> Vec<&str> {
    let blocks = record["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect()
}

/// The session's turns: each typed prompt with the assistant text that followed it. The prompt's `uuid` is the
/// client ID, which for turns sent by this app is the local message ID.
pub fn parse_turns(transcript: &str) -> Vec<ProviderTurn> {
    let records: Vec<Value> = transcript.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    let mut turns: Vec<ProviderTurn> = Vec::new();
    let mut replies: Vec<String> = Vec::new();
    let mut finished = false;
    let close = |turns: &mut Vec<ProviderTurn>, replies: &mut Vec<String>, finished: bool| {
        if let Some(turn) = turns.last_mut() {
            turn.reply = replies.join("\n\n");
            turn.finished = finished;
        }
        replies.clear();
    };
    for record in &records {
        if let Some(text) = prompt_text(record) {
            close(&mut turns, &mut replies, finished);
            finished = false;
            let uuid = record["uuid"].as_str().unwrap_or_default().to_owned();
            turns.push(ProviderTurn {
                id: uuid.clone(),
                client_id: Some(uuid),
                user_text: text,
                reply: String::new(),
                running: false,
                finished: false,
                started_at_ms: timestamp_ms(record),
            });
            continue;
        }
        if record["type"] == "assistant" && record["isSidechain"] != true && !turns.is_empty() {
            let text = assistant_text(record).join("");
            if !text.is_empty() {
                replies.push(text);
            }
            finished = record["message"]["stop_reason"] == "end_turn";
        }
    }
    close(&mut turns, &mut replies, finished);
    turns
}

/// The folder the session ran in; Claude Code resumes a session only from that folder.
pub fn session_cwd(session_id: &str) -> Option<PathBuf> {
    let file = std::fs::File::open(transcript(&projects_dir()?, session_id)?).ok()?;
    BufReader::new(file)
        .lines()
        .take(LIST_SCAN_LINES)
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str::<Value>(&line).ok())
        .find_map(|record| record["cwd"].as_str().map(PathBuf::from))
}

/// Summarizes one transcript for the session picker; `None` when it has no typed prompt.
fn summarize(path: &Path) -> Option<ProviderSession> {
    let updated_at = path.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
    let file = std::fs::File::open(path).ok()?;
    let (mut cwd, mut prompt, mut title) = (None, None, None);
    let records = BufReader::new(file).lines().take(LIST_SCAN_LINES).map_while(Result::ok).filter_map(|line| serde_json::from_str::<Value>(&line).ok());
    for record in records {
        if cwd.is_none() {
            cwd = record["cwd"].as_str().map(str::to_owned);
        }
        if prompt.is_none() {
            prompt = prompt_text(&record);
        }
        if let Some(named) = record["customTitle"].as_str().or_else(|| record["aiTitle"].as_str()) {
            title = Some(named.to_owned());
        }
    }
    let prompt = prompt?;
    let label = title.unwrap_or(prompt).split_whitespace().collect::<Vec<_>>().join(" ");
    Some(ProviderSession {
        id: path.file_stem()?.to_string_lossy().into_owned(),
        title: label.chars().take(TITLE_CHARS).collect(),
        cwd: cwd.unwrap_or_default(),
        updated_at: i64::try_from(updated_at).unwrap_or(i64::MAX),
    })
}

/// The most recently used sessions, newest first, leaving out those the app itself ran in `own_workspace`.
pub fn list_sessions(projects: &Path, own_workspace: &Path, limit: usize) -> Vec<ProviderSession> {
    let own = own_workspace.to_string_lossy();
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(projects)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|dir| std::fs::read_dir(dir.path()).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.iter().filter_map(|(_, path)| summarize(path)).filter(|session| session.cwd != own).take(limit).collect()
}
