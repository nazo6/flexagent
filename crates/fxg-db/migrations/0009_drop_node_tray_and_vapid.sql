-- The OS tray and the node-direct Web Push are gone: the hub is the only
-- client surface and the only Web Push sender. Their `node_settings` columns
-- are dead, so drop them (SQLite 3.35+ supports DROP COLUMN).
ALTER TABLE node_settings DROP COLUMN tray;
ALTER TABLE node_settings DROP COLUMN vapid_subject;
