mod codex;
mod fixture;
mod rpc;

use std::path::PathBuf;

use tokio_util::sync::CancellationToken;

use crate::model::ProviderKind;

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
    pub prompt: &'a str,
    pub client_message_id: &'a str,
}

pub struct Providers {
    codex: codex::CodexProvider,
}

impl Providers {
    pub fn new(codex_workspace: PathBuf) -> Self {
        Self { codex: codex::CodexProvider::new(codex_workspace) }
    }

    /// Returns the provider session to bind, starting or resuming it as needed. `None` means the provider has no sessions.
    pub async fn ensure_session(&self, provider: ProviderKind, existing: Option<&str>) -> Result<Option<String>, ProviderError> {
        match provider {
            ProviderKind::Fixture => Ok(None),
            ProviderKind::Codex => {
                let connection = self.codex.connection().await?;
                Ok(Some(connection.ensure_thread(existing).await?))
            }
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
            (ProviderKind::Fixture, _) => fixture::run(input.prompt, on_delta, cancel).await,
            (ProviderKind::Codex, Some(thread_id)) => {
                let connection = self.codex.connection().await?;
                connection.run_turn(thread_id, input.prompt, input.client_message_id, on_delta, cancel).await
            }
            (ProviderKind::Codex, None) => Err(ProviderError::Failed("Codex turn has no thread".into())),
        }
    }
}

#[cfg(test)]
pub use fixture::FAILURE_MARKER as FIXTURE_FAILURE_MARKER;
