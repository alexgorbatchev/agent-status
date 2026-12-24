-- Every environment that supplied a session. agents.environment_id is the one running it last.
CREATE TABLE IF NOT EXISTS agent_environments (
    agent_id       TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
    -- The run_started frame of a process that has the session open here while another
    -- environment runs it. Empty once the process here is known to have closed the session.
    open_frame     TEXT,
    PRIMARY KEY (agent_id, environment_id)
) WITHOUT ROWID;
INSERT OR IGNORE INTO agent_environments(agent_id, environment_id) SELECT id, environment_id FROM agents;
CREATE INDEX IF NOT EXISTS idx_agents_session ON agents(harness, session_id);
CREATE INDEX IF NOT EXISTS idx_agent_environments_environment ON agent_environments(environment_id);
-- Each environment keeps its own focus credential, so continuing a session cannot release another's.
CREATE TABLE agent_focus_tokens_new (
    agent_id       TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
    token_id       TEXT NOT NULL REFERENCES ingest_tokens(id),
    PRIMARY KEY (agent_id, environment_id)
);
INSERT INTO agent_focus_tokens_new
    SELECT f.agent_id, a.environment_id, f.token_id FROM agent_focus_tokens f JOIN agents a ON a.id = f.agent_id;
DROP TABLE agent_focus_tokens;
ALTER TABLE agent_focus_tokens_new RENAME TO agent_focus_tokens;
-- Child sessions name themselves as a subagent and used to be stored as one of their own.
UPDATE agents SET active_subagents = NULL, subagent_count = MAX(subagent_count - 1, 0)
    WHERE instr(COALESCE(active_subagents, ''), '"id":"' || session_id || '"') > 0
        OR EXISTS (SELECT 1 FROM telemetry_events t WHERE t.agent_id = agents.id AND t.subagent_id = agents.session_id);
