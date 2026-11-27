//! Contract tests against a shell script that prints scripted stream-json, standing in for `claude`.
use std::os::unix::fs::PermissionsExt;

use super::*;

const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"s","tools":[],"mcp_servers":[]}"#;
const DELTA: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}}"#;
const SUCCESS: &str = r#"{"type":"result","subtype":"success","is_error":false}"#;

struct Fake {
    dir: PathBuf,
}

impl Fake {
    /// `body` runs after the script records its arguments and reads the user message.
    fn new(body: &str) -> (Self, ClaudeProvider) {
        let dir = std::env::temp_dir().join(format!("fake-claude-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("claude");
        let args = dir.join("args");
        let stdin = dir.join("stdin");
        std::fs::write(
            &script,
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nread -r message\nprintf '%s\\n' \"$message\" > '{}'\n{body}\n", args.display(), stdin.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let provider = ClaudeProvider::with_program(dir.join("workspace"), script);
        (Self { dir }, provider)
    }

    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("args")).unwrap().lines().map(str::to_owned).collect()
    }

    fn sent(&self) -> Value {
        serde_json::from_str(std::fs::read_to_string(self.dir.join("stdin")).unwrap().trim()).unwrap()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn input(new_session: bool) -> TurnInput<'static> {
    TurnInput { model: Some("haiku"), prompt: "hello", images: &[], client_message_id: "m1", new_session }
}

fn echo(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("echo '{line}'")).collect::<Vec<_>>().join("\n")
}

#[tokio::test]
async fn streams_text_and_completes_with_lockdown_flags() {
    let (fake, claude) = Fake::new(&echo(&[INIT, DELTA, SUCCESS]));
    let mut reply = String::new();
    let outcome = claude.run_turn("session-1", input(true), |d| reply.push_str(d), &CancellationToken::new()).await;

    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    assert_eq!(reply, "Hi");
    let args = fake.args();
    let after = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].clone());
    assert_eq!(after("--session-id").as_deref(), Some("session-1"));
    assert_eq!(after("--tools").as_deref(), Some(""));
    assert_eq!(after("--setting-sources").as_deref(), Some(""));
    assert_eq!(after("--model").as_deref(), Some("haiku"));
    assert!(args.contains(&"--strict-mcp-config".to_owned()) && args.contains(&"--system-prompt".to_owned()));
    assert_eq!(fake.sent()["message"]["content"][0]["text"], "hello");
}

#[tokio::test]
async fn later_turns_resume_the_session() {
    let (fake, claude) = Fake::new(&echo(&[INIT, SUCCESS]));
    claude.run_turn("session-1", input(false), |_| {}, &CancellationToken::new()).await.unwrap();
    assert!(fake.args().windows(2).any(|pair| pair == ["--resume", "session-1"]));
}

#[tokio::test]
async fn reported_tools_stop_the_turn() {
    let init_with_tools = r#"{"type":"system","subtype":"init","tools":["Bash"],"mcp_servers":[]}"#;
    let (_fake, claude) = Fake::new(&echo(&[init_with_tools, DELTA, SUCCESS]));
    let outcome = claude.run_turn("s", input(true), |_| {}, &CancellationToken::new()).await;
    assert!(matches!(outcome, Err(ProviderError::Failed(message)) if message.contains("enabled tools")));
}

#[tokio::test]
async fn exit_after_init_is_delivery_unknown_and_before_is_failed() {
    let (_fake, claude) = Fake::new(&echo(&[INIT]));
    let after_init = claude.run_turn("s", input(true), |_| {}, &CancellationToken::new()).await;
    assert!(matches!(after_init, Err(ProviderError::DeliveryUnknown(_))));

    let (_fake, claude) = Fake::new("exit 1");
    let before_init = claude.run_turn("s", input(true), |_| {}, &CancellationToken::new()).await;
    assert!(matches!(before_init, Err(ProviderError::Failed(_))));
}

