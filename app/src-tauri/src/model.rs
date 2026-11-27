use serde::{Deserialize, Serialize};

pub use crate::context::ContextReference;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type, sqlx::Type)]
#[serde(rename_all = "camelCase")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum ProviderKind {
    Fixture,
    Codex,
    Claude,
}

impl ProviderKind {
    /// Offered in the UI in this order; the first is the default.
    pub const ALL: [Self; 3] = [Self::Codex, Self::Claude, Self::Fixture];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type, sqlx::Type)]
#[serde(rename_all = "camelCase")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type, sqlx::Type)]
#[serde(rename_all = "camelCase")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum TurnState {
    Pending,
    Streaming,
    Completed,
    Canceled,
    Failed,
    UnknownDelivery,
}

impl TurnState {
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Pending | Self::Streaming)
    }
}

#[derive(Debug, Clone, Serialize, specta::Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub provider: ProviderKind,
    /// `None` uses the provider's configured default.
    pub model: Option<String>,
    /// Approved project whose files may be quoted into this conversation's turns.
    pub project_id: Option<String>,
    /// Reusable profile whose instructions and documents apply to this conversation's turns.
    pub profile_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub role: Role,
    pub content: String,
    /// Set when the message was copied from a turn made in the provider's own client.
    pub provider_turn_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type, sqlx::Type)]
#[serde(rename_all = "camelCase")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum AttachmentKind {
    Screenshot,
    Document,
}

/// A screenshot file owned by the app, or a document whose text was extracted at attach time.
/// `message_id` is `None` while it is still an unsent draft. Documents have no pixel size.
#[derive(Debug, Clone, Serialize, specta::Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub conversation_id: String,
    pub message_id: Option<String>,
    pub kind: AttachmentKind,
    pub path: String,
    pub width: i64,
    pub height: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TurnAttempt {
    pub id: String,
    pub conversation_id: String,
    pub user_message_id: String,
    pub assistant_message_id: Option<String>,
    pub provider: ProviderKind,
    pub state: TurnState,
    pub error: Option<String>,
    /// Project excerpts sent with this turn, so the user can see what left the Mac.
    #[sqlx(json)]
    pub context_references: Vec<ContextReference>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Reusable context: standing instructions, a document library, a project, and the provider/model for new conversations.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub project_id: Option<String>,
    pub provider: Option<ProviderKind>,
    pub model: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDocument {
    pub id: String,
    pub profile_id: String,
    pub path: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConversationDetail {
    pub conversation: Conversation,
    pub messages: Vec<Message>,
    pub attempts: Vec<TurnAttempt>,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum TurnEvent {
    Delta { text: String },
    Finished { attempt: TurnAttempt, assistant_message: Option<Message> },
}

/// A session that exists in the provider's own client and can be continued here.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSession {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModel {
    pub id: String,
    pub display_name: String,
    pub is_default: bool,
    pub accepts_images: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SubmittedTurn {
    pub attempt: TurnAttempt,
    pub user_message: Message,
}

/// Result of asking the provider what happened to a turn whose delivery was unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Reconciliation {
    /// The provider had it; its reply is now stored.
    Received,
    /// The provider never got it; the turn is marked failed so it can be sent again.
    NotReceived,
    /// The provider is still answering; check again later.
    StillRunning,
    /// This provider cannot look messages up.
    Unsupported,
}

/// Activity in the provider's own client that this conversation has not seen. Detection is best effort:
/// nothing stops another client from writing to the same session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum ExternalActivity {
    None,
    /// Another client is answering in this session right now.
    Running,
    /// Finished turns were added elsewhere since the last refresh.
    NewTurns { count: u32 },
}
