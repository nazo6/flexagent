-- Session organization (archive / pin) metadata.
--
-- Design: docs/proposals/2026-11-28-session-management-overhaul.md
--
-- Archive and pin are how the user *organizes* a list, not part of the session's
-- execution history. Keeping them in `session_events` made them unavailable
-- while the owning node was offline and made every list click advance
-- `node_seq`. They therefore live in their own sparse table, like `drafts`.
--
-- The hub is the only writer (the node has no client-facing surface), but the
-- table exists in both DBs because both roles share one schema.
CREATE TABLE session_organization (
    session_id  TEXT PRIMARY KEY REFERENCES sessions(session_id) ON DELETE CASCADE,
    archived_at INTEGER,                          -- NULL = active
    pinned_at   INTEGER,                          -- NULL = not pinned
    updated_at  INTEGER NOT NULL,
    -- An archived session is never pinned at the same time.
    CHECK (archived_at IS NULL OR pinned_at IS NULL)
);

CREATE INDEX idx_session_org_archived
    ON session_organization(archived_at DESC, session_id ASC)
 WHERE archived_at IS NOT NULL;

CREATE INDEX idx_session_org_pinned
    ON session_organization(pinned_at DESC, session_id ASC)
 WHERE pinned_at IS NOT NULL;

-- Carry over the projection the node/hub had before this migration.
INSERT INTO session_organization (session_id, archived_at, pinned_at, updated_at)
SELECT session_id, archived_at, NULL, archived_at
  FROM sessions
 WHERE archived_at IS NOT NULL;

ALTER TABLE sessions DROP COLUMN archived_at;
