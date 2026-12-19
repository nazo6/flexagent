-- Configurable workspace-terminal lifetime and replay buffer capacity.
-- NULL keeps the built-in defaults (30 minutes / 256 KiB).
ALTER TABLE node_settings ADD COLUMN terminal_idle_timeout_secs INTEGER;
ALTER TABLE node_settings ADD COLUMN terminal_scrollback_bytes INTEGER;
