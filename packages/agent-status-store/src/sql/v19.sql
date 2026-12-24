-- Version 14 did not identify the events stored before it. An import of their session has to replace
-- what they added to its totals, which outlives the events.
UPDATE agents SET has_unsourced=1 WHERE tokens_total > COALESCE((
        SELECT SUM(COALESCE(json_extract(usage_json,'$.total'),0)) FROM event_sources WHERE agent_id=agents.id
    ),0)
    OR id IN (
        SELECT agent_id FROM telemetry_events
        WHERE event_type NOT IN ('run_started','run_exited') AND id NOT IN (SELECT event_id FROM event_sources)
    );
