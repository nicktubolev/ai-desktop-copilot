//! Codex App Server adapter. Protocol details stay in this module; see PROGRESS.md Phase 0.1/0.2 for the evidence.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

use serde_json::{json, Map, Value};
use tokio::{
    io::BufReader,
    process::{Child, Command},
    sync::{broadcast::error::RecvError, Mutex},
};
use tokio_util::sync::CancellationToken;

use super::{
    rpc::{self, RpcClient, RpcError},
    ProviderError, ProviderOutcome, ProviderTurn, TurnInput,
};
use crate::model::{ProviderModel, ProviderSession};

/// Lockdown flags were verified against these release lines only; other versions are refused until re-probed.
const VERIFIED_VERSION_PREFIXES: &[&str] = &["codex-cli 0.169.", "codex-cli 0.171."];

const DISABLED_FEATURES: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "hooks",
    "computer_use",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "in_app_browser",
    "goals",
    "skill_search",
    "tool_suggest",
    "sleep_tool",
    "code_mode_host",
    "code_mode_host_grpc",
    "in_app_local_automation",
    "multi_agent",
    "multi_agent_v2",
    "image_generation",
    "view_image",
];

const BINARY_CANDIDATES: &[&str] = &["/opt/homebrew/bin/codex", "/usr/local/bin/codex"];

const DEVELOPER_INSTRUCTIONS: &str =
    "You are a desktop Q&A assistant. Answer concisely from the conversation and attached content. You have no tools.";

/// Item types a locked-down turn may produce; anything else means a tool ran.
const ALLOWED_ITEM_TYPES: &[&str] = &["userMessage", "agentMessage", "reasoning"];

/// Notifications that only appear when a tool surface is active.
const LOCKDOWN_VIOLATIONS: &[&str] = &["mcpServer/startupStatus/updated", "hook/started"];

pub struct Connection {
    rpc: RpcClient,
    mcp_overrides: Value,
    workspace: PathBuf,
    loaded_threads: Mutex<HashSet<String>>,
    _child: Option<Child>,
}

impl Connection {
    /// Runs the initialize handshake and collects what the lockdown needs. `child` is kept alive with the connection.
    pub async fn handshake(rpc: RpcClient, workspace: PathBuf, child: Option<Child>) -> Result<Self, ProviderError> {
        let client_info = json!({
            "clientInfo": { "name": "ai_desktop_copilot", "title": "AI Desktop Copilot", "version": env!("CARGO_PKG_VERSION") }
        });
        rpc.request("initialize", client_info).await.map_err(startup_error)?;
        rpc.notify("initialized").await;

        let account = rpc.request("account/read", json!({})).await.map_err(startup_error)?;
        if account.get("account").is_none_or(Value::is_null) {
            return Err(ProviderError::Failed("Codex is signed out. Run `codex login` in a terminal, then retry.".into()));
        }

        let config = rpc.request("config/read", json!({})).await.map_err(startup_error)?;
        let mcp_overrides: Map<String, Value> = config
            .pointer("/config/mcp_servers")
            .and_then(Value::as_object)
            .map(|servers| servers.keys().map(|name| (format!("mcp_servers.{name}.enabled"), Value::Bool(false))).collect())
            .unwrap_or_default();

        Ok(Self { rpc, mcp_overrides: Value::Object(mcp_overrides), workspace, loaded_threads: Mutex::default(), _child: child })
    }

    fn thread_params(&self, model: Option<&str>) -> Value {
        json!({
            "model": model,
            "cwd": self.workspace,
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "developerInstructions": DEVELOPER_INSTRUCTIONS,
            "config": self.mcp_overrides,
        })
    }

