-- Hub-owned deletion tombstones for sessions whose executing node can no longer
-- record a `SessionDeleted` event (a terminated ephemeral VM).
--
-- `sessions.deleted_at` is derived from the event log and is reset by
-- `rebuild_projections`. This column is hub-owned metadata (like
-- `session_organization`) and must survive projection rebuilds so a deleted
-- ephemeral session cannot reappear.
ALTER TABLE sessions ADD COLUMN hub_deleted_at INTEGER;

CREATE INDEX idx_sessions_hub_deleted
    ON sessions(hub_deleted_at)
 WHERE hub_deleted_at IS NOT NULL;
