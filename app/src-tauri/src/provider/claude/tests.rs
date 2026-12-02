//! Contract tests against a shell script that prints scripted stream-json, standing in for `claude`.
use crate::provider::ResponseEffort;
use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::provider::Delivery;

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
    TurnInput { effort: ResponseEffort::Low, model: Some("haiku"), prompt: "hello", images: &[], client_message_id: "m1", new_session }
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
    let first = TurnInput { effort: ResponseEffort::Low, model: Some("haiku"), prompt: "Remember the synthetic word OPAL-MANTIS-27. Reply only OK.", images: &[], client_message_id: &first_id, new_session: true };
    assert_eq!(claude.run_turn(&session, first, |_| {}, &CancellationToken::new()).await, Ok(ProviderOutcome::Completed));

    let mut reply = String::new();
    let second = TurnInput { effort: ResponseEffort::Low, model: Some("haiku"), prompt: "What was the synthetic word? Reply with it only.", images: &[], client_message_id: &second_id, new_session: false };
    let outcome = claude.run_turn(&session, second, |d| reply.push_str(d), &CancellationToken::new()).await;
    println!("LIVE_CLAUDE_WORKSPACE {}", workspace.canonicalize().unwrap().display());
    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    assert!(reply.contains("OPAL-MANTIS-27"), "reply was {reply:?}");
    let turns = read_turns(&session).expect("the session has a transcript");
    let Delivery::Received { reply: recorded, finished: true } = Delivery::of(&turns, &second_id) else {
        panic!("the delivered turn was not found in the transcript by its client uuid");
    };
    assert!(recorded.contains("OPAL-MANTIS-27"));
    assert_eq!(Delivery::of(&turns, "never-sent"), Delivery::NotReceived);
    assert_eq!(transcript::session_cwd(&session), Some(workspace.canonicalize().unwrap()));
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

    let turns = transcript::parse_turns(&transcript);
    assert_eq!(Delivery::of(&turns, "done"), Delivery::Received { reply: "Red\nBlue".into(), finished: true });
    assert_eq!(Delivery::of(&turns, "cut"), Delivery::Received { reply: "Parti".into(), finished: false });
    assert_eq!(Delivery::of(&turns, "lost"), Delivery::NotReceived);
}

#[test]
fn a_session_counts_as_started_only_once_its_transcript_exists() {
    let projects = std::env::temp_dir().join(format!("claude-projects-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(projects.join("-some-workspace")).unwrap();
    assert!(transcript::transcript(&projects, "s1").is_none());
    std::fs::write(projects.join("-some-workspace/s1.jsonl"), "{}\n").unwrap();
    assert!(transcript::transcript(&projects, "s1").is_some());
    std::fs::remove_dir_all(projects).ok();
}

fn record(value: serde_json::Value) -> String {
    value.to_string()
}

#[test]
fn history_keeps_typed_prompts_and_skips_meta_side_chains_commands_and_tool_results() {
    let lines = [
        record(json!({ "type": "user", "uuid": "u1", "cwd": "/repo", "timestamp": "2026-11-13T10:00:00.000Z", "message": { "content": "Explain the parser" } })),
        record(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Let me look." }, { "type": "tool_use" }], "stop_reason": "tool_use" } })),
        record(json!({ "type": "user", "uuid": "t1", "message": { "content": [{ "type": "tool_result", "content": "file text" }] } })),
        record(json!({ "type": "assistant", "isSidechain": true, "message": { "content": [{ "type": "text", "text": "subagent chatter" }] } })),
        record(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "It tokenizes first." }], "stop_reason": "end_turn" } })),
        record(json!({ "type": "user", "uuid": "m1", "isMeta": true, "message": { "content": "Caveat: generated" } })),
        record(json!({ "type": "user", "uuid": "c1", "message": { "content": "<command-name>/compact</command-name>" } })),
        record(json!({ "type": "user", "uuid": "u2", "timestamp": "2026-11-13T10:05:00.000Z", "message": { "content": [{ "type": "text", "text": "And errors?" }, { "type": "image" }] } })),
    ]
    .join("\n");

    let turns = transcript::parse_turns(&lines);

    let summary: Vec<_> = turns.iter().map(|t| (t.id.as_str(), t.user_text.as_str(), t.reply.as_str(), t.finished)).collect();
    assert_eq!(summary, [("u1", "Explain the parser", "Let me look.\n\nIt tokenizes first.", true), ("u2", "And errors?\n[image]", "", false)]);
    assert_eq!(turns[0].started_at_ms, 1_794_564_000_000);
}

