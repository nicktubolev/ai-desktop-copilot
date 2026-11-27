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
        .add_attachment(&conversation.id, crate::model::AttachmentKind::Screenshot, "/tmp/shot.png", (10, 10), None)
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

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("{name}-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn touch(path: &std::path::Path) -> String {
    std::fs::write(path, b"png").unwrap();
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn deleting_a_conversation_removes_its_rows_and_only_app_owned_files() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let (dir, outside) = (temp_dir("attachments"), temp_dir("outside"));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let owned = touch(&dir.join("owned.png"));
    let foreign = touch(&outside.join("foreign.png"));
    for path in [&owned, &foreign] {
        turns.store().add_attachment(&conversation.id, crate::model::AttachmentKind::Screenshot, path, (1, 1), None).await.unwrap();
    }
    let (_, rx) = submit(&turns, &conversation.id, "hello").await;
    let refused = turns.delete_conversation(&conversation.id).await;
    assert!(refused.is_err(), "deletion must wait for the running reply");
    finished(rx).await;

    let paths = turns.delete_conversation(&conversation.id).await.unwrap();
    crate::storage::remove_owned(&dir, &paths);

    assert!(turns.store().conversation(&conversation.id).await.is_err());
    assert!(turns.store().attachment_paths().await.unwrap().is_empty());
    assert!(!std::path::Path::new(&owned).exists());
    assert!(std::path::Path::new(&foreign).exists());
    std::fs::remove_dir_all(dir).ok();
    std::fs::remove_dir_all(outside).ok();
}

#[tokio::test]
async fn sweep_deletes_unreferenced_files_and_keeps_referenced_ones() {
    let store = memory_store().await;
    let dir = temp_dir("attachments");
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let draft = touch(&dir.join("draft.png"));
    store.add_attachment(&conversation.id, crate::model::AttachmentKind::Screenshot, &draft, (1, 1), None).await.unwrap();
    let orphan = touch(&dir.join("orphan.png"));

    crate::storage::sweep(&store, &dir).await.unwrap();

    assert!(std::path::Path::new(&draft).exists(), "a recent draft is still in use");
    assert!(!std::path::Path::new(&orphan).exists());
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn stale_drafts_are_discarded_but_sent_attachments_stay() {
    let store = memory_store().await;
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let add = |path: &'static str| store.add_attachment(&conversation.id, crate::model::AttachmentKind::Screenshot, path, (1, 1), None);
    let sent = add("/tmp/sent.png").await.unwrap();
    add("/tmp/draft.png").await.unwrap();
    store.begin_turn(&conversation.id, "look", &[sent.id]).await.unwrap();

    let discarded = store.discard_stale_drafts(crate::store::now_ms() + 1).await.unwrap();

    assert_eq!(discarded, ["/tmp/draft.png"]);
    assert_eq!(store.attachment_paths().await.unwrap(), ["/tmp/sent.png"]);
}

#[tokio::test]
async fn attached_document_text_is_sent_as_quoted_context_with_references() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let document = turns
        .store()
        .add_attachment(&conversation.id, crate::model::AttachmentKind::Document, "/docs/brief.md", (0, 0), Some("codeword OTTER-9\n"))
        .await
        .unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    turns.submit(&conversation.id, "what is the codeword?", &[document.id], move |event| { let _ = tx.send(event); }).await.unwrap();

    let (streamed, event) = finished(rx).await;
    let TurnEvent::Finished { attempt, .. } = event else { unreachable!() };
    assert!(streamed.contains("OTTER-9"), "the provider prompt carries the document text");
    assert_eq!(attempt.context_references.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["brief.md"]);
    let detail = turns.store().conversation_detail(&conversation.id).await.unwrap();
    assert_eq!(detail.messages[0].content, "what is the codeword?");
}

async fn reply_to(turns: &Turns, conversation_id: &str, text: &str) -> (String, crate::model::TurnAttempt) {
    let (streamed, event) = finished(submit(turns, conversation_id, text).await.1).await;
    let TurnEvent::Finished { attempt, .. } = event else { unreachable!() };
    (streamed, attempt)
}

#[tokio::test]
async fn profile_instructions_and_relevant_document_excerpts_follow_the_selected_profile() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let store = turns.store();
    let mut billing = store.create_profile("Billing").await.unwrap();
    billing.instructions = "Answer in one sentence.".into();
    let billing = store.update_profile(&billing).await.unwrap();
    let filler: String = (0..90).map(|i| format!("unrelated line {i}\n")).collect();
    store.add_profile_document(&billing.id, "/docs/billing.md", &format!("{filler}Refunds take 14 days.\n")).await.unwrap();
    let travel = store.create_profile("Travel").await.unwrap();
    store.add_profile_document(&travel.id, "/docs/travel.md", "Refunds for flights go through the airline.\n").await.unwrap();
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();

    store.set_conversation_profile(&conversation.id, Some(&billing.id)).await.unwrap();
    let (reply, attempt) = reply_to(&turns, &conversation.id, "How long do refunds take?").await;
    assert!(reply.contains("Answer in one sentence.") && reply.contains("14 days"));
    assert!(!reply.contains("unrelated line 0") && !reply.contains("airline"));
    let cited: Vec<_> = attempt.context_references.iter().map(|r| (r.path.as_str(), r.start_line)).collect();
    assert_eq!(cited, [("billing.md", 91)]);

    store.set_conversation_profile(&conversation.id, Some(&travel.id)).await.unwrap();
    let (reply, _) = reply_to(&turns, &conversation.id, "How long do refunds take?").await;
    assert!(reply.contains("airline") && !reply.contains("14 days") && !reply.contains("one sentence"));
}

