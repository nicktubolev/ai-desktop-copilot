use std::{sync::Arc, time::Duration};

use sqlx::sqlite::SqlitePoolOptions;
use tokio::sync::{mpsc, Mutex};

use crate::{
    model::{ProviderKind, Role, TurnEvent, TurnState},
    provider::{Providers, FIXTURE_FAILURE_MARKER},
    store::Store,
    turns::Turns,
};

async fn memory_store() -> Store {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    Store::from_pool(pool).await.unwrap()
}

async fn submit(turns: &Turns, conversation_id: &str, text: &str) -> (String, mpsc::UnboundedReceiver<TurnEvent>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let submitted = turns.submit(conversation_id, text, &[], move |event| { let _ = tx.send(event); }).await.unwrap();
    (submitted.attempt.id, rx)
}

async fn finished(mut rx: mpsc::UnboundedReceiver<TurnEvent>) -> (String, TurnEvent) {
    let mut streamed = String::new();
    while let Some(event) = rx.recv().await {
        match event {
            TurnEvent::Delta { text } => streamed.push_str(&text),
            finished @ TurnEvent::Finished { .. } => return (streamed, finished),
        }
    }
    panic!("turn ended without a Finished event");
}

#[tokio::test]
async fn completed_turn_persists_user_and_assistant_messages() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, rx) = submit(&turns, &conversation.id, "hello there").await;

    let (streamed, event) = finished(rx).await;
    let TurnEvent::Finished { attempt, assistant_message } = event else { unreachable!() };
    assert_eq!(attempt.state, TurnState::Completed);
    assert_eq!(assistant_message.unwrap().content, streamed);

    let detail = turns.store().conversation_detail(&conversation.id).await.unwrap();
    let roles: Vec<Role> = detail.messages.iter().map(|m| m.role).collect();
    assert_eq!(roles, [Role::User, Role::Assistant]);
    assert_eq!(detail.conversation.title, "hello there");
}

#[tokio::test]
async fn cancel_keeps_partial_reply_and_marks_canceled() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (attempt_id, mut rx) = submit(&turns, &conversation.id, "a reasonably long prompt for streaming").await;

    let first = rx.recv().await.unwrap();
    assert!(matches!(first, TurnEvent::Delta { .. }));
    assert!(turns.cancel(&attempt_id).await);

    let (_, event) = finished(rx).await;
    let TurnEvent::Finished { attempt, assistant_message } = event else { unreachable!() };
    assert_eq!(attempt.state, TurnState::Canceled);
    let partial = assistant_message.unwrap().content;
    assert!(!partial.is_empty() && !partial.contains("streaming"));
    assert!(!turns.cancel(&attempt_id).await);
}

#[tokio::test]
async fn provider_failure_marks_failed_without_assistant_message() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, rx) = submit(&turns, &conversation.id, FIXTURE_FAILURE_MARKER).await;

    let (_, event) = finished(rx).await;
    let TurnEvent::Finished { attempt, assistant_message } = event else { unreachable!() };
    assert_eq!(attempt.state, TurnState::Failed);
    assert!(attempt.error.is_some());
    assert!(assistant_message.is_none());
}

#[tokio::test]
async fn second_turn_is_rejected_while_one_is_running() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, rx) = submit(&turns, &conversation.id, "first").await;

    let second = turns.submit(&conversation.id, "second", &[], |_| {}).await;
    assert!(second.is_err());
    finished(rx).await;
}

