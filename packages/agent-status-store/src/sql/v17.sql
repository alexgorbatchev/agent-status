-- Every environment that supplied a session. agents.environment_id is the one running it last.
CREATE TABLE IF NOT EXISTS agent_environments (
    agent_id       TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
    PRIMARY KEY (agent_id, environment_id)
) WITHOUT ROWID;
INSERT OR IGNORE INTO agent_environments SELECT id, environment_id FROM agents;
CREATE INDEX IF NOT EXISTS idx_agents_session ON agents(harness, session_id);
CREATE INDEX IF NOT EXISTS idx_agent_environments_environment ON agent_environments(environment_id);
