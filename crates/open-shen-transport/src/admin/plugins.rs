//! Admin's server plugin calls, each fanned out to the region's servers.

use std::time::Duration;

use tokio::task::JoinSet;

use super::router::broker_error;
use super::{AdminError, AdminRouter, Caller};
use crate::address::identity::{Region, Scope, ServerId, ServiceKind};
use crate::plugin::{MAX_CHANNEL_BYTES, MAX_PAYLOAD_BYTES, PluginTarget, admin_route};
use crate::proto::{PluginAdminOp, PluginAdminReq, PluginAdminRsp, PluginMessage};
use crate::wire::envelope::Context;

/// A reload compiles the plugin again, which a cold cache makes slow.
const PLUGIN_CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// What an operator's message carries as `from_plugin`.
pub const ADMIN_SENDER: &str = "admin";
/// Neither ever loads a plugin.
const HOSTLESS: [ServiceKind; 2] = [ServiceKind::Dbgate, ServiceKind::Admin];

/// One server's answer to a plugin call.
#[derive(Debug)]
pub struct ServerPlugins {
    pub kind: ServiceKind,
    pub server_id: ServerId,
    /// `Unavailable` for a server whose role loaded no plugin, so it serves no host.
    pub answer: Result<PluginAdminRsp, AdminError>,
}

impl AdminRouter {
    /// Asks every live server of the region that may host plugins, lowest kind and id first.
    pub async fn plugins(
        &self,
        caller: &Caller,
        region: Option<Region>,
        op: PluginAdminOp,
        plugin: &str,
    ) -> Result<Vec<ServerPlugins>, AdminError> {
        let scope = self.scope(region.as_ref());
        let asked = self.ask_hosts(&scope, op, plugin).await;
        let name = plugin_op_name(op, plugin);
        let outcome = match &asked {
            Ok(answers) => outcome(answers),
            Err(error) => error.to_string(),
        };
        self.write_line(caller, &name, &scope, None, None, outcome)
            .await;

        asked
    }

    /// Publishes `payload` to plugin `to` on every server of `kind`, or of every kind.
    ///
    /// Answers the servers it went to; a server not running `to` drops it.
    pub async fn send_plugin_message(
        &self,
        caller: &Caller,
        region: Option<Region>,
        kind: Option<ServiceKind>,
        message: PluginMessage,
    ) -> Result<usize, AdminError> {
        let scope = self.scope(region.as_ref());
        let name = format!("plugins_send {}", message.to_plugin);
        let sent = self.publish_to_hosts(&scope, kind, message).await;

        self.finish(caller, &name, &scope, None, sent).await
    }

    async fn ask_hosts(
        &self,
        scope: &Scope,
        op: PluginAdminOp,
        plugin: &str,
    ) -> Result<Vec<ServerPlugins>, AdminError> {
        let request = PluginAdminReq {
            op,
            plugin: plugin.to_owned(),
            ..PluginAdminReq::default()
        };
        // All at once, so one slow compile or silent host holds up only its own answer.
        let mut asking = JoinSet::new();
        for (kind, server_id) in self.hosts(scope, None).await? {
            let route = admin_route(scope, kind, server_id)
                .map_err(|error| AdminError::Internal(error.to_string()))?;
            let (broker, request) = (self.broker.clone(), request.clone());
            asking.spawn(async move {
                let context = Context::new_trace();
                let asked = broker
                    .request_with_timeout(&route, &request, &context, PLUGIN_CALL_TIMEOUT)
                    .await;
                let answer = asked.map_err(|error| broker_error(kind.label(), error));
                ServerPlugins { kind, server_id, answer }
            });
        }

        let mut answers = asking.join_all().await;
        answers.sort_by_key(|answer| (answer.kind as u8, answer.server_id));

        Ok(answers)
    }

    async fn publish_to_hosts(
        &self,
        scope: &Scope,
        kind: Option<ServiceKind>,
        mut message: PluginMessage,
    ) -> Result<usize, AdminError> {
        if message.channel.len() > MAX_CHANNEL_BYTES || message.payload.len() > MAX_PAYLOAD_BYTES {
            return Err(AdminError::BadArgument(format!(
                "The channel may hold {MAX_CHANNEL_BYTES} bytes and the payload \
                 {MAX_PAYLOAD_BYTES}."
            )));
        }

        message.from_plugin = ADMIN_SENDER.to_owned();
        let hosts = self.hosts(scope, kind).await?;
        for &(kind, server_id) in &hosts {
            let route = PluginTarget::Instance(kind, server_id)
                .message_route(scope)
                .map_err(|error| AdminError::Internal(error.to_string()))?;
            let published = self
                .broker
                .publish(&route, &message, &Context::new_trace())
                .await;
            published.map_err(|error| broker_error(kind.label(), error))?;
        }

        Ok(hosts.len())
    }

    /// The live servers of the region whose role can load plugins.
    async fn hosts(
        &self,
        scope: &Scope,
        kind: Option<ServiceKind>,
    ) -> Result<Vec<(ServiceKind, ServerId)>, AdminError> {
        let mut listed = self
            .servers(scope, kind.map_or(0, |kind| kind as u32))
            .await?;
        // Node lists itself only when asked for node servers.
        if kind.is_none() {
            listed.extend(self.servers(scope, ServiceKind::Node as u32).await?);
        }
        let mut hosts: Vec<(ServiceKind, ServerId)> = listed
            .iter()
            .filter_map(|server| {
                let kind = u8::try_from(server.kind)
                    .ok()
                    .and_then(ServiceKind::from_u8)?;
                Some((kind, ServerId::new(server.server_id)?))
            })
            .filter(|(kind, _)| !HOSTLESS.contains(kind))
            .collect();
        hosts.sort_by_key(|&(kind, id)| (kind as u8, id));
        hosts.dedup();

        Ok(hosts)
    }
}

/// The call's name in audit rows.
pub fn plugin_op_name(op: PluginAdminOp, plugin: &str) -> String {
    match op {
        PluginAdminOp::LIST => "plugins_list".to_owned(),
        PluginAdminOp::ENABLE => format!("plugins_enable {plugin}"),
        PluginAdminOp::DISABLE => format!("plugins_disable {plugin}"),
        PluginAdminOp::RELOAD => format!("plugins_reload {plugin}"),
        unknown => format!("plugins_op_{} {plugin}", unknown.0),
    }
}

/// The audit row's outcome: ok, or how many servers failed.
fn outcome(answers: &[ServerPlugins]) -> String {
    let failed = answers
        .iter()
        .filter(|answer| match &answer.answer {
            Ok(rsp) => rsp.result == crate::proto::PluginAdminResult::FAILED,
            Err(AdminError::Unavailable(_)) => false,
            Err(_) => true,
        })
        .count();

    match failed {
        0 => "ok".to_owned(),
        failed => format!("{failed} of {} servers failed", answers.len()),
    }
}
