-- Set on messages copied from turns made in the provider's own client, so a refresh never imports one twice.
ALTER TABLE messages ADD COLUMN provider_turn_id TEXT;

CREATE UNIQUE INDEX messages_by_provider_turn ON messages (conversation_id, provider_turn_id, role) WHERE provider_turn_id IS NOT NULL;
