//! Claude Code adapter: one unmodified `claude -p` process per turn, signed in with the user's own login.
//! The app never reads or handles credentials. See PROGRESS.md Phase 0.3 for the evidence behind the flags.
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use base64::Engine;
use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
};
use tokio_util::sync::CancellationToken;

use super::{Delivery, ProviderError, ProviderOutcome, TurnInput};
use crate::model::ProviderModel;


/// Replaces Claude Code's default prompt, whose memory instructions otherwise make the model write fake tool calls.
const SYSTEM_PROMPT: &str = "You are a desktop Q&A assistant. Answer concisely from the conversation and attached content. You have no tools.";

/// Model aliases the CLI accepts; `None` keeps the user's configured default.
const MODEL_ALIASES: &[(&str, &str)] = &[("opus", "Claude Opus"), ("sonnet", "Claude Sonnet"), ("haiku", "Claude Haiku")];

pub struct ClaudeProvider {
    workspace: PathBuf,
    program: Option<PathBuf>,
}

impl ClaudeProvider {
    pub fn new(workspace: PathBuf) -> Self {
        Self { workspace, program: None }
    }

    #[cfg(test)]
    pub fn with_program(workspace: PathBuf, program: PathBuf) -> Self {
        Self { workspace, program: Some(program) }
    }

    fn program(&self) -> Result<PathBuf, ProviderError> {
        if let Some(program) = &self.program {
            return Ok(program.clone());
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let candidates = [home.join(".local/bin/claude"), "/opt/homebrew/bin/claude".into(), "/usr/local/bin/claude".into()];
        candidates
            .into_iter()
            .find(|path| path.exists())
            .ok_or_else(|| ProviderError::Failed("Claude Code CLI not found. Install it and sign in with `claude`, then retry.".into()))
    }

    pub fn models(&self) -> Vec<ProviderModel> {
        MODEL_ALIASES
            .iter()
            .map(|(id, name)| ProviderModel { id: (*id).into(), display_name: (*name).into(), is_default: false, accepts_images: true })
            .collect()
    }

    pub async fn run_turn(
        &self,
        session_id: &str,
        input: TurnInput<'_>,
        mut on_delta: impl FnMut(&str),
        cancel: &CancellationToken,
    ) -> Result<ProviderOutcome, ProviderError> {
        let message = user_message(&input)?;
        std::fs::create_dir_all(&self.workspace).map_err(|e| ProviderError::Failed(format!("workspace: {e}")))?;

        let mut command = Command::new(self.program()?);
        command
            .args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"])
            .args(["--tools", "", "--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands"])
            .args(["--permission-mode", "default", "--system-prompt", SYSTEM_PROMPT])
            .args([if input.new_session { "--session-id" } else { "--resume" }, session_id]);
        if let Some(model) = input.model {
            command.args(["--model", model]);
        }
        let mut child = command
            .current_dir(&self.workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| ProviderError::Failed(format!("could not start Claude Code: {e}")))?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(ProviderError::Failed("Claude Code stdio unavailable".into()));
        };
        let mut line = message.to_string();
        line.push('\n');
        stdin.write_all(line.as_bytes()).await.map_err(|e| ProviderError::Failed(format!("could not send the message: {e}")))?;

        let mut lines = BufReader::new(stdout).lines();
        let mut started = false;
        let mut interrupted = false;
        loop {
            let next = tokio::select! {
                () = cancel.cancelled(), if !interrupted => {
                    interrupted = true;
                    let request = json!({ "type": "control_request", "request_id": "copilot-interrupt", "request": { "subtype": "interrupt" } });
                    let _ = stdin.write_all(format!("{request}\n").as_bytes()).await;
                    continue;
                }
                next = lines.next_line() => next,
            };
            let Ok(Some(line)) = next else {
                // Output ended without a result: before `init` nothing reached Claude; after it the request may have.
                if !started {
                    return Err(ProviderError::Failed("Claude Code exited before starting; nothing was sent".into()));
                }
                if interrupted {
                    return Ok(ProviderOutcome::Canceled);
                }
                return Err(ProviderError::DeliveryUnknown("Claude Code exited during the turn".into()));
            };
            let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
            match (event["type"].as_str(), event["subtype"].as_str()) {
                (Some("system"), Some("init")) => {
                    if let Some(violation) = lockdown_violation(&event) {
                        return Err(ProviderError::Failed(format!("Stopped before sending: Claude Code reported {violation}")));
                    }
                    started = true;
                }
                (Some("stream_event"), _) => {
                    let delta = &event["event"]["delta"];
                    if event["event"]["type"] == "content_block_delta" && delta["type"] == "text_delta" {
                        if let Some(text) = delta["text"].as_str() {
                            on_delta(text);
                        }
                    }
                }
                (Some("assistant"), _) => {
                    let used_tool = event["message"]["content"].as_array().is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_use"));
                    if used_tool {
                        return Err(ProviderError::Failed("Stopped: Claude Code tried to use a tool".into()));
                    }
                }
                (Some("result"), subtype) => {
                    let _ = stdin.shutdown().await;
                    return match (event["is_error"].as_bool().unwrap_or(false), interrupted) {
                        (false, _) => Ok(ProviderOutcome::Completed),
                        (true, true) => Ok(ProviderOutcome::Canceled),
                        (true, false) => Err(ProviderError::Failed(
                            event["result"].as_str().or(subtype).unwrap_or("Claude Code turn failed").to_owned(),
                        )),
                    };
                }
                _ => {}
            }
        }
    }
}