    pub async fn ensure_thread(&self, existing: Option<&str>, model: Option<&str>) -> Result<String, ProviderError> {
        let mut params = self.thread_params(model);
        let thread_id = match existing {
            Some(id) if self.loaded_threads.lock().await.contains(id) => return Ok(id.to_owned()),
            Some(id) => {
                params["threadId"] = json!(id);
                params["excludeTurns"] = json!(true);
                self.rpc.request("thread/resume", params).await.map_err(startup_error)?;
                id.to_owned()
            }
            None => {
                let started = self.rpc.request("thread/start", params).await.map_err(startup_error)?;
                started
                    .pointer("/thread/id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| ProviderError::Failed("thread/start returned no thread id".into()))?
                    .to_owned()
            }
        };
        self.loaded_threads.lock().await.insert(thread_id.clone());
        Ok(thread_id)
    }

    pub async fn run_turn(
        &self,
        thread_id: &str,
        input: TurnInput<'_>,
        mut on_delta: impl FnMut(&str),
        cancel: &CancellationToken,
    ) -> Result<ProviderOutcome, ProviderError> {
        let mut events = self.rpc.subscribe();
        let mut items = vec![json!({ "type": "text", "text": input.prompt })];
        items.extend(input.images.iter().map(|path| json!({ "type": "localImage", "path": path })));
        let params = json!({
            "threadId": thread_id,
            "input": items,
            "clientUserMessageId": input.client_message_id,
            "model": input.model,
            "effort": input.effort.as_str(),
        });
        let turn_id = match self.rpc.request("turn/start", params).await {
            Ok(started) => started.pointer("/turn/id").and_then(Value::as_str).unwrap_or_default().to_owned(),
            Err(RpcError::Closed) => return Err(ProviderError::DeliveryUnknown("Codex exited while the message was being sent".into())),
            Err(RpcError::Server(message)) => return Err(ProviderError::Failed(message)),
        };
        if turn_id.is_empty() {
            // Codex accepted the message, so it must not be resent, but without a turn ID its completion is unknowable.
            return Err(ProviderError::DeliveryUnknown("Codex accepted the message without a turn ID".into()));
        }

        let mut interrupted = false;
        loop {
            let notification = tokio::select! {
                () = cancel.cancelled(), if !interrupted => {
                    interrupted = true;
                    self.interrupt(thread_id, &turn_id).await;
                    continue;
                }
                received = events.recv() => match received {
                    Ok(notification) => notification,
                    Err(RecvError::Lagged(_)) => return Err(ProviderError::Failed("missed Codex events; the reply may be incomplete".into())),
                    Err(RecvError::Closed) => return Err(ProviderError::Failed("Codex connection closed during the turn".into())),
                },
            };
            if notification.method == rpc::CLOSED {
                return Err(ProviderError::Failed("Codex exited during the turn".into()));
            }
            let params = &notification.params;
            if params.get("threadId").and_then(Value::as_str) != Some(thread_id) {
                continue;
            }
            if let Some(violation) = lockdown_violation(&notification.method, params) {
                self.interrupt(thread_id, &turn_id).await;
                return Err(ProviderError::Failed(format!("Stopped: Codex tried to use a disabled capability ({violation})")));
            }
            match notification.method.as_str() {
                "item/agentMessage/delta" => {
                    let other_turn = params.get("turnId").and_then(Value::as_str).is_some_and(|id| id != turn_id);
                    if other_turn {
                        continue;
                    }
                    if let Some(delta) = params.get("delta").and_then(Value::as_str) {
                        on_delta(delta);
                    }
                }
                "turn/completed" if params.pointer("/turn/id").and_then(Value::as_str) == Some(turn_id.as_str()) => {
                    return match params.pointer("/turn/status").and_then(Value::as_str) {
                        Some("completed") => Ok(ProviderOutcome::Completed),
                        Some("interrupted") => Ok(ProviderOutcome::Canceled),
                        _ => Err(ProviderError::Failed(
                            params.pointer("/turn/error/message").and_then(Value::as_str).unwrap_or("Codex turn failed").to_owned(),
                        )),
                    };
                }
                _ => {}
            }
        }
    }

    /// Sessions from the user's own Codex clients; the app's own threads are already in its history.
    /// Reads the thread's persisted turns, including ones sent from other Codex clients.
    pub async fn read_turns(&self, thread_id: &str) -> Result<Vec<ProviderTurn>, ProviderError> {
        let read = self.rpc.request("thread/read", json!({ "threadId": thread_id, "includeTurns": true })).await.map_err(startup_error)?;
        Ok(parse_turns(&read["thread"]))
    }

    pub async fn list_threads(&self) -> Result<Vec<ProviderSession>, ProviderError> {
        let listed = self.rpc.request("thread/list", json!({ "limit": 50 })).await.map_err(startup_error)?;
        let threads = listed.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
        let own_cwd = self.workspace.to_string_lossy();
        Ok(threads
            .iter()
            .filter(|thread| thread.get("cwd").and_then(Value::as_str) != Some(own_cwd.as_ref()))
            .filter_map(|thread| {
                let text = |key: &str| thread.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
                Some(ProviderSession {
                    id: text("id")?.to_owned(),
                    title: text("name").or_else(|| text("preview")).unwrap_or("Untitled session").chars().take(80).collect(),
                    cwd: text("cwd").unwrap_or_default().to_owned(),
                    updated_at: thread.get("updatedAt").and_then(Value::as_i64).unwrap_or_default() * 1000,
                })
            })
            .collect())
    }

    pub async fn list_models(&self) -> Result<Vec<ProviderModel>, ProviderError> {
        let listed = self.rpc.request("model/list", json!({})).await.map_err(startup_error)?;
        let models = listed.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(models
            .iter()
            .filter(|model| !model.get("hidden").and_then(Value::as_bool).unwrap_or(false))
            .filter_map(|model| {
                let id = model.get("id").and_then(Value::as_str)?.to_owned();
                Some(ProviderModel {
                    display_name: model.get("displayName").and_then(Value::as_str).unwrap_or(&id).to_owned(),
                    is_default: model.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                    accepts_images: model
                        .get("inputModalities")
                        .and_then(Value::as_array)
                        .is_some_and(|modalities| modalities.iter().any(|m| m == "image")),
                    id,
                })
            })
            .collect())
    }

    /// Refuses before sending when the chosen (or default) model cannot read images.
    pub async fn ensure_accepts_images(&self, model: Option<&str>) -> Result<(), ProviderError> {
        let models = self.list_models().await?;
        let chosen = match model {
            Some(id) => models.iter().find(|m| m.id == id),
            None => models.iter().find(|m| m.is_default),
        };
        match chosen {
            Some(m) if m.accepts_images => Ok(()),
            Some(m) => Err(ProviderError::Failed(format!("{} does not accept images; nothing was sent", m.display_name))),
            None => Err(ProviderError::Failed("could not confirm the model accepts images; nothing was sent".into())),
        }
    }

    async fn interrupt(&self, thread_id: &str, turn_id: &str) {
        // Best effort: if this fails, turn/completed or the closed connection still ends the loop.
        let _ = self.rpc.request("turn/interrupt", json!({ "threadId": thread_id, "turnId": turn_id })).await;
    }

    pub fn is_open(&self) -> bool {
        self.rpc.is_open()
    }
}

fn parse_turns(thread: &Value) -> Vec<ProviderTurn> {
    let turns = thread["turns"].as_array().map(Vec::as_slice).unwrap_or_default();
    turns
        .iter()
        .filter_map(|turn| {
            let items = turn["items"].as_array().map(Vec::as_slice).unwrap_or_default();
            let user = items.iter().find(|item| item["type"] == "userMessage")?;
            let inputs = user["content"].as_array().map(Vec::as_slice).unwrap_or_default();
            let user_text: Vec<&str> = inputs
                .iter()
                .map(|input| match input["type"].as_str() {
                    Some("text") => input["text"].as_str().unwrap_or_default(),
                    Some("image" | "localImage") => "[image]",
                    _ => "[attachment]",
                })
                .collect();
            let replies: Vec<&str> =
                items.iter().filter(|item| item["type"] == "agentMessage").filter_map(|item| item["text"].as_str()).collect();
            Some(ProviderTurn {
                id: turn["id"].as_str()?.to_owned(),
                client_id: user["clientId"].as_str().map(str::to_owned),
                user_text: user_text.join("\n"),
                reply: replies.join("\n\n"),
                running: turn["status"] == "inProgress",
                finished: turn["status"] == "completed",
                started_at_ms: turn["startedAt"].as_i64().unwrap_or_default() * 1000,
            })
        })
        .collect()
}

fn lockdown_violation(method: &str, params: &Value) -> Option<String> {
    if LOCKDOWN_VIOLATIONS.contains(&method) {
        return Some(method.to_owned());
    }
    if method == "item/started" {
        let item_type = params.pointer("/item/type").and_then(Value::as_str).unwrap_or("unknown");
        if !ALLOWED_ITEM_TYPES.contains(&item_type) {
            return Some(format!("item {item_type}"));
        }
    }
    None
}

fn startup_error(error: RpcError) -> ProviderError {
    match error {
        RpcError::Server(message) => ProviderError::Failed(message),
        RpcError::Closed => ProviderError::Failed("Codex exited during startup".into()),
    }
}

fn find_binary() -> Option<&'static Path> {
    BINARY_CANDIDATES.iter().map(Path::new).find(|path| path.exists())
}

