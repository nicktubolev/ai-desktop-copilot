use std::{collections::HashMap, sync::Arc};

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    context,
    error::{AppError, AppResult},
    model::{AttachmentKind, Message, SubmittedTurn, TurnAttempt, TurnEvent, TurnState},
    provider::{ProviderError, ProviderOutcome, Providers, TurnInput},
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
        let (turn_attempt, turn_message) = (attempt.clone(), user_message.clone());
        tokio::spawn(async move {
            let finished = this.stream(&turn_attempt, &turn_message, &cancel, &emit).await;
            this.active.lock().await.remove(&turn_attempt.id);
            match finished {
                Ok(event) => emit(event),
                Err(error) => eprintln!("turn {} could not be finalized: {error}", turn_attempt.id),
            }
        });
        Ok(SubmittedTurn { attempt, user_message })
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
        let input = TurnInput {
            model,
            prompt: &prompt,
            images: &images,
            client_message_id: &user_message.id,
            new_session: existing.is_none(),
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
