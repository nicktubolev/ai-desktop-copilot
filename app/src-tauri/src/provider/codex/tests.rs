//! Contract tests against a scripted fake app-server speaking the same line protocol.
use crate::provider::ResponseEffort;
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::Mutex,
};
use tokio_util::sync::CancellationToken;

use super::*;

const THREAD: &str = "thread-1";

fn input<'a>(model: Option<&'a str>, prompt: &'a str, client_message_id: &'a str) -> TurnInput<'a> {
    TurnInput { effort: ResponseEffort::Low, model, prompt, images: &[], client_message_id, new_session: false }
}
const TURN: &str = "turn-1";

/// What the fake server does after receiving `turn/start`.
#[derive(Clone, Copy)]
enum Script {
    StreamAndComplete,
    CloseBeforeAck,
    StartMcpServer,
    AskForApproval,
}

struct Fake {
    received: Arc<Mutex<Vec<Value>>>,
}

impl Fake {
    async fn methods(&self) -> Vec<String> {
        self.received.lock().await.iter().filter_map(|m| m["method"].as_str().map(str::to_owned)).collect()
    }

    async fn request(&self, method: &str) -> Value {
        self.received.lock().await.iter().find(|m| m["method"] == method).cloned().unwrap_or(Value::Null)
    }
}

fn spawn_fake(script: Script, signed_in: bool) -> (RpcClient, Fake) {
    let (client_side, server_side) = tokio::io::duplex(64 * 1024);
    let (client_read, client_write) = tokio::io::split(client_side);
    let (server_read, mut server_write) = tokio::io::split(server_side);
    let received = Arc::new(Mutex::new(Vec::new()));
    let log = received.clone();

    tokio::spawn(async move {
        let mut lines = BufReader::new(server_read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            log.lock().await.push(message.clone());
            let id = message["id"].clone();
            let method = message["method"].as_str().unwrap_or_default().to_owned();
            let account = if signed_in { json!({ "type": "chatgpt" }) } else { Value::Null };
            let event = |method: &str, params: Value| json!({ "method": method, "params": params });
            let replies: Vec<Value> = match method.as_str() {
                "initialize" => vec![json!({ "id": id, "result": {} })],
                "account/read" => vec![json!({ "id": id, "result": { "account": account } })],
                "config/read" => vec![json!({ "id": id, "result": { "config": { "mcp_servers": { "notes": {}, "db": {} } } } })],
                "thread/list" => vec![json!({ "id": id, "result": { "data": [
                    { "id": "cli-thread", "preview": "Fix the parser", "cwd": "/Users/me/repo", "updatedAt": 1_700_000_000 },
                    { "id": "app-thread", "preview": "Own thread", "cwd": "/tmp/workspace", "updatedAt": 1_700_000_100 },
                ] } })],
                "model/list" => vec![json!({ "id": id, "result": { "data": [
                    { "id": "m-default", "displayName": "Default", "isDefault": true, "hidden": false, "inputModalities": ["text", "image"] },
                    { "id": "m-text", "displayName": "Text only", "isDefault": false, "hidden": false, "inputModalities": ["text"] },
                    { "id": "m-hidden", "displayName": "Hidden", "isDefault": false, "hidden": true },
                ] } })],
                "thread/read" => vec![json!({ "id": id, "result": { "thread": { "id": THREAD, "turns": [
                    { "id": "t1", "status": "completed", "items": [
                        { "type": "userMessage", "id": "u1", "clientId": "delivered", "content": [{ "type": "text", "text": "Question one" }] },
                        { "type": "agentMessage", "id": "a1", "text": "First part." },
                        { "type": "agentMessage", "id": "a2", "text": "Second part." },
                    ] },
                    { "id": "t2", "status": "interrupted", "items": [
                        { "type": "userMessage", "id": "u2", "clientId": "cut-short", "content": [{ "type": "image", "url": "data:" }] },
                        { "type": "agentMessage", "id": "a3", "text": "Parti" },
                    ] },
                    { "id": "t3", "status": "inProgress", "items": [{ "type": "userMessage", "id": "u3", "clientId": "running", "content": [] }] },
                    { "id": "t4", "status": "completed", "startedAt": 1_700_000_200, "items": [
                        { "type": "userMessage", "id": "u4", "content": [{ "type": "text", "text": "Typed in the CLI" }] },
                        { "type": "agentMessage", "id": "a4", "text": "CLI answer" },
                    ] },
                ] } } })],
                "thread/start" | "thread/resume" => vec![json!({ "id": id, "result": { "thread": { "id": THREAD } } })],
                "turn/interrupt" => vec![
                    json!({ "id": id, "result": {} }),
                    event("turn/completed", json!({ "threadId": THREAD, "turn": { "id": TURN, "status": "interrupted" } })),
                ],
                "turn/start" => match script {
                    Script::CloseBeforeAck => return,
                    Script::StreamAndComplete => vec![
                        json!({ "id": id, "result": { "turn": { "id": TURN } } }),
                        event("item/agentMessage/delta", json!({ "threadId": "other", "turnId": "x", "delta": "ignored" })),
                        event("item/agentMessage/delta", json!({ "threadId": THREAD, "turnId": "earlier-turn", "delta": "stale" })),
                        event("item/agentMessage/delta", json!({ "threadId": THREAD, "turnId": TURN, "delta": "Hel" })),
                        event("item/agentMessage/delta", json!({ "threadId": THREAD, "turnId": TURN, "delta": "lo" })),
                        event("turn/completed", json!({ "threadId": THREAD, "turn": { "id": TURN, "status": "completed" } })),
                    ],
                    Script::StartMcpServer => vec![
                        json!({ "id": id, "result": { "turn": { "id": TURN } } }),
                        event("mcpServer/startupStatus/updated", json!({ "threadId": THREAD, "name": "notes", "status": "starting" })),
                    ],
                    Script::AskForApproval => vec![
                        json!({ "id": id, "result": { "turn": { "id": TURN } } }),
                        json!({ "id": 900, "method": "item/commandExecution/requestApproval", "params": { "threadId": THREAD } }),
                    ],
                },
                _ => vec![],
            };
            for reply in replies {
                let mut line = reply.to_string();
                line.push('\n');
                if server_write.write_all(line.as_bytes()).await.is_err() {
                    return;
                }
            }
        }
    });

    (RpcClient::new(BufReader::new(client_read), client_write), Fake { received })
}

