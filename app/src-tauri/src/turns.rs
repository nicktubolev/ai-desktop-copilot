use std::{collections::HashMap, sync::Arc};

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    context,
    error::{AppError, AppResult},
    model::{AttachmentKind, ExternalActivity, Message, Reconciliation, SubmittedTurn, TurnAttempt, TurnEvent, TurnState},
    provider::{Delivery, ProviderError, ProviderOutcome, Providers, TurnInput},
    store::{file_name, Store},
};

/// Profile document chunks quoted per turn, best first.
const PROFILE_EXCERPTS: i64 = 6;

struct ActiveTurn {
    conversation_id: String,
    cancel: CancellationToken,
}

#[derive(Clone)]
pub struct Turns {
    store: Store,
    providers: Arc<Providers>,
    active: Arc<Mutex<HashMap<String, ActiveTurn>>>,
}

impl Turns {
    pub fn new(store: Store, providers: Providers) -> Self {
        Self { store, providers: Arc::new(providers), active: Arc::default() }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn providers(&self) -> &Providers {
        &self.providers
    }

    /// Persists the turn, then streams it in the background; `emit` receives deltas and one final `Finished`.
    pub async fn submit(
        &self,
        conversation_id: &str,
        text: &str,
        attachment_ids: &[String],
        emit: impl Fn(TurnEvent) + Send + Sync + 'static,
    ) -> AppResult<SubmittedTurn> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AppError::InvalidInput("message is empty".into()));
        }
        let mut active = self.active.lock().await;
        let busy = active.values().any(|turn| turn.conversation_id == conversation_id);
        if busy {
            return Err(AppError::InvalidInput("a turn is already running in this conversation".into()));
        }
        let (user_message, attempt) = self.store.begin_turn(conversation_id, text, attachment_ids).await?;
        let cancel = CancellationToken::new();
        active.insert(attempt.id.clone(), ActiveTurn { conversation_id: conversation_id.to_owned(), cancel: cancel.clone() });
        drop(active);

        let this = self.clone();
        let emit = Arc::new(emit);
        let turn_attempt = attempt.clone();
        let worker = {
            let (this, emit, turn_message, turn_attempt) = (self.clone(), emit.clone(), user_message.clone(), attempt.clone());
            tokio::spawn(async move { this.stream(&turn_attempt, &turn_message, &cancel, &*emit).await })
        };
        tokio::spawn(async move {
            // The worker runs separately so a panic still ends here and the UI always gets a terminal event.
            let finished = worker.await;
            this.active.lock().await.remove(&turn_attempt.id);
            let event = match finished {
                Ok(Ok(event)) => event,
                Ok(Err(error)) => this.fail_unfinalized(&turn_attempt, &format!("The reply could not be saved: {error}")).await,
                Err(_) => this.fail_unfinalized(&turn_attempt, "The turn stopped unexpectedly.").await,
            };
            emit(event);
        });
        Ok(SubmittedTurn { attempt, user_message })
    }

    /// Best-effort terminal state for a turn whose normal finalization failed.
    async fn fail_unfinalized(&self, attempt: &TurnAttempt, error: &str) -> TurnEvent {
        eprintln!("turn {} could not be finalized: {error}", attempt.id);
        let stored = self.store.finish_turn(&attempt.id, TurnState::Failed, "", Some(error)).await;
        let attempt = match stored {
            Ok((attempt, _)) => attempt,
            Err(_) => TurnAttempt { state: TurnState::Failed, error: Some(error.to_owned()), ..attempt.clone() },
        };
        TurnEvent::Finished { attempt, assistant_message: None }
    }

    async fn stream(
        &self,
        attempt: &TurnAttempt,
        user_message: &Message,
        cancel: &CancellationToken,
        emit: &(impl Fn(TurnEvent) + Send + Sync),
    ) -> AppResult<TurnEvent> {
        self.store.set_turn_state(&attempt.id, TurnState::Streaming).await?;
        let mut reply = String::new();
        let outcome = self.run_provider(attempt, user_message, cancel, |delta| {
            reply.push_str(delta);
            emit(TurnEvent::Delta { text: delta.to_owned() });
        });
        let (state, error) = match outcome.await {
            Ok(ProviderOutcome::Completed) => (TurnState::Completed, None),
            Ok(ProviderOutcome::Canceled) => (TurnState::Canceled, None),
            Err(ProviderError::Failed(error)) => (TurnState::Failed, Some(error)),
            Err(ProviderError::DeliveryUnknown(error)) => (TurnState::UnknownDelivery, Some(error)),
        };
        let (attempt, assistant_message) = self.store.finish_turn(&attempt.id, state, &reply, error.as_deref()).await?;
        Ok(TurnEvent::Finished { attempt, assistant_message })
    }

    async fn run_provider(
        &self,
        attempt: &TurnAttempt,
        user_message: &Message,
        cancel: &CancellationToken,
        on_delta: impl FnMut(&str),
    ) -> Result<ProviderOutcome, ProviderError> {
        let stored = |error: AppError| ProviderError::Failed(error.to_string());
        let conversation = self.store.conversation(&attempt.conversation_id).await.map_err(stored)?;
        let model = conversation.model.as_deref();
        let existing = self.store.provider_session(&attempt.conversation_id, attempt.provider).await.map_err(stored)?;
        let session = self.providers.ensure_session(attempt.provider, existing.as_deref(), model).await?;
        if let Some(session) = session.as_deref().filter(|s| existing.as_deref() != Some(*s)) {
            self.store.bind_provider_session(&attempt.conversation_id, attempt.provider, session).await.map_err(stored)?;
        }
        let profile = match conversation.profile_id.as_deref() {
            Some(profile_id) => Some(self.store.profile(profile_id).await.map_err(stored)?),
            None => None,
        };
        let documents = self.store.message_documents(&user_message.id).await.map_err(stored)?;
        let mut retrieved = context::document_context(&documents, &user_message.content);
        if let Some(profile) = &profile {
            let terms: Vec<String> = context::query_terms(&user_message.content).into_iter().collect();
            let hits = self.store.search_profile_documents(&profile.id, &terms, PROFILE_EXCERPTS).await.map_err(stored)?;
            retrieved.extend(context::excerpt_context(hits.into_iter().map(|hit| (file_name(&hit.path), hit.start_line, hit.end_line, hit.body))));
        }
        let project_id = conversation.project_id.as_deref().or(profile.as_ref().and_then(|p| p.project_id.as_deref()));
        if let Some(project_id) = project_id {
            let project = self.store.project(project_id).await.map_err(stored)?;
            let question = user_message.content.clone();
            let from_project = tokio::task::spawn_blocking(move || context::retrieve(std::path::Path::new(&project.root_path), &question))
                .await
                .map_err(|e| ProviderError::Failed(e.to_string()))?;
            retrieved.extend(from_project);
        }
        if !retrieved.references.is_empty() {
            self.store.set_context_references(&attempt.id, &retrieved.references).await.map_err(stored)?;
        }
        let instructions = profile.as_ref().map_or("", |p| p.instructions.as_str());
        let prompt = context::compose_prompt(instructions, &retrieved, &user_message.content);
        let images: Vec<String> = self
            .store
            .message_attachments(&user_message.id)
            .await
            .map_err(stored)?
            .into_iter()
            .filter(|attachment| attachment.kind == AttachmentKind::Screenshot)
            .map(|attachment| attachment.path)
            .collect();
        let effort = self.store.settings().await.map_err(stored)?.response_effort;
        let input = TurnInput {
            model,
            effort,
            prompt: &prompt,
            images: &images,
            client_message_id: &user_message.id,
            new_session: existing.is_none() || !session.as_deref().is_some_and(|id| self.providers.session_started(attempt.provider, id)),
        };
        self.providers.run_turn(attempt.provider, session.as_deref(), input, on_delta, cancel).await
    }

    /// Refuses while a turn runs, so a streaming reply never lands in a deleted conversation. Returns the files it owned.
    pub async fn delete_conversation(&self, conversation_id: &str) -> AppResult<Vec<String>> {
        let active = self.active.lock().await;
        let busy = active.values().any(|turn| turn.conversation_id == conversation_id);
        if busy {
            return Err(AppError::InvalidInput("stop the running reply before deleting this conversation".into()));
        }
        self.store.delete_conversation(conversation_id).await
    }

    /// Copies turns made in the provider's own client since the last refresh. Returns `None` when the provider cannot read history.
    pub async fn refresh_from_provider(&self, conversation_id: &str) -> AppResult<Option<usize>> {
        let busy = self.active.lock().await.values().any(|turn| turn.conversation_id == conversation_id);
        if busy {
            return Err(AppError::InvalidInput("wait for the running reply before refreshing".into()));
        }
        let conversation = self.store.conversation(conversation_id).await?;
        let Some(session) = self.store.provider_session(conversation_id, conversation.provider).await? else {
            return Ok(Some(0));
        };
        let history =
            self.providers.read_history(conversation.provider, &session).await.map_err(|e| AppError::Provider(e.to_string()))?;
        match history {
            Some(turns) => Ok(Some(self.store.import_provider_turns(conversation_id, &turns).await?)),
            None => Ok(None),
        }
    }

    /// Checks the provider's history for turns this conversation has not seen, before the user sends another.
    pub async fn external_activity(&self, conversation_id: &str) -> AppResult<ExternalActivity> {
        let conversation = self.store.conversation(conversation_id).await?;
        let Some(session) = self.store.provider_session(conversation_id, conversation.provider).await? else {
            return Ok(ExternalActivity::None);
        };
        let history =
            self.providers.read_history(conversation.provider, &session).await.map_err(|e| AppError::Provider(e.to_string()))?;
        let Some(turns) = history else { return Ok(ExternalActivity::None) };
        let unseen = self.store.unseen_provider_turns(conversation_id, &turns).await?;
        if unseen.iter().any(|turn| turn.running) {
            return Ok(ExternalActivity::Running);
        }
        match u32::try_from(unseen.len()).unwrap_or(u32::MAX) {
            0 => Ok(ExternalActivity::None),
            count => Ok(ExternalActivity::NewTurns { count }),
        }
    }

    /// Resolves an unknown-delivery turn from the provider's own record, never by resending it.
    pub async fn reconcile(&self, attempt_id: &str) -> AppResult<Reconciliation> {
        let attempt = self.store.attempt(attempt_id).await?;
        // Claiming the turn first makes a second, concurrent check fail instead of storing the reply twice.
        let claimed = self.store.claim_unknown_turn(attempt_id).await?;
        if !claimed {
            return Err(AppError::InvalidInput("only turns with unknown delivery can be checked".into()));
        }
        let outcome = self.resolve_unknown(&attempt).await;
        let settled = matches!(outcome, Ok(Reconciliation::Received | Reconciliation::NotReceived));
        if !settled {
            self.store.set_turn_state(attempt_id, TurnState::UnknownDelivery).await?;
        }
        outcome
    }

    async fn resolve_unknown(&self, attempt: &TurnAttempt) -> AppResult<Reconciliation> {
        let Some(session) = self.store.provider_session(&attempt.conversation_id, attempt.provider).await? else {
            return Ok(Reconciliation::Unsupported);
        };
        let delivery = self
            .providers
            .check_delivery(attempt.provider, &session, &attempt.user_message_id)
            .await
            .map_err(|e| AppError::Provider(e.to_string()))?;
        let (state, reply, error, outcome) = match delivery {
            None => return Ok(Reconciliation::Unsupported),
            Some(Delivery::StillRunning) => return Ok(Reconciliation::StillRunning),
            Some(Delivery::Received { reply, finished: true }) => (TurnState::Completed, reply, None, Reconciliation::Received),
            Some(Delivery::Received { reply, finished: false }) => {
                (TurnState::Failed, reply, Some("The provider received this message but did not finish answering."), Reconciliation::Received)
            }
            Some(Delivery::NotReceived) => {
                (TurnState::Failed, String::new(), Some("The provider never received this message."), Reconciliation::NotReceived)
            }
        };
        self.store.finish_turn(&attempt.id, state, &reply, error).await?;
        Ok(outcome)
    }

    /// Returns false when the turn already finished.
    pub async fn cancel(&self, attempt_id: &str) -> bool {
        match self.active.lock().await.get(attempt_id) {
            Some(turn) => {
                turn.cancel.cancel();
                true
            }
            None => false,
        }
    }
}
