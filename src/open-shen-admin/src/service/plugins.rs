//! The plugin calls: list, enable, disable, reload and send, each fanned out by the router.

use open_shen_admin_api::v1;
use open_shen_transport::admin::{AdminError, AdminNode, ServerPlugins, plugin_op_name};
use open_shen_transport::proto::{
    PluginAdminOp, PluginAdminResult, PluginMessage, PluginRunState, PluginStatus,
};
use open_shen_transport::{Region, ServiceKind};
use tonic::{Request, Response, Status};

use super::{Admin, bad, convert};

impl Admin {
    pub(super) async fn plugin_call<T>(
        &self,
        request: &Request<T>,
        region: Option<Region>,
        node: AdminNode,
        op: PluginAdminOp,
        plugin: &str,
    ) -> Result<Response<v1::PluginsReply>, Status> {
        let name = plugin_op_name(op, plugin);
        let call = self
            .check(request, &name, region.as_ref(), None, &[node.node()])
            .await?;
        let answers = self.router.plugins(&call.caller, region, op, plugin).await;

        let servers = answers
            .map_err(|error| bad(error, self.locale))?
            .into_iter()
            .map(server_plugins);

        Ok(Response::new(v1::PluginsReply {
            servers: servers.collect(),
        }))
    }

    pub(super) async fn plugin_request(
        &self,
        request: Request<v1::PluginRequest>,
        node: AdminNode,
        op: PluginAdminOp,
    ) -> Result<Response<v1::PluginsReply>, Status> {
        let region = convert::region(&request.get_ref().region, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let plugin = request.get_ref().plugin.clone();

        self.plugin_call(&request, region, node, op, &plugin).await
    }

    pub(super) async fn plugin_message(
        &self,
        request: Request<v1::SendPluginMessageRequest>,
    ) -> Result<Response<v1::SendPluginMessageReply>, Status> {
        let asked = request.get_ref();
        let region =
            convert::region(&asked.region, self.locale).map_err(|error| bad(error, self.locale))?;
        let kind = convert::server_kind(&asked.kind, self.locale)
            .map_err(|error| bad(error, self.locale))?;
        let kind = u8::try_from(kind).ok().and_then(ServiceKind::from_u8);
        let message = PluginMessage {
            to_plugin: asked.plugin.clone(),
            channel: asked.channel.clone(),
            payload: asked.payload.clone(),
            ..PluginMessage::default()
        };
        let op = format!("plugins_send {}", asked.plugin);
        let node = AdminNode::PluginSend.node();
        let call = self
            .check(&request, &op, region.as_ref(), None, &[node])
            .await?;
        let sent = self
            .router
            .send_plugin_message(&call.caller, region, kind, message)
            .await;

        let servers = sent.map_err(|error| bad(error, self.locale))?;
        let servers = u32::try_from(servers).unwrap_or(u32::MAX);

        Ok(Response::new(v1::SendPluginMessageReply { servers }))
    }
}

/// A server running no plugins serves no host, so its silence reads as nothing loaded.
fn server_plugins(answer: ServerPlugins) -> v1::ServerPlugins {
    let mut server = v1::ServerPlugins {
        kind: answer.kind.label().to_owned(),
        id: answer.server_id.get(),
        ..v1::ServerPlugins::default()
    };
    match answer.answer {
        Ok(answered) => {
            server.loaded = answered.result != PluginAdminResult::NOT_LOADED;
            server.error = answered.error;
            server.plugins = answered.plugins.into_iter().map(plugin_info).collect();
        }
        Err(AdminError::Unavailable(_)) => {}
        Err(error) => server.error = error.to_string(),
    }

    server
}

fn plugin_info(status: PluginStatus) -> v1::PluginInfo {
    let state = match status.state {
        PluginRunState::DISABLED => "disabled",
        PluginRunState::FAULTED => "faulted",
        _ => "running",
    };
    let filesystem = status.filesystem.into_iter().map(|mount| v1::PluginMount {
        path: mount.path,
        mount: mount.mount,
        write: mount.write,
    });

    v1::PluginInfo {
        id: status.id,
        version: status.version,
        sha256: status.sha256,
        grants: status.grants,
        filesystem: filesystem.collect(),
        network: status.network,
        env: status.env,
        state: state.to_owned(),
        faults: status.faults,
    }
}
