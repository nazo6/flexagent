//! `fxg service` command-line arguments.

use anyhow::{Context, Result, bail};
use usage::Args;

use crate::service::{ServiceAction, ServiceScope};

/// `fxg service <action> [all|node|hub]`
#[derive(Debug, Args)]
pub struct ServiceArgs {
    /// Action: install | uninstall
    action: String,
    /// Target: all (default), node, or hub
    target: Option<String>,
}

impl ServiceArgs {
    fn parse_args(&self) -> Result<(ServiceAction, ServiceScope)> {
        let action = match self.action.as_str() {
            "install" => ServiceAction::Install,
            "uninstall" => ServiceAction::Uninstall,
            other => bail!("unknown action: {other} (install | uninstall)"),
        };
        let scope = match self.target.as_deref() {
            None | Some("all") => ServiceScope::All,
            Some("node") => ServiceScope::Node,
            Some("hub") => ServiceScope::Hub,
            Some(other) => bail!("unknown target: {other} (all | node | hub)"),
        };
        Ok((action, scope))
    }
}

impl usage::RunAsync for ServiceArgs {
    type Output = Result<()>;

    async fn run_async(self) -> Self::Output {
        let (action, scope) = self.parse_args()?;
        crate::service::run(action, scope)
            .await
            .context("service command failed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_args_default_to_all() {
        let args = ServiceArgs {
            action: "install".to_owned(),
            target: None,
        };
        assert_eq!(
            args.parse_args().unwrap(),
            (ServiceAction::Install, ServiceScope::All)
        );

        let args_all = ServiceArgs {
            action: "uninstall".to_owned(),
            target: Some("all".to_owned()),
        };
        assert_eq!(
            args_all.parse_args().unwrap(),
            (ServiceAction::Uninstall, ServiceScope::All)
        );

        let args_node = ServiceArgs {
            action: "install".to_owned(),
            target: Some("node".to_owned()),
        };
        assert_eq!(
            args_node.parse_args().unwrap(),
            (ServiceAction::Install, ServiceScope::Node)
        );

        let args_hub = ServiceArgs {
            action: "install".to_owned(),
            target: Some("hub".to_owned()),
        };
        assert_eq!(
            args_hub.parse_args().unwrap(),
            (ServiceAction::Install, ServiceScope::Hub)
        );
    }
}
