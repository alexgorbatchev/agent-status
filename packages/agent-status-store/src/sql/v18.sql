-- What a T3 Code thread recorded of the work in each native session. It is part of the thread's
-- totals only while is_counted, which ends when the native session itself is stored.
CREATE TABLE IF NOT EXISTS linked_sessions (
    agent_id   TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    harness    TEXT NOT NULL,
    session_id TEXT NOT NULL,
    usage_json TEXT,
    cost_usd   REAL NOT NULL DEFAULT 0,
    is_counted INTEGER NOT NULL,
    PRIMARY KEY (agent_id, harness, session_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_linked_sessions_native ON linked_sessions(harness, session_id);