#[tokio::test]
async fn removed_profile_documents_leave_retrieval_and_the_index() {
    let store = memory_store().await;
    let profile = store.create_profile("Notes").await.unwrap();
    let kept = store.add_profile_document(&profile.id, "/docs/a.md", "the kestrel nests early\n").await.unwrap();
    let removed = store.add_profile_document(&profile.id, "/docs/b.md", "the kestrel hunts voles\n").await.unwrap();
    let terms = ["kestrel".to_owned()];

    store.remove_profile_document(&removed.id).await.unwrap();
    let hits = store.search_profile_documents(&profile.id, &terms, 10).await.unwrap();
    assert_eq!(hits.iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [kept.path.as_str()]);

    store.delete_profile(&profile.id).await.unwrap();
    assert_eq!(store.chunk_count().await, 0, "the profile cascade must drop indexed text");
}

#[tokio::test]
async fn search_terms_cannot_form_fts_query_syntax() {
    let store = memory_store().await;
    let profile = store.create_profile("Notes").await.unwrap();
    store.add_profile_document(&profile.id, "/docs/a.md", "plain text\n").await.unwrap();
    let hostile = ["NEAR(\"x".to_owned(), "a*\" OR body:".to_owned()];
    assert!(store.search_profile_documents(&profile.id, &hostile, 10).await.is_ok());
}

#[tokio::test]
async fn reconciling_checks_only_unknown_turns_and_never_resends() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let conversation = turns.store().create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, attempt) = reply_to(&turns, &conversation.id, "hello").await;
    assert!(turns.reconcile(&attempt.id).await.is_err(), "a completed turn has nothing to reconcile");

    turns.store().set_turn_state(&attempt.id, TurnState::UnknownDelivery).await.unwrap();
    let outcome = turns.reconcile(&attempt.id).await.unwrap();
    assert_eq!(outcome, crate::model::Reconciliation::Unsupported);
    assert_eq!(turns.store().attempt(&attempt.id).await.unwrap().state, TurnState::UnknownDelivery);
}

fn provider_turn(id: &str, client_id: Option<&str>, running: bool) -> crate::provider::ProviderTurn {
    crate::provider::ProviderTurn {
        id: id.into(),
        client_id: client_id.map(str::to_owned),
        user_text: format!("question {id}"),
        reply: format!("answer {id}"),
        running,
        finished: !running,
        started_at_ms: 1_000,
    }
}

#[tokio::test]
async fn refresh_imports_external_turns_once_and_never_duplicates_local_ones() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let store = turns.store();
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, local) = reply_to(&turns, &conversation.id, "sent from the app").await;
    let history = [
        provider_turn("app-turn", Some(&local.user_message_id), false),
        provider_turn("cli-turn", None, false),
        provider_turn("cli-running", None, true),
    ];

    assert_eq!(store.import_provider_turns(&conversation.id, &history).await.unwrap(), 1);
    assert_eq!(store.import_provider_turns(&conversation.id, &history).await.unwrap(), 0, "a second refresh adds nothing");

    let contents: Vec<String> = store.conversation_detail(&conversation.id).await.unwrap().messages.into_iter().map(|m| m.content).collect();
    assert_eq!(contents.len(), 4);
    assert_eq!(contents[..2], ["question cli-turn", "answer cli-turn"], "imported turns sort by their provider start time");
}

#[tokio::test]
async fn unseen_turns_include_running_ones_but_not_local_or_imported() {
    let turns = Turns::new(memory_store().await, Providers::new(std::env::temp_dir()));
    let store = turns.store();
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, local) = reply_to(&turns, &conversation.id, "sent from the app").await;
    let history = [
        provider_turn("app-turn", Some(&local.user_message_id), false),
        provider_turn("cli-turn", None, false),
        provider_turn("cli-running", None, true),
    ];
    let ids = |unseen: Vec<&crate::provider::ProviderTurn>| unseen.iter().map(|t| t.id.clone()).collect::<Vec<_>>();

    assert_eq!(ids(store.unseen_provider_turns(&conversation.id, &history).await.unwrap()), ["cli-turn", "cli-running"]);
    store.import_provider_turns(&conversation.id, &history).await.unwrap();
    assert_eq!(ids(store.unseen_provider_turns(&conversation.id, &history).await.unwrap()), ["cli-running"]);
}

#[tokio::test]
async fn an_unknown_turn_can_be_claimed_for_checking_only_once() {
    let store = memory_store().await;
    let conversation = store.create_conversation(ProviderKind::Fixture, None).await.unwrap();
    let (_, attempt) = store.begin_turn(&conversation.id, "hello", &[]).await.unwrap();
    store.set_turn_state(&attempt.id, TurnState::UnknownDelivery).await.unwrap();

    assert!(store.claim_unknown_turn(&attempt.id).await.unwrap());
    assert!(!store.claim_unknown_turn(&attempt.id).await.unwrap(), "a concurrent second check must not proceed");
}