async fn connected(script: Script) -> (Connection, Fake) {
    let (rpc, fake) = spawn_fake(script, true);
    let connection = Connection::handshake(rpc, PathBuf::from("/tmp/workspace"), None).await.unwrap();
    (connection, fake)
}

#[tokio::test]
async fn streams_only_this_threads_deltas_and_completes() {
    let (connection, fake) = connected(Script::StreamAndComplete).await;
    let thread = connection.ensure_thread(None, None).await.unwrap();
    let mut reply = String::new();
    let outcome = connection
        .run_turn(&thread, input(Some("model-x"), "hi", "message-7"), |delta| reply.push_str(delta), &CancellationToken::new())
        .await;

    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    assert_eq!(reply, "Hello");
    let turn = &fake.request("turn/start").await["params"];
    assert_eq!(turn["clientUserMessageId"], "message-7");
    assert_eq!(turn["model"], "model-x");
}

#[tokio::test]
async fn threads_start_locked_down_with_every_configured_mcp_server_disabled() {
    let (connection, fake) = connected(Script::StreamAndComplete).await;
    connection.ensure_thread(None, None).await.unwrap();

    let params = &fake.request("thread/start").await["params"];
    assert_eq!(params["sandbox"], "read-only");
    assert_eq!(params["approvalPolicy"], "never");
    assert_eq!(params["config"], json!({ "mcp_servers.notes.enabled": false, "mcp_servers.db.enabled": false }));
}

#[tokio::test]
async fn known_thread_is_resumed_once_per_connection() {
    let (connection, fake) = connected(Script::StreamAndComplete).await;
    connection.ensure_thread(Some(THREAD), None).await.unwrap();
    connection.ensure_thread(Some(THREAD), None).await.unwrap();

    let resumes = fake.methods().await.iter().filter(|m| *m == "thread/resume").count();
    assert_eq!(resumes, 1);
    assert_eq!(fake.request("thread/resume").await["params"]["threadId"], THREAD);
}

#[tokio::test]
async fn connection_lost_before_ack_is_delivery_unknown() {
    let (connection, _fake) = connected(Script::CloseBeforeAck).await;
    let outcome = connection.run_turn(THREAD, input(None, "hi", "m"), |_| {}, &CancellationToken::new()).await;
    assert!(matches!(outcome, Err(ProviderError::DeliveryUnknown(_))));
}

#[tokio::test]
async fn mcp_activity_interrupts_and_fails_the_turn() {
    let (connection, fake) = connected(Script::StartMcpServer).await;
    let outcome = connection.run_turn(THREAD, input(None, "hi", "m"), |_| {}, &CancellationToken::new()).await;

    assert!(matches!(outcome, Err(ProviderError::Failed(message)) if message.contains("disabled capability")));
    assert!(fake.methods().await.contains(&"turn/interrupt".to_owned()));
}

#[tokio::test]
async fn approval_requests_are_declined() {
    let (connection, fake) = connected(Script::AskForApproval).await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let outcome = connection.run_turn(THREAD, input(None, "hi", "m"), |_| {}, &cancel).await;

    assert_eq!(outcome, Ok(ProviderOutcome::Canceled));
    let replies = fake.received.lock().await.clone();
    let decline = replies.iter().find(|m| m["id"] == 900).expect("approval request was answered");
    assert!(decline.get("error").is_some());
}

