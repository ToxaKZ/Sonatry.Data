CREATE TABLE IF NOT EXISTS store_metadata (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    created_at TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    payload TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS tracks (
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    payload TEXT NOT NULL,
    PRIMARY KEY (session_id, id)
);
CREATE TABLE IF NOT EXISTS segments (
    segment_id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    session_id TEXT NOT NULL,
    track_id TEXT NOT NULL,
    start_us INTEGER NOT NULL CHECK (start_us >= 0),
    end_us INTEGER NOT NULL CHECK (end_us > start_us),
    is_current INTEGER NOT NULL,
    payload TEXT NOT NULL,
    PRIMARY KEY (segment_id, revision),
    FOREIGN KEY (session_id, track_id) REFERENCES tracks(session_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS segments_current_id ON segments(segment_id) WHERE is_current = 1;
CREATE INDEX IF NOT EXISTS segments_timeline ON segments(session_id, is_current, start_us, track_id, segment_id);
CREATE TABLE IF NOT EXISTS artifacts (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    scope_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    processor_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    payload TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS artifacts_scope ON artifacts(scope_id, kind, created_at, id);
CREATE INDEX IF NOT EXISTS artifacts_latest ON artifacts(session_id, scope_id, kind, version DESC);
CREATE TABLE IF NOT EXISTS artifact_sources (
    artifact_id TEXT NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
    segment_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('primary', 'context')),
    PRIMARY KEY (artifact_id, segment_id, revision, role),
    FOREIGN KEY (segment_id, revision) REFERENCES segments(segment_id, revision) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS artifact_sources_reference ON artifact_sources(segment_id, revision, role, artifact_id);
CREATE TABLE IF NOT EXISTS documents (
    scope_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    id TEXT NOT NULL,
    session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision > 0),
    payload TEXT NOT NULL,
    PRIMARY KEY (scope_id, kind, id)
);
CREATE INDEX IF NOT EXISTS documents_scope ON documents(scope_id, kind, session_id, id);
CREATE TABLE IF NOT EXISTS audio_chunks (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL,
    track_id TEXT NOT NULL,
    start_frame INTEGER NOT NULL CHECK (start_frame >= 0),
    frame_count INTEGER NOT NULL CHECK (frame_count > 0),
    byte_length INTEGER NOT NULL CHECK (byte_length > 0),
    relative_path TEXT NOT NULL UNIQUE,
    FOREIGN KEY (session_id, track_id) REFERENCES tracks(session_id, id) ON DELETE CASCADE,
    UNIQUE (session_id, track_id, start_frame)
);
CREATE TABLE IF NOT EXISTS changes (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    session_id TEXT,
    payload TEXT NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS segment_search USING fts5(
    segment_id UNINDEXED, session_id UNINDEXED, text,
    tokenize = 'unicode61'
);
