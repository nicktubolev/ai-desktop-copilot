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

/// What the provider's own record says about a message whose delivery was unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// The provider received it; `reply` is its answer so far, `finished` false when the turn failed or was interrupted.
    Received { reply: String, finished: bool },
    NotReceived,
    StillRunning,
}

/// One turn from the provider's own record of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderTurn {
    pub id: String,
    /// The client message ID it was sent with, if any; the app's own turns carry the local message ID.
    pub client_id: Option<String>,
    pub user_text: String,
    pub reply: String,
    pub running: bool,
    pub finished: bool,
    pub started_at_ms: i64,
}

impl Delivery {
    fn of(turns: &[ProviderTurn], client_message_id: &str) -> Self {
        match turns.iter().find(|turn| turn.client_id.as_deref() == Some(client_message_id)) {
            None => Self::NotReceived,
            Some(turn) if turn.running => Self::StillRunning,
            Some(turn) => Self::Received { reply: turn.reply.clone(), finished: turn.finished },
        }
    }
}

/// How long the model may think before answering; lower answers sooner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ResponseEffort {
    Low,
    Medium,
    High,
}

impl ResponseEffort {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    /// The level name both Codex and Claude Code accept.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

pub struct TurnInput<'a> {
    pub model: Option<&'a str>,
    pub effort: ResponseEffort,
    pub prompt: &'a str,
    /// Local image files sent with the prompt.
    pub images: &'a [String],
    pub client_message_id: &'a str,
    /// True when the session ID was just created and the provider has never seen it.
    pub new_session: bool,
}

pub struct Providers {
    codex: codex::CodexProvider,
    claude: std::sync::Arc<claude::ClaudeProvider>,
}

impl Providers {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            codex: codex::CodexProvider::new(data_dir.join("codex-workspace")),
            claude: std::sync::Arc::new(claude::ClaudeProvider::new(data_dir.join("claude-workspace"))),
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

    /// Whether `session` exists on the provider's side yet; only Claude sessions can be bound before they exist.
    pub fn session_started(&self, provider: ProviderKind, session: &str) -> bool {
        match provider {
            ProviderKind::Claude => claude::session_started(session),
            ProviderKind::Codex | ProviderKind::Fixture => true,
        }
    }

    /// `None` when the provider cannot look up a message by its client ID.
    pub async fn check_delivery(
        &self,
        provider: ProviderKind,
        session: &str,
        client_message_id: &str,
    ) -> Result<Option<Delivery>, ProviderError> {
        let history = self.read_history(provider, session).await?;
        Ok(history.map(|turns| Delivery::of(&turns, client_message_id)))
    }

    /// The session's turns as the provider recorded them; `None` when the provider cannot read history.
    pub async fn read_history(&self, provider: ProviderKind, session: &str) -> Result<Option<Vec<ProviderTurn>>, ProviderError> {
        match provider {
            ProviderKind::Codex => Ok(Some(self.codex.connection().await?.read_turns(session).await?)),
            ProviderKind::Claude => {
                let session = session.to_owned();
                tokio::task::spawn_blocking(move || claude::read_turns(&session)).await.map_err(|e| ProviderError::Failed(e.to_string()))
            }
            ProviderKind::Fixture => Ok(None),
        }
    }

    pub async fn list_sessions(&self, provider: ProviderKind) -> Result<Vec<ProviderSession>, ProviderError> {
        match provider {
            ProviderKind::Fixture => Ok(Vec::new()),
            ProviderKind::Codex => self.codex.connection().await?.list_threads().await,
            ProviderKind::Claude => {
                let claude = self.claude.clone();
                tokio::task::spawn_blocking(move || claude.list_sessions()).await.map_err(|e| ProviderError::Failed(e.to_string()))
            }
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
mod tests {
    use super::*;

    fn turn(client_id: &str, running: bool, finished: bool) -> ProviderTurn {
        ProviderTurn {
            id: client_id.into(),
            client_id: Some(client_id.into()),
            user_text: String::new(),
            reply: format!("reply to {client_id}"),
            running,
            finished,
            started_at_ms: 0,
        }
    }

    #[test]
    fn delivery_is_decided_by_the_client_id_in_provider_history() {
        let turns = [turn("done", false, true), turn("cut", false, false), turn("busy", true, false)];
        assert_eq!(Delivery::of(&turns, "done"), Delivery::Received { reply: "reply to done".into(), finished: true });
        assert_eq!(Delivery::of(&turns, "cut"), Delivery::Received { reply: "reply to cut".into(), finished: false });
        assert_eq!(Delivery::of(&turns, "busy"), Delivery::StillRunning);
        assert_eq!(Delivery::of(&turns, "lost"), Delivery::NotReceived);
    }
}

#[cfg(test)]
pub use fixture::FAILURE_MARKER as FIXTURE_FAILURE_MARKER;