#[tokio::test]
async fn interrupt_request_ends_as_canceled() {
    let interrupted = r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#;
    let body = format!("{}\nread -r control\ncase \"$control\" in *interrupt*) echo '{interrupted}';; esac", echo(&[INIT, DELTA]));
    let (_fake, claude) = Fake::new(&body);
    let cancel = CancellationToken::new();
    let outcome = claude.run_turn("s", input(true), |_| cancel.cancel(), &cancel).await;
    assert_eq!(outcome, Ok(ProviderOutcome::Canceled));
}

/// Live smoke test with the installed `claude` and the user's own login: `cargo test -- --ignored live_claude`.
#[tokio::test]
#[ignore = "needs a signed-in Claude Code CLI and network"]
async fn live_claude_new_session_then_resume() {
    let workspace = std::env::temp_dir().join("copilot-live-claude");
    let claude = ClaudeProvider::new(workspace.clone());
    let session = uuid::Uuid::now_v7().to_string();
    let (first_id, second_id) = (uuid::Uuid::now_v7().to_string(), uuid::Uuid::now_v7().to_string());
    let first = TurnInput { model: Some("haiku"), prompt: "Remember the synthetic word OPAL-MANTIS-27. Reply only OK.", images: &[], client_message_id: &first_id, new_session: true };
    assert_eq!(claude.run_turn(&session, first, |_| {}, &CancellationToken::new()).await, Ok(ProviderOutcome::Completed));

    let mut reply = String::new();
    let second = TurnInput { model: Some("haiku"), prompt: "What was the synthetic word? Reply with it only.", images: &[], client_message_id: &second_id, new_session: false };
    let outcome = claude.run_turn(&session, second, |d| reply.push_str(d), &CancellationToken::new()).await;
    println!("LIVE_CLAUDE_WORKSPACE {}", workspace.canonicalize().unwrap().display());
    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    assert!(reply.contains("OPAL-MANTIS-27"), "reply was {reply:?}");
    let Some(Delivery::Received { reply: recorded, finished: true }) = find_delivery(&session, &second_id) else {
        panic!("the delivered turn was not found in the transcript by its client uuid");
    };
    assert!(recorded.contains("OPAL-MANTIS-27"));
    assert_eq!(find_delivery(&session, "never-sent"), Some(Delivery::NotReceived));
}

#[test]
fn delivery_is_read_from_the_transcript_by_the_client_uuid() {
    let record = |value: serde_json::Value| value.to_string();
    let transcript = [
        record(json!({ "type": "queue-operation" })),
        record(json!({ "type": "user", "uuid": "done", "message": { "content": [{ "type": "text", "text": "Q1" }] } })),
        record(json!({ "type": "attachment", "uuid": "x" })),
        record(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Red\nBlue" }], "stop_reason": "end_turn" } })),
        record(json!({ "type": "user", "uuid": "cut", "message": { "content": [{ "type": "text", "text": "Q2" }] } })),
        record(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Parti" }], "stop_reason": null } })),
        "not json".to_owned(),
    ]
    .join("\n");

    assert_eq!(delivery_in_transcript(&transcript, "done"), Delivery::Received { reply: "Red\nBlue".into(), finished: true });
    assert_eq!(delivery_in_transcript(&transcript, "cut"), Delivery::Received { reply: "Parti".into(), finished: false });
    assert_eq!(delivery_in_transcript(&transcript, "lost"), Delivery::NotReceived);
}

#[test]
fn a_session_counts_as_started_only_once_its_transcript_exists() {
    let projects = std::env::temp_dir().join(format!("claude-projects-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(projects.join("-some-workspace")).unwrap();
    assert!(transcript(&projects, "s1").is_none());
    std::fs::write(projects.join("-some-workspace/s1.jsonl"), "{}\n").unwrap();
    assert!(transcript(&projects, "s1").is_some());
    std::fs::remove_dir_all(projects).ok();
}