#[test]
fn the_session_list_is_newest_first_titled_and_leaves_out_the_apps_own_sessions() {
    let projects = std::env::temp_dir().join(format!("claude-projects-{}", uuid::Uuid::now_v7()));
    let write = |dir: &str, id: &str, lines: &[String]| {
        std::fs::create_dir_all(projects.join(dir)).unwrap();
        std::fs::write(projects.join(dir).join(format!("{id}.jsonl")), lines.join("\n")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let prompt = |cwd: &str, text: &str| record(json!({ "type": "user", "uuid": "u", "cwd": cwd, "message": { "content": text } }));
    write("-repo", "older", &[prompt("/repo", "Fix   the\nparser")]);
    write("-repo", "titled", &[prompt("/repo", "first words"), record(json!({ "type": "custom-title", "customTitle": "Release planning" }))]);
    write("-app", "own", &[prompt("/app/workspace", "asked from the copilot")]);
    write("-repo", "empty", &[record(json!({ "type": "queue-operation" }))]);

    let sessions = transcript::list_sessions(&projects, Path::new("/app/workspace"), 10);

    let listed: Vec<_> = sessions.iter().map(|s| (s.id.as_str(), s.title.as_str(), s.cwd.as_str())).collect();
    assert_eq!(listed, [("titled", "Release planning", "/repo"), ("older", "Fix the parser", "/repo")]);
    std::fs::remove_dir_all(projects).ok();
}

#[tokio::test]
#[ignore = "needs a signed-in Claude Code CLI and network"]
async fn live_claude_cli_session_is_listed_and_continued_from_its_own_folder() {
    let cli_folder = std::env::temp_dir().join(format!("copilot-live-claude-cli-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&cli_folder).unwrap();
    let session = uuid::Uuid::now_v7().to_string();
    let created = std::process::Command::new(std::env::var_os("HOME").map(PathBuf::from).unwrap().join(".local/bin/claude"))
        .args(["-p", "Remember the synthetic word LIME-ORCA-58. Reply only OK.", "--tools", "", "--model", "haiku", "--session-id", &session])
        .current_dir(&cli_folder)
        .output()
        .unwrap();
    assert!(created.status.success(), "the CLI could not create the session");

    let app = ClaudeProvider::new(std::env::temp_dir().join("copilot-live-claude-app"));
    let listed = app.list_sessions();
    let found = listed.iter().find(|s| s.id == session).expect("the CLI session is listed");
    assert_eq!(Path::new(&found.cwd).canonicalize().unwrap(), cli_folder.canonicalize().unwrap());

    let client_id = uuid::Uuid::now_v7().to_string();
    let mut reply = String::new();
    let input = TurnInput { effort: ResponseEffort::Low, model: Some("haiku"), prompt: "What was the synthetic word? Reply with it only.", images: &[], client_message_id: &client_id, new_session: false };
    let outcome = app.run_turn(&session, input, |d| reply.push_str(d), &CancellationToken::new()).await;
    assert_eq!(outcome, Ok(ProviderOutcome::Completed));
    assert!(reply.contains("LIME-ORCA-58"), "reply was {reply:?}");

    let turns = read_turns(&session).unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[1].client_id.as_deref(), Some(client_id.as_str()));
    println!("LIVE_CLAUDE_CLI_FOLDER {}", cli_folder.canonicalize().unwrap().display());
    std::fs::remove_dir_all(cli_folder).ok();
}
