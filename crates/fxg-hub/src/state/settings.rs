//! Server settings, secrets and project profiles.

use crate::api::ClientInfo;
use fxg_protocol::SecretId;
use fxg_protocol::settings::{
    ConfigSource, HubBootstrapView, HubSettingsSnapshot, SecretsResponse, SourcedValue,
    UpdateHubSettingsRequest, UpsertSecretRequest, sourced_bool, sourced_list, sourced_option,
    sourced_string,
};

use crate::error::HubError;

use super::HubState;

impl HubState {
    /// Builds the typed settings snapshot exposed by `GET /api/v1/hub/settings`.
    pub async fn hub_settings_snapshot(&self) -> Result<HubSettingsSnapshot, HubError> {
        let settings = self.db().ensure_hub_settings().await?;
        let config = match fxg_protocol::config::HubConfig::load_from_path(
            &self.inner.options.paths.config_path(),
            &fxg_protocol::config::process_env,
        ) {
            Ok(config) => config,
            Err(err) => {
                tracing::warn!("failed to read hub.toml for the settings view: {err}");
                fxg_protocol::config::HubConfig::default()
            }
        };
        let env = fxg_protocol::config::process_env;
        let data_dir_source = if env(fxg_protocol::paths::ENV_FXG_HOME).is_some() {
            ConfigSource::Env
        } else {
            ConfigSource::Default
        };
        let data_dir = SourcedValue::new(
            self.inner
                .options
                .paths
                .data_dir()
                .to_string_lossy()
                .into_owned(),
            data_dir_source.clone(),
            (data_dir_source == ConfigSource::Env)
                .then(|| fxg_protocol::paths::ENV_FXG_HOME.to_owned()),
        );
        let listen_addr = sourced_string(
            &env,
            self.inner.options.listen_addr.clone(),
            fxg_protocol::config::env_keys::HUB_LISTEN_ADDR,
            config.listen_addr.clone(),
            "listen_addr",
            Some(fxg_protocol::config::HubConfig::DEFAULT_LISTEN_ADDR),
            Some("--listen"),
        );
        let allowed_hosts = sourced_list(
            &env,
            self.inner.options.allowed_hosts.clone(),
            fxg_protocol::config::env_keys::HUB_ALLOWED_HOSTS,
            &config.allowed_hosts,
            "allowed_hosts",
        );
        let allowed_origins = sourced_list(
            &env,
            self.inner.options.allowed_origins.clone(),
            fxg_protocol::config::env_keys::HUB_ALLOWED_ORIGINS,
            &config.allowed_origins,
            "allowed_origins",
        );
        let log = &self.inner.options.log;
        let log_level = sourced_string(
            &env,
            log.level.clone().unwrap_or_else(|| "info".to_owned()),
            fxg_protocol::config::env_keys::LOG_LEVEL,
            config.log.level.clone(),
            "log.level",
            Some("info"),
            Some("--log-level"),
        );
        let log_file = sourced_option(
            &env,
            log.file.clone().filter(|value| value != "-"),
            fxg_protocol::config::env_keys::LOG_FILE,
            config.log.file.clone(),
            "log.file",
            Some("--log-file"),
        );
        let log_format = sourced_string(
            &env,
            log.format.clone().unwrap_or_else(|| "text".to_owned()),
            fxg_protocol::config::env_keys::LOG_FORMAT,
            config.log.format.clone(),
            "log.format",
            Some("text"),
            Some("--log-format"),
        );
        let log_no_color = sourced_bool(
            &env,
            log.no_color,
            fxg_protocol::config::env_keys::LOG_NO_COLOR,
            config.log.no_color,
            "log.no_color",
            false,
            Some("--no-color"),
        );
        Ok(HubSettingsSnapshot {
            bootstrap: HubBootstrapView {
                data_dir,
                listen_addr,
                allowed_hosts,
                allowed_origins,
                log_level,
                log_file,
                log_format,
                log_no_color,
            },
            hub: settings,
        })
    }

    /// Updates hub settings, reloads the VAPID subject, and records an audit entry.
    pub async fn update_hub_settings(
        &self,
        request: &UpdateHubSettingsRequest,
        client: &ClientInfo,
    ) -> Result<HubSettingsSnapshot, HubError> {
        let settings = self.db().update_hub_settings(request).await?;
        self.push().set_subject(settings.vapid_subject.as_deref());
        self.record_audit(
            fxg_db::audit::actions::SETTINGS_UPDATE,
            client,
            None,
            serde_json::json!({
                "section": "hub",
                "revision": settings.revision,
            }),
        )
        .await;
        self.hub_settings_snapshot().await
    }

    /// Lists hub-owned secret metadata.
    pub async fn hub_secrets(&self) -> Result<SecretsResponse, HubError> {
        Ok(SecretsResponse {
            secrets: fxg_db::secrets::list_secrets(self.db(), &self.inner.options.paths).await?,
        })
    }

    /// Stores a hub-owned secret and records an audit entry.
    pub async fn upsert_hub_secret(
        &self,
        id: &SecretId,
        request: &UpsertSecretRequest,
        client: &ClientInfo,
    ) -> Result<SecretsResponse, HubError> {
        let secrets =
            fxg_db::secrets::upsert_secret(self.db(), &self.inner.options.paths, id, request)
                .await?;
        self.record_audit(
            fxg_db::audit::actions::SECRET_MANAGE,
            client,
            None,
            serde_json::json!({
                "action": "upsert",
                "secret_id": id.as_str(),
            }),
        )
        .await;
        Ok(SecretsResponse { secrets })
    }

    /// Deletes a hub-owned secret and records an audit entry.
    pub async fn delete_hub_secret(
        &self,
        id: &SecretId,
        client: &ClientInfo,
    ) -> Result<SecretsResponse, HubError> {
        let secrets =
            fxg_db::secrets::delete_secret(self.db(), &self.inner.options.paths, id).await?;
        self.record_audit(
            fxg_db::audit::actions::SECRET_MANAGE,
            client,
            None,
            serde_json::json!({
                "action": "delete",
                "secret_id": id.as_str(),
            }),
        )
        .await;
        Ok(SecretsResponse { secrets })
    }
}
