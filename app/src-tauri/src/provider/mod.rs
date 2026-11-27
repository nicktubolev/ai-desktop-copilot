mod claude;
mod codex;
mod fixture;
mod rpc;

use std::path::PathBuf;

use tokio_util::sync::CancellationToken;

use crate::model::{ProviderKind, ProviderModel, ProviderSession};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderOutcome {
    Completed,
    Canceled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// Nothing was delivered, or the provider reported a failure for a delivered turn.
    Failed(String),
    /// The provider may have accepted the message; it must not be resent automatically.
    DeliveryUnknown(String),
}

pub struct TurnInput<'a> {
    pub model: Option<&'a str>,
    pub prompt: &'a str,
    /// Local image files sent with the prompt.
    pub images: &'a [String],
    pub client_message_id: &'a str,
    /// True when the session ID was just created and the provider has never seen it.
    pub new_session: bool,
}

pub struct Providers {
    codex: codex::CodexProvider,
    claude: claude::ClaudeProvider,
}

impl Providers {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            codex: codex::CodexProvider::new(data_dir.join("codex-workspace")),
            claude: claude::ClaudeProvider::new(data_dir.join("claude-workspace")),
        }
    }

    /// Returns the provider session to bind, starting or resuming it as needed. `None` means the provider has no sessions.
    pub async fn ensure_session(
        &self,
        provider: ProviderKind,
        existing: Option<&str>,
        model: Option<&str>,
    ) -> Result<Option<String>, ProviderError> {
        match provider {
            ProviderKind::Fixture => Ok(None),
            ProviderKind::Codex => {
                let connection = self.codex.connection().await?;
                Ok(Some(connection.ensure_thread(existing, model).await?))
            }
            // Claude accepts a client-chosen session ID on the first turn.
            ProviderKind::Claude => Ok(Some(existing.map_or_else(|| uuid::Uuid::now_v7().to_string(), str::to_owned))),
        }
    }

    pub async fn run_turn(
        &self,
        provider: ProviderKind,
        session: Option<&str>,
        input: TurnInput<'_>,
        on_delta: impl FnMut(&str),
        cancel: &CancellationToken,
    ) -> Result<ProviderOutcome, ProviderError> {
        match (provider, session) {
            (ProviderKind::Fixture, _) => fixture::run(input.prompt, input.images.len(), on_delta, cancel).await,
            (ProviderKind::Codex, Some(thread_id)) => {
                let connection = self.codex.connection().await?;
                if !input.images.is_empty() {
                    connection.ensure_accepts_images(input.model).await?;
                }
                connection.run_turn(thread_id, input, on_delta, cancel).await
            }
            (ProviderKind::Claude, Some(session_id)) => self.claude.run_turn(session_id, input, on_delta, cancel).await,
            (ProviderKind::Codex | ProviderKind::Claude, None) => Err(ProviderError::Failed("turn has no provider session".into())),
        }
    }

    pub async fn list_sessions(&self, provider: ProviderKind) -> Result<Vec<ProviderSession>, ProviderError> {
        match provider {
            ProviderKind::Fixture | ProviderKind::Claude => Ok(Vec::new()),
            ProviderKind::Codex => self.codex.connection().await?.list_threads().await,
        }
    }

    pub async fn list_models(&self, provider: ProviderKind) -> Result<Vec<ProviderModel>, ProviderError> {
        match provider {
            ProviderKind::Fixture => Ok(Vec::new()),
            ProviderKind::Codex => self.codex.connection().await?.list_models().await,
            ProviderKind::Claude => Ok(self.claude.models()),
        }
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(message) | Self::DeliveryUnknown(message) => f.write_str(message),
        }
    }
}

#[cfg(test)]
pub use fixture::FAILURE_MARKER as FIXTURE_FAILURE_MARKER;
