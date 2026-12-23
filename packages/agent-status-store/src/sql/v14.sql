-- Outlives the telemetry row: retention deletes events, and a later replay must still be recognized.
CREATE TABLE IF NOT EXISTS event_sources (
    agent_id    TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    subagent_id TEXT NOT NULL,
    source_id   TEXT NOT NULL,
    revision    TEXT,
    event_id    INTEGER NOT NULL,
    usage_json  TEXT,
    cost_usd    REAL NOT NULL DEFAULT 0,
    PRIMARY KEY (agent_id, subagent_id, source_id)
) WITHOUT ROWID;