#[tokio::test]
async fn signed_out_account_is_reported() {
    let (rpc, _fake) = spawn_fake(Script::StreamAndComplete, false);
    let error = Connection::handshake(rpc, PathBuf::from("/tmp/workspace"), None).await.err();
    assert!(matches!(error, Some(ProviderError::Failed(message)) if message.contains("signed out")));
}

/// Live smoke test against the installed Codex and the signed-in account: `cargo test -- --ignored live_codex`.
#[tokio::test]
#[ignore = "needs a signed-in Codex CLI and network"]
async fn live_codex_text_turn_and_resume() {
    let workspace = std::env::temp_dir().join("copilot-live-codex");
    let connection = connect(workspace.clone()).await.unwrap();
    let thread = connection.ensure_thread(None, None).await.unwrap();
    let outcome = connection
        .run_turn(&thread, input(None, "Remember the synthetic word QUARTZ-LYNX-12. Reply only OK.", "live-1"), |_| {}, &CancellationToken::new())
        .await;
    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    drop(connection);

    let resumed = connect(workspace).await.unwrap();
    resumed.ensure_thread(Some(&thread), None).await.unwrap();
    let mut reply = String::new();
    let outcome = resumed
        .run_turn(&thread, input(None, "What was the synthetic word? Reply with it only.", "live-2"), |d| reply.push_str(d), &CancellationToken::new())
        .await;
    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    assert!(reply.contains("QUARTZ-LYNX-12"), "reply was {reply:?}");
    let recorded = resumed.read_turns(&thread).await.unwrap();
    let delivered = recorded.iter().find(|turn| turn.client_id.as_deref() == Some("live-2")).expect("found by its client ID");
    assert!(delivered.finished && delivered.reply.contains("QUARTZ-LYNX-12"));
    println!("LIVE_THREAD_ID {thread}");
}

#[tokio::test]
async fn lists_external_sessions_and_visible_models() {
    let (connection, _fake) = connected(Script::StreamAndComplete).await;

    let sessions = connection.list_threads().await.unwrap();
    let ids: Vec<&str> = sessions.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["cli-thread"]);
    assert_eq!(sessions[0].updated_at, 1_700_000_000_000);

    let models = connection.list_models().await.unwrap();
    assert_eq!(models.len(), 2);
    assert!(models[0].is_default && models[0].accepts_images);
    assert!(!models[1].accepts_images);
}

#[tokio::test]
async fn images_are_refused_before_sending_to_a_text_only_model() {
    let (connection, fake) = connected(Script::StreamAndComplete).await;
    assert!(connection.ensure_accepts_images(None).await.is_ok());
    assert!(matches!(connection.ensure_accepts_images(Some("m-text")).await, Err(ProviderError::Failed(_))));
    assert!(!fake.methods().await.contains(&"turn/start".to_owned()));
}

#[tokio::test]
#[ignore = "needs a signed-in Codex CLI and network"]
async fn live_codex_lists_sessions_and_models() {
    let connection = connect(std::env::temp_dir().join("copilot-live-codex")).await.unwrap();
    let models = connection.list_models().await.unwrap();
    let sessions = connection.list_threads().await.unwrap();
    println!("LIVE models={} default={:?} sessions={}", models.len(), models.iter().find(|m| m.is_default).map(|m| &m.id), sessions.len());
    assert!(!models.is_empty());
}

#[tokio::test]
#[ignore = "needs a signed-in Codex CLI and network"]
async fn live_codex_reads_a_screenshot() {
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../../probes/codex/fixtures/synthetic.png").to_owned();
    let connection = connect(std::env::temp_dir().join("copilot-live-codex")).await.unwrap();
    connection.ensure_accepts_images(None).await.unwrap();
    let thread = connection.ensure_thread(None, None).await.unwrap();
    let images = [fixture];
    let mut reply = String::new();
    let input = TurnInput { effort: ResponseEffort::Low, model: None, prompt: "What code is in the image? Reply with the code only.", images: &images, client_message_id: "live-image", new_session: false };
    let outcome = connection.run_turn(&thread, input, |d| reply.push_str(d), &CancellationToken::new()).await;
    println!("LIVE_THREAD_ID {thread}");
    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    assert!(reply.contains("ZEBRA-4417"), "reply was {reply:?}");
}

#[tokio::test]
async fn thread_history_is_parsed_with_client_ids_and_replies() {
    let (connection, _fake) = connected(Script::StreamAndComplete).await;
    let turns = connection.read_turns(THREAD).await.unwrap();

    let summary: Vec<_> = turns.iter().map(|t| (t.client_id.as_deref(), t.user_text.as_str(), t.reply.as_str(), t.running, t.finished)).collect();
    assert_eq!(summary, [
        (Some("delivered"), "Question one", "First part.\n\nSecond part.", false, true),
        (Some("cut-short"), "[image]", "Parti", false, false),
        (Some("running"), "", "", true, false),
        (None, "Typed in the CLI", "CLI answer", false, true),
    ]);
    assert_eq!(turns[3].started_at_ms, 1_700_000_200_000);
}