/// Reads Claude Code's own transcript of `session_id` (never written by this app) to learn whether the message
/// sent with `client_message_id` as its `uuid` arrived. `None` when no transcript is found; the format is
/// undocumented, so this is best effort.
pub fn find_delivery(session_id: &str, client_message_id: &str) -> Option<Delivery> {
    let text = std::fs::read_to_string(transcript(&projects_dir()?, session_id)?).ok()?;
    Some(delivery_in_transcript(&text, client_message_id))
}

/// Whether Claude Code has created `session_id`. A session ID is chosen before the first turn, and a first turn that
/// fails before Claude starts leaves no transcript, so the next turn must create the session instead of resuming it.
pub fn session_started(session_id: &str) -> bool {
    projects_dir().is_some_and(|projects| transcript(&projects, session_id).is_some())
}

fn projects_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".claude/projects"))
}

fn transcript(projects: &Path, session_id: &str) -> Option<PathBuf> {
    std::fs::read_dir(projects).ok()?.flatten().map(|dir| dir.path().join(format!("{session_id}.jsonl"))).find(|path| path.is_file())
}

fn delivery_in_transcript(transcript: &str, client_message_id: &str) -> Delivery {
    let records: Vec<Value> = transcript.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    let Some(sent) = records.iter().position(|r| r["type"] == "user" && r["uuid"] == client_message_id) else {
        return Delivery::NotReceived;
    };
    // The reply runs until the next prompt; tool results are also `user` records but carry no text prompt.
    let is_prompt = |r: &Value| r["type"] == "user" && r["message"]["content"].as_array().is_some_and(|c| c.iter().any(|b| b["type"] == "text"));
    let turn = records[sent + 1..].iter().take_while(|r| !is_prompt(r));
    let replies: Vec<&Value> = turn.filter(|r| r["type"] == "assistant").collect();
    let text: Vec<&str> = replies
        .iter()
        .flat_map(|r| r["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default())
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect();
    let finished = replies.last().is_some_and(|r| r["message"]["stop_reason"] == "end_turn");
    Delivery::Received { reply: text.join(""), finished }
}

fn lockdown_violation(init: &Value) -> Option<String> {
    let non_empty = |key: &str| init[key].as_array().is_some_and(|items| !items.is_empty());
    if non_empty("tools") {
        return Some("enabled tools".into());
    }
    if non_empty("mcp_servers") {
        return Some("MCP servers".into());
    }
    None
}

fn user_message(input: &TurnInput<'_>) -> Result<Value, ProviderError> {
    let mut content = vec![json!({ "type": "text", "text": input.prompt })];
    for path in input.images {
        content.push(image_block(Path::new(path))?);
    }
    // The `uuid` is kept in Claude Code's transcript, which lets an unknown delivery be checked later.
    Ok(json!({ "type": "user", "uuid": input.client_message_id, "message": { "role": "user", "content": content } }))
}

fn image_block(path: &Path) -> Result<Value, ProviderError> {
    let bytes = std::fs::read(path).map_err(|e| ProviderError::Failed(format!("could not read the image: {e}")))?;
    let media_type = match path.extension().and_then(|e| e.to_str()) {
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "image/png",
    };
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data } }))
}

#[cfg(test)]
mod tests;