#[tokio::test]
async fn reopening_marks_unfinished_turns_as_unknown_delivery() {
    let dir = std::env::temp_dir().join(format!("copilot-test-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("copilot.db");

    let store = Store::open(&path).await.unwrap();
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, attempt) = store.begin_turn(&conversation.id, "sent before a crash", &[]).await.unwrap();
    drop(store);

    let reopened = Store::open(&path).await.unwrap();
    let detail = reopened.conversation_detail(&conversation.id).await.unwrap();
    let state = detail.attempts.iter().find(|a| a.id == attempt.id).unwrap().state;
    assert_eq!(state, TurnState::UnknownDelivery);
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn events_arrive_in_order_with_finished_last() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink = log.clone();
    turns
        .submit(&conversation.id, "order check", &[], move |event| {
            let is_finished = matches!(event, TurnEvent::Finished { .. });
            sink.try_lock().unwrap().push(is_finished);
        })
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let log = log.lock().await;
    assert_eq!(log.iter().filter(|finished| **finished).count(), 1);
    assert_eq!(log.last(), Some(&true));
}

/// Regenerates `src/bindings.ts`; run `cargo test` after changing any command or IPC type.
#[test]
fn export_typescript_bindings() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/bindings.ts");
    crate::specta_builder()
        .export(specta_typescript::Typescript::default(), path)
        .expect("failed to export TypeScript bindings");
}

#[tokio::test]
async fn settings_default_off_and_persist() {
    let store = memory_store().await;
    assert!(!store.settings().await.unwrap().hide_from_screen_sharing);

    let enabled = crate::settings::Settings { hide_from_screen_sharing: true, ..Default::default() };
    assert!(store.settings().await.unwrap().auto_submit_screenshots);
    store.save_settings(&enabled).await.unwrap();
    assert_eq!(store.settings().await.unwrap(), enabled);
}

#[tokio::test]
async fn imported_session_is_bound_before_the_first_turn() {
    let store = memory_store().await;
    let conversation = store.import_session(ProviderKind::Codex, "thread-from-cli", "Earlier CLI work").await.unwrap();

    assert_eq!(conversation.title, "Earlier CLI work");
    let bound = store.provider_session(&conversation.id, ProviderKind::Codex).await.unwrap();
    assert_eq!(bound.as_deref(), Some("thread-from-cli"));
}

#[tokio::test]
async fn draft_attachments_link_to_the_submitted_message_once() {
    let store = memory_store().await;
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let attachment = store
        .add_attachment(&conversation.id, crate::model::AttachmentKind::Screenshot, "/tmp/shot.png", 10, 10)
        .await
        .unwrap();

    let (message, _) = store.begin_turn(&conversation.id, "what is this?", &[attachment.id.clone()]).await.unwrap();
    let linked = store.message_attachments(&message.id).await.unwrap();
    assert_eq!(linked.len(), 1);

    let reused = store.begin_turn(&conversation.id, "again", &[attachment.id]).await;
    assert!(reused.is_err());
}

#[tokio::test]
async fn settings_saved_before_a_field_existed_keep_its_default() {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    let store = Store::from_pool(pool.clone()).await.unwrap();
    sqlx::query("INSERT INTO settings (id, value) VALUES (1, '{\"hideFromScreenSharing\":true}')").execute(&pool).await.unwrap();

    let settings = store.settings().await.unwrap();
    assert!(settings.hide_from_screen_sharing);
    assert!(settings.auto_submit_screenshots);
}

#[tokio::test]
async fn project_turns_record_which_files_were_sent() {
    let root = std::env::temp_dir().join(format!("project-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/billing.rs"), "fn charge_invoice() {}\n").unwrap();
    let root = root.canonicalize().unwrap();

    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let project = turns.store().add_project("demo", &root.to_string_lossy()).await.unwrap();
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    turns.store().set_conversation_project(&conversation.id, Some(&project.id)).await.unwrap();

    let (_, rx) = submit(&turns, &conversation.id, "where do we charge an invoice?").await;
    let (streamed, event) = finished(rx).await;
    let TurnEvent::Finished { attempt, .. } = event else { unreachable!() };
    assert_eq!(attempt.context_references.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["src/billing.rs"]);
    assert!(streamed.contains("project-context"), "fixture echoes the prompt it received");

    let stored = turns.store().conversation_detail(&conversation.id).await.unwrap();
    assert_eq!(stored.messages[0].content, "where do we charge an invoice?");
    std::fs::remove_dir_all(root).ok();
}
