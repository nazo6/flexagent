-- Hub-installed plugins (hub.db only; never synced to nodes) and their private
-- key-value storage. Plugin UI assets live under <data>/hub/plugins/<id>/.
CREATE TABLE plugins (
    id TEXT PRIMARY KEY,
    manifest_json TEXT NOT NULL,
    granted_permissions_json TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    installed_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE plugin_kv (
    plugin_id TEXT NOT NULL REFERENCES plugins(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (plugin_id, key)
);
