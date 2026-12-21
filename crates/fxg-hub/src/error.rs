//! Error types for `fxg-hub`.

/// Hub startup and runtime errors.
#[derive(Debug, thiserror::Error)]
pub enum HubError {
    /// Database error (fxg-db)
    #[error("database error: {0}")]
    Db(#[from] fxg_db::DbError),
    /// Filesystem / I/O error
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Configuration file error (fxg-protocol)
    #[error("config error: {0}")]
    Config(#[from] fxg_protocol::config::ConfigError),
    /// Socket bind failure, etc.
    #[error("hub error: {0}")]
    Hub(String),
    /// The secret ID or value is invalid
    #[error("invalid secret: {0}")]
    SecretInvalid(String),
    /// Plugin manifest / filesystem payload is invalid
    #[error("invalid plugin: {0}")]
    PluginInvalid(String),
    /// Plugin is not installed, disabled, or has no active contribution
    #[error("plugin not found: {0}")]
    PluginNotFound(String),
    /// Plugin is installed but lacks the capability required for this operation
    #[error("plugin is not allowed to do this: {0}")]
    PluginForbidden(String),
    /// A plugin worker RPC call failed
    #[error("plugin RPC failed: {0}")]
    PluginRpc(String),
}
