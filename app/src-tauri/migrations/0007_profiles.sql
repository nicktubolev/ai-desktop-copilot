CREATE TABLE profiles (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    instructions TEXT NOT NULL DEFAULT '',
    project_id TEXT REFERENCES projects (id) ON DELETE SET NULL,
    provider TEXT,
    model TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE profile_documents (
    id TEXT PRIMARY KEY NOT NULL,
    profile_id TEXT NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

-- Searchable line ranges of each profile document's extracted text.
CREATE VIRTUAL TABLE document_chunks USING fts5 (
    body,
    document_id UNINDEXED,
    start_line UNINDEXED,
    end_line UNINDEXED
);

-- Also runs for rows removed by the profile cascade.
CREATE TRIGGER profile_documents_drop_chunks AFTER DELETE ON profile_documents BEGIN
    DELETE FROM document_chunks WHERE document_id = old.id;
END;

ALTER TABLE conversations ADD COLUMN profile_id TEXT REFERENCES profiles (id) ON DELETE SET NULL;
