-- Outlives the telemetry row: retention deletes events, and a later replay must still be recognized.
CREATE TABLE IF NOT EXISTS event_sources (
    agent_id    TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    subagent_id TEXT NOT NULL,
    source_id   TEXT NOT NULL,
    revision    TEXT,
    event_id    INTEGER NOT NULL,
    usage_json  TEXT,
    cost_usd    REAL NOT NULL DEFAULT 0,
    -- Usage observations this event added, so an edit can take them back.
    observations_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (agent_id, subagent_id, source_id)
) WITHOUT ROWID;

-- Revisions replaced by a later one. Revisions have no order, so a resent old one is recognized here.
CREATE TABLE IF NOT EXISTS superseded_revisions (
    agent_id    TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    subagent_id TEXT NOT NULL,
    source_id   TEXT NOT NULL,
    revision    TEXT NOT NULL,
    PRIMARY KEY (agent_id, subagent_id, source_id, revision)
) WITHOUT ROWID;