/// Starts a locked-down `codex app-server` after checking the installed version.
pub async fn connect(workspace: PathBuf) -> Result<Connection, ProviderError> {
    let binary = find_binary().ok_or_else(|| ProviderError::Failed("Codex CLI not found. Install it, then retry.".into()))?;
    let version = Command::new(binary)
        .arg("--version")
        .output()
        .await
        .map_err(|e| ProviderError::Failed(format!("could not run Codex: {e}")))?;
    let version = String::from_utf8_lossy(&version.stdout).trim().to_owned();
    if !VERIFIED_VERSION_PREFIXES.iter().any(|prefix| version.starts_with(prefix)) {
        return Err(ProviderError::Failed(format!(
            "Codex version `{version}` is not verified for this app's tool lockdown"
        )));
    }

    std::fs::create_dir_all(&workspace).map_err(|e| ProviderError::Failed(format!("workspace: {e}")))?;
    let mut command = Command::new(binary);
    command.arg("app-server");
    for feature in DISABLED_FEATURES {
        command.args(["--disable", feature]);
    }
    command
        .args(["-c", "web_search=\"disabled\""])
        .current_dir(&workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|e| ProviderError::Failed(format!("could not start Codex: {e}")))?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(ProviderError::Failed("Codex stdio unavailable".into()));
    };
    Connection::handshake(RpcClient::new(BufReader::new(stdout), stdin), workspace, Some(child)).await
}

/// Keeps one app-server process and replaces it after it exits.
pub struct CodexProvider {
    workspace: PathBuf,
    connection: Mutex<Option<Arc<Connection>>>,
}

impl CodexProvider {
    pub fn new(workspace: PathBuf) -> Self {
        Self { workspace, connection: Mutex::default() }
    }

    pub async fn connection(&self) -> Result<Arc<Connection>, ProviderError> {
        let mut slot = self.connection.lock().await;
        if let Some(connection) = slot.as_ref().filter(|c| c.is_open()) {
            return Ok(connection.clone());
        }
        let connection = Arc::new(connect(self.workspace.clone()).await?);
        *slot = Some(connection.clone());
        Ok(connection)
    }
}

#[cfg(test)]
mod tests;
