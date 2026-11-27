use std::{
    collections::HashSet,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
    SqlitePool,
};

use crate::{
    error::{AppError, AppResult},
    provider::ProviderTurn,
    settings::Settings,
    model::{Attachment, AttachmentKind, ContextReference, Conversation, Profile, ProfileDocument, Project, ConversationDetail, Message, ProviderKind, Role, TurnAttempt, TurnState},
};

pub fn now_ms() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

pub fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

const DEFAULT_TITLE: &str = "New conversation";

fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    pub async fn open(path: &Path) -> AppResult<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true);
        Self::from_pool(SqlitePool::connect_with(options).await?).await
    }

    pub async fn from_pool(pool: SqlitePool) -> AppResult<Self> {
        sqlx::migrate!()
            .run(&pool)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        let store = Self { pool };
        store.mark_interrupted_turns().await?;
        Ok(store)
    }

    /// A turn left non-terminal by a crash may already have reached the provider, so it must not be replayed.
    async fn mark_interrupted_turns(&self) -> AppResult<()> {
        sqlx::query("UPDATE turn_attempts SET state = ?, updated_at = ? WHERE state IN (?, ?)")
            .bind(TurnState::UnknownDelivery)
            .bind(now_ms())
            .bind(TurnState::Pending)
            .bind(TurnState::Streaming)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn create_conversation(&self, provider: ProviderKind, model: Option<String>) -> AppResult<Conversation> {
        let mut conn = self.pool.acquire().await?;
        insert_conversation(&mut conn, provider, model, DEFAULT_TITLE).await
    }

    /// Creates a conversation that continues an existing provider session.
    pub async fn import_session(&self, provider: ProviderKind, session_id: &str, title: &str) -> AppResult<Conversation> {
        let mut tx = self.pool.begin().await?;
        let conversation = insert_conversation(&mut tx, provider, None, title).await?;
        sqlx::query("INSERT INTO provider_bindings (conversation_id, provider, provider_session_id, created_at) VALUES (?, ?, ?, ?)")
            .bind(&conversation.id)
            .bind(provider)
            .bind(session_id)
            .bind(conversation.created_at)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(conversation)
    }

    pub async fn conversation(&self, conversation_id: &str) -> AppResult<Conversation> {
        sqlx::query_as("SELECT * FROM conversations WHERE id = ?")
            .bind(conversation_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("conversation {conversation_id}")))
    }

    pub async fn list_conversations(&self) -> AppResult<Vec<Conversation>> {
        Ok(sqlx::query_as("SELECT * FROM conversations ORDER BY updated_at DESC")
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn conversation_detail(&self, conversation_id: &str) -> AppResult<ConversationDetail> {
        let conversation = self.conversation(conversation_id).await?;
        let messages = sqlx::query_as("SELECT * FROM messages WHERE conversation_id = ? ORDER BY created_at, id")
            .bind(conversation_id)
            .fetch_all(&self.pool)
            .await?;
        let attempts = sqlx::query_as("SELECT * FROM turn_attempts WHERE conversation_id = ? ORDER BY created_at, id")
            .bind(conversation_id)
            .fetch_all(&self.pool)
            .await?;
        let attachments = sqlx::query_as("SELECT * FROM attachments WHERE conversation_id = ? ORDER BY created_at, id")
            .bind(conversation_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(ConversationDetail { conversation, messages, attempts, attachments })
    }

    pub async fn add_attachment(
        &self,
        conversation_id: &str,
        kind: AttachmentKind,
        path: &str,
        (width, height): (i64, i64),
        text: Option<&str>,
    ) -> AppResult<Attachment> {
        let attachment = Attachment {
            id: new_id(),
            conversation_id: conversation_id.to_owned(),
            message_id: None,
            kind,
            path: path.to_owned(),
            width,
            height,
            created_at: now_ms(),
        };
        sqlx::query("INSERT INTO attachments (id, conversation_id, kind, path, width, height, text, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&attachment.id)
            .bind(&attachment.conversation_id)
            .bind(attachment.kind)
            .bind(&attachment.path)
            .bind(attachment.width)
            .bind(attachment.height)
            .bind(text)
            .bind(attachment.created_at)
            .execute(&self.pool)
            .await?;
        Ok(attachment)
    }

    /// File names and extracted text of the documents sent with `message_id`.
    pub async fn message_documents(&self, message_id: &str) -> AppResult<Vec<(String, String)>> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT path, text FROM attachments WHERE message_id = ? AND text IS NOT NULL ORDER BY created_at, id")
                .bind(message_id)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().map(|(path, text)| (file_name(&path), text)).collect())
    }

    /// Deletes the conversation and everything that cascades from it; returns the attachment files it owned.
    pub async fn delete_conversation(&self, conversation_id: &str) -> AppResult<Vec<String>> {
        let mut tx = self.pool.begin().await?;
        let paths: Vec<String> = sqlx::query_scalar("SELECT path FROM attachments WHERE conversation_id = ?")
            .bind(conversation_id)
            .fetch_all(&mut *tx)
            .await?;
        let deleted = sqlx::query("DELETE FROM conversations WHERE id = ?").bind(conversation_id).execute(&mut *tx).await?.rows_affected();
        if deleted == 0 {
            return Err(AppError::NotFound(format!("conversation {conversation_id}")));
        }
        tx.commit().await?;
        Ok(paths)
    }

    /// Removes an unsent draft attachment; returns its file.
    pub async fn discard_draft(&self, attachment_id: &str) -> AppResult<String> {
        sqlx::query_scalar("DELETE FROM attachments WHERE id = ? AND message_id IS NULL RETURNING path")
            .bind(attachment_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| AppError::InvalidInput(format!("attachment {attachment_id} is not an unsent draft")))
    }

    /// Removes drafts created before `cutoff_ms` that were never sent; returns their files.
    pub async fn discard_stale_drafts(&self, cutoff_ms: i64) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar("DELETE FROM attachments WHERE message_id IS NULL AND created_at < ? RETURNING path")
            .bind(cutoff_ms)
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn attachment_paths(&self) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT path FROM attachments").fetch_all(&self.pool).await?)
    }

    pub async fn message_attachments(&self, message_id: &str) -> AppResult<Vec<Attachment>> {
        Ok(sqlx::query_as("SELECT * FROM attachments WHERE message_id = ? ORDER BY created_at, id")
            .bind(message_id)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Persists the user message, links its draft attachments and records a pending attempt, all before anything is sent.
    pub async fn begin_turn(&self, conversation_id: &str, text: &str, attachment_ids: &[String]) -> AppResult<(Message, TurnAttempt)> {
        let mut tx = self.pool.begin().await?;
        let conversation: Conversation = sqlx::query_as("SELECT * FROM conversations WHERE id = ?")
            .bind(conversation_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("conversation {conversation_id}")))?;
        let now = now_ms();
        let message = Message {
            id: new_id(),
            conversation_id: conversation.id.clone(),
            role: Role::User,
            content: text.to_owned(),
            provider_turn_id: None,
            created_at: now,
        };
        insert_message(&mut tx, &message).await?;
        for attachment_id in attachment_ids {
            let linked = sqlx::query("UPDATE attachments SET message_id = ? WHERE id = ? AND conversation_id = ? AND message_id IS NULL")
                .bind(&message.id)
                .bind(attachment_id)
                .bind(&conversation.id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if linked == 0 {
                return Err(AppError::InvalidInput(format!("attachment {attachment_id} is not an unsent draft of this conversation")));
            }
        }
        let attempt = TurnAttempt {
            id: new_id(),
            conversation_id: conversation.id.clone(),
            user_message_id: message.id.clone(),
            assistant_message_id: None,
            provider: conversation.provider,
            state: TurnState::Pending,
            error: None,
            context_references: Vec::new(),
            created_at: now,
            updated_at: now,
        };
        sqlx::query(
            "INSERT INTO turn_attempts (id, conversation_id, user_message_id, provider, state, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&attempt.id)
        .bind(&attempt.conversation_id)
        .bind(&attempt.user_message_id)
        .bind(attempt.provider)
        .bind(attempt.state)
        .bind(attempt.created_at)
        .bind(attempt.updated_at)
        .execute(&mut *tx)
        .await?;
        if conversation.title == DEFAULT_TITLE {
            let title: String = text.chars().take(60).collect();
            sqlx::query("UPDATE conversations SET title = ? WHERE id = ?")
                .bind(title.trim())
                .bind(&conversation.id)
                .execute(&mut *tx)
                .await?;
        }
        touch_conversation(&mut tx, &conversation.id, now).await?;
        tx.commit().await?;
        Ok((message, attempt))
    }

    pub async fn set_context_references(&self, attempt_id: &str, references: &[ContextReference]) -> AppResult<()> {
        sqlx::query("UPDATE turn_attempts SET context_references = ? WHERE id = ?")
            .bind(sqlx::types::Json(references))
            .bind(attempt_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn add_project(&self, name: &str, root_path: &str) -> AppResult<Project> {
        let project = Project { id: new_id(), name: name.to_owned(), root_path: root_path.to_owned(), created_at: now_ms() };
        sqlx::query("INSERT INTO projects (id, name, root_path, created_at) VALUES (?, ?, ?, ?) ON CONFLICT (root_path) DO NOTHING")
            .bind(&project.id)
            .bind(&project.name)
            .bind(&project.root_path)
            .bind(project.created_at)
            .execute(&self.pool)
            .await?;
        Ok(sqlx::query_as("SELECT * FROM projects WHERE root_path = ?").bind(root_path).fetch_one(&self.pool).await?)
    }

    pub async fn list_projects(&self) -> AppResult<Vec<Project>> {
        Ok(sqlx::query_as("SELECT * FROM projects ORDER BY name").fetch_all(&self.pool).await?)
    }

    pub async fn project(&self, project_id: &str) -> AppResult<Project> {
        sqlx::query_as("SELECT * FROM projects WHERE id = ?")
            .bind(project_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("project {project_id}")))
    }

    pub async fn remove_project(&self, project_id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM projects WHERE id = ?").bind(project_id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn set_conversation_project(&self, conversation_id: &str, project_id: Option<&str>) -> AppResult<Conversation> {
        sqlx::query("UPDATE conversations SET project_id = ? WHERE id = ?").bind(project_id).bind(conversation_id).execute(&self.pool).await?;
        self.conversation(conversation_id).await
    }

    /// Turns in `turns` that this app neither sent (matched by client ID) nor copied in already, running ones included.
    pub async fn unseen_provider_turns<'a>(&self, conversation_id: &str, turns: &'a [ProviderTurn]) -> AppResult<Vec<&'a ProviderTurn>> {
        let mut conn = self.pool.acquire().await?;
        unseen(&mut conn, conversation_id, turns).await
    }

    /// Copies finished turns made outside this app into the conversation; returns how many were added.
    pub async fn import_provider_turns(&self, conversation_id: &str, turns: &[ProviderTurn]) -> AppResult<usize> {
        let mut tx = self.pool.begin().await?;
        let external: Vec<&ProviderTurn> = unseen(&mut tx, conversation_id, turns).await?.into_iter().filter(|turn| !turn.running).collect();
        let mut added = 0;
        for turn in external {
            let created_at = if turn.started_at_ms > 0 { turn.started_at_ms } else { now_ms() };
            for (role, content, offset) in [(Role::User, &turn.user_text, 0), (Role::Assistant, &turn.reply, 1)] {
                if content.is_empty() {
                    continue;
                }
                sqlx::query("INSERT INTO messages (id, conversation_id, role, content, created_at, provider_turn_id) VALUES (?, ?, ?, ?, ?, ?)")
                    .bind(new_id())
                    .bind(conversation_id)
                    .bind(role)
                    .bind(content)
                    .bind(created_at + offset)
                    .bind(&turn.id)
                    .execute(&mut *tx)
                    .await?;
            }
            added += 1;
        }
        if added > 0 {
            touch_conversation(&mut tx, conversation_id, now_ms()).await?;
        }
        tx.commit().await?;
        Ok(added)
    }

    pub async fn attempt(&self, attempt_id: &str) -> AppResult<TurnAttempt> {
        sqlx::query_as("SELECT * FROM turn_attempts WHERE id = ?")
            .bind(attempt_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("turn {attempt_id}")))
    }

    /// Moves an unknown-delivery turn to pending; false when it was not (or no longer) unknown.
    pub async fn claim_unknown_turn(&self, attempt_id: &str) -> AppResult<bool> {
        let claimed = sqlx::query("UPDATE turn_attempts SET state = ?, updated_at = ? WHERE id = ? AND state = ?")
            .bind(TurnState::Pending)
            .bind(now_ms())
            .bind(attempt_id)
            .bind(TurnState::UnknownDelivery)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(claimed == 1)
    }

    pub async fn set_turn_state(&self, attempt_id: &str, state: TurnState) -> AppResult<()> {
        sqlx::query("UPDATE turn_attempts SET state = ?, updated_at = ? WHERE id = ?")
            .bind(state)
            .bind(now_ms())
            .bind(attempt_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Records the terminal state and any (possibly partial) assistant text in one transaction.
    pub async fn finish_turn(
        &self,
        attempt_id: &str,
        state: TurnState,
        assistant_text: &str,
        error: Option<&str>,
    ) -> AppResult<(TurnAttempt, Option<Message>)> {
        debug_assert!(state.is_terminal());
        let mut tx = self.pool.begin().await?;
        let attempt: TurnAttempt = sqlx::query_as("SELECT * FROM turn_attempts WHERE id = ?")
            .bind(attempt_id)
            .fetch_one(&mut *tx)
            .await?;
        let now = now_ms();
        let assistant_message = if assistant_text.is_empty() {
            None
        } else {
            let message = Message {
                id: new_id(),
                conversation_id: attempt.conversation_id.clone(),
                role: Role::Assistant,
                content: assistant_text.to_owned(),
                provider_turn_id: None,
                created_at: now,
            };
            insert_message(&mut tx, &message).await?;
            Some(message)
        };
        let assistant_message_id = assistant_message.as_ref().map(|m| m.id.clone());
        sqlx::query("UPDATE turn_attempts SET state = ?, error = ?, assistant_message_id = ?, updated_at = ? WHERE id = ?")
            .bind(state)
            .bind(error)
            .bind(&assistant_message_id)
            .bind(now)
            .bind(attempt_id)
            .execute(&mut *tx)
            .await?;
        touch_conversation(&mut tx, &attempt.conversation_id, now).await?;
        tx.commit().await?;
        let attempt = TurnAttempt { state, error: error.map(str::to_owned), assistant_message_id, updated_at: now, ..attempt };
        Ok((attempt, assistant_message))
    }
}

impl Store {
    pub async fn settings(&self) -> AppResult<Settings> {
        let stored: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE id = 1").fetch_optional(&self.pool).await?;
        let Some(stored) = stored.and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok()) else {
            return Ok(Settings::default());
        };
        // Settings saved by an older version lack newer fields; those keep their defaults.
        let mut merged = serde_json::to_value(Settings::default()).map_err(|e| AppError::InvalidInput(e.to_string()))?;
        if let (Some(merged), Some(stored)) = (merged.as_object_mut(), stored.as_object()) {
            merged.extend(stored.clone());
        }
        let mut settings: Settings = serde_json::from_value(merged).unwrap_or_default();
        settings.shortcuts = crate::shortcuts::effective(&settings.shortcuts);
        Ok(settings)
    }

    pub async fn save_settings(&self, settings: &Settings) -> AppResult<()> {
        let json = serde_json::to_string(settings).map_err(|e| AppError::InvalidInput(e.to_string()))?;
        sqlx::query("INSERT INTO settings (id, value) VALUES (1, ?) ON CONFLICT (id) DO UPDATE SET value = excluded.value")
            .bind(json)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn provider_session(&self, conversation_id: &str, provider: ProviderKind) -> AppResult<Option<String>> {
        Ok(sqlx::query_scalar("SELECT provider_session_id FROM provider_bindings WHERE conversation_id = ? AND provider = ?")
            .bind(conversation_id)
            .bind(provider)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn bind_provider_session(&self, conversation_id: &str, provider: ProviderKind, session_id: &str) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO provider_bindings (conversation_id, provider, provider_session_id, created_at) VALUES (?, ?, ?, ?) \
             ON CONFLICT (conversation_id) DO UPDATE SET provider = excluded.provider, provider_session_id = excluded.provider_session_id",
        )
        .bind(conversation_id)
        .bind(provider)
        .bind(session_id)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Lines per searchable chunk of a profile document.
const CHUNK_LINES: usize = 30;

/// A ranked excerpt of a profile document.
pub struct DocumentHit {
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub body: String,
}

impl Store {
    pub async fn create_profile(&self, name: &str) -> AppResult<Profile> {
        let profile = Profile {
            id: new_id(),
            name: name.to_owned(),
            instructions: String::new(),
            project_id: None,
            provider: None,
            model: None,
            created_at: now_ms(),
        };
        sqlx::query("INSERT INTO profiles (id, name, created_at) VALUES (?, ?, ?)")
            .bind(&profile.id)
            .bind(&profile.name)
            .bind(profile.created_at)
            .execute(&self.pool)
            .await?;
        Ok(profile)
    }

    pub async fn update_profile(&self, profile: &Profile) -> AppResult<Profile> {
        let updated = sqlx::query("UPDATE profiles SET name = ?, instructions = ?, project_id = ?, provider = ?, model = ? WHERE id = ?")
            .bind(&profile.name)
            .bind(&profile.instructions)
            .bind(&profile.project_id)
            .bind(profile.provider)
            .bind(&profile.model)
            .bind(&profile.id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if updated == 0 {
            return Err(AppError::NotFound(format!("profile {}", profile.id)));
        }
        self.profile(&profile.id).await
    }

    pub async fn profile(&self, profile_id: &str) -> AppResult<Profile> {
        sqlx::query_as("SELECT * FROM profiles WHERE id = ?")
            .bind(profile_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("profile {profile_id}")))
    }

    pub async fn list_profiles(&self) -> AppResult<Vec<Profile>> {
        Ok(sqlx::query_as("SELECT * FROM profiles ORDER BY name").fetch_all(&self.pool).await?)
    }

    pub async fn delete_profile(&self, profile_id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM profiles WHERE id = ?").bind(profile_id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn set_conversation_profile(&self, conversation_id: &str, profile_id: Option<&str>) -> AppResult<Conversation> {
        sqlx::query("UPDATE conversations SET profile_id = ? WHERE id = ?").bind(profile_id).bind(conversation_id).execute(&self.pool).await?;
        self.conversation(conversation_id).await
    }

    /// Stores the document and indexes its text in line chunks.
    pub async fn add_profile_document(&self, profile_id: &str, path: &str, text: &str) -> AppResult<ProfileDocument> {
        let document = ProfileDocument { id: new_id(), profile_id: profile_id.to_owned(), path: path.to_owned(), created_at: now_ms() };
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO profile_documents (id, profile_id, path, created_at) VALUES (?, ?, ?, ?)")
            .bind(&document.id)
            .bind(&document.profile_id)
            .bind(&document.path)
            .bind(document.created_at)
            .execute(&mut *tx)
            .await?;
        let lines: Vec<&str> = text.lines().collect();
        for (index, chunk) in lines.chunks(CHUNK_LINES).enumerate() {
            let start_line = index * CHUNK_LINES + 1;
            sqlx::query("INSERT INTO document_chunks (body, document_id, start_line, end_line) VALUES (?, ?, ?, ?)")
                .bind(chunk.join("\n"))
                .bind(&document.id)
                .bind(i64::try_from(start_line).unwrap_or(i64::MAX))
                .bind(i64::try_from(start_line + chunk.len() - 1).unwrap_or(i64::MAX))
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(document)
    }

    pub async fn list_profile_documents(&self, profile_id: &str) -> AppResult<Vec<ProfileDocument>> {
        Ok(sqlx::query_as("SELECT * FROM profile_documents WHERE profile_id = ? ORDER BY created_at, id")
            .bind(profile_id)
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn remove_profile_document(&self, document_id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM profile_documents WHERE id = ?").bind(document_id).execute(&self.pool).await?;
        Ok(())
    }

    #[cfg(test)]
    pub async fn chunk_count(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM document_chunks").fetch_one(&self.pool).await.unwrap()
    }

    /// Best-matching chunks of `profile_id`'s documents for any of `terms`, best first.
    pub async fn search_profile_documents(&self, profile_id: &str, terms: &[String], limit: i64) -> AppResult<Vec<DocumentHit>> {
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        // Each term is quoted, so user text can never form FTS5 query syntax.
        let query = terms.iter().map(|term| format!("\"{}\"", term.replace('"', "\"\""))).collect::<Vec<_>>().join(" OR ");
        let rows: Vec<(String, i64, i64, String)> = sqlx::query_as(
            "SELECT d.path, c.start_line, c.end_line, c.body FROM document_chunks c \
             JOIN profile_documents d ON d.id = c.document_id \
             WHERE document_chunks MATCH ? AND d.profile_id = ? ORDER BY bm25(document_chunks) LIMIT ?",
        )
        .bind(query)
        .bind(profile_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(path, start, end, body)| DocumentHit {
                path,
                start_line: usize::try_from(start).unwrap_or_default(),
                end_line: usize::try_from(end).unwrap_or_default(),
                body,
            })
            .collect())
    }
}

async fn unseen<'a>(conn: &mut sqlx::SqliteConnection, conversation_id: &str, turns: &'a [ProviderTurn]) -> AppResult<Vec<&'a ProviderTurn>> {
    let local: HashSet<String> =
        sqlx::query_scalar("SELECT id FROM messages WHERE conversation_id = ?").bind(conversation_id).fetch_all(&mut *conn).await?.into_iter().collect();
    let imported: HashSet<String> =
        sqlx::query_scalar("SELECT provider_turn_id FROM messages WHERE conversation_id = ? AND provider_turn_id IS NOT NULL")
            .bind(conversation_id)
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect();
    Ok(turns
        .iter()
        .filter(|turn| {
            let sent_here = turn.client_id.as_ref().is_some_and(|id| local.contains(id));
            !sent_here && !imported.contains(&turn.id)
        })
        .collect())
}

async fn insert_conversation(
    conn: &mut sqlx::SqliteConnection,
    provider: ProviderKind,
    model: Option<String>,
    title: &str,
) -> AppResult<Conversation> {
    let now = now_ms();
    let conversation =
        Conversation { id: new_id(), title: title.to_owned(), provider, model, project_id: None, profile_id: None, created_at: now, updated_at: now };
    sqlx::query("INSERT INTO conversations (id, title, provider, model, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&conversation.id)
        .bind(&conversation.title)
        .bind(conversation.provider)
        .bind(&conversation.model)
        .bind(conversation.created_at)
        .bind(conversation.updated_at)
        .execute(conn)
        .await?;
    Ok(conversation)
}

async fn insert_message(tx: &mut sqlx::SqliteConnection, message: &Message) -> AppResult<()> {
    sqlx::query("INSERT INTO messages (id, conversation_id, role, content, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(&message.id)
        .bind(&message.conversation_id)
        .bind(message.role)
        .bind(&message.content)
        .bind(message.created_at)
        .execute(tx)
        .await?;
    Ok(())
}

async fn touch_conversation(tx: &mut sqlx::SqliteConnection, conversation_id: &str, now: i64) -> AppResult<()> {
    sqlx::query("UPDATE conversations SET updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(conversation_id)
        .execute(tx)
        .await?;
    Ok(())
}
