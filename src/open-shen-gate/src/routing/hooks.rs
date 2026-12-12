//! Where a session meets its plugins: events, the token check and both packet hooks.

use std::sync::Arc;

use bytes::Bytes;
use open_shen_plugin_host::wit::events::SessionToken;
use open_shen_plugin_host::wit::packets::Direction;
use open_shen_plugin_host::{Sent, SessionRef};
use open_shen_proto::{MessageKind, Packet, Version};
use open_shen_transport::tunnel::FrameFlags;
use open_shen_types::{ClientSeq, CloseReason, Uid};

use crate::plugin::{GatePlugins, Kept};
use crate::routing::{Routing, RoutingDeps, forward};
use crate::session::Flush;
use crate::session::inbound::ClientHead;
use crate::session::outbound::Outbound;
use crate::session::table::SessionHandle;

/// A packet a plugin injects has no client head of its own.
const INJECTED: ClientHead = ClientHead { seq: ClientSeq::NONE, sent_ms: None, rtt_ms: None };

impl RoutingDeps {
    pub fn with_plugins(self, plugins: Option<Arc<GatePlugins>>) -> Self {
        Self { plugins, ..self }
    }
}

impl Routing {
    pub(crate) fn raise_opened(&self, handle: &SessionHandle) {
        if let Some(plugins) = &self.deps.plugins {
            plugins.session_opened(session_id(handle), address(handle));
        }
    }

    pub(crate) fn raise_version_detected(&self, handle: &SessionHandle, version: Version) {
        if let Some(plugins) = &self.deps.plugins {
            plugins.version_detected(session_id(handle), version.name());
        }
    }

    pub(super) fn raise_logged_in(&self, handle: &SessionHandle) {
        if let (Some(plugins), Some(uid)) = (&self.deps.plugins, handle.uid.get()) {
            plugins.logged_in(session_id(handle), uid.0);
        }
    }

    pub(super) fn raise_closed(&self, handle: &SessionHandle) {
        if let Some(plugins) = &self.deps.plugins {
            plugins.closed(session_ref(handle));
        }
    }

    /// A plugin's reason to refuse the session found as `uid`.
    pub(super) fn token_denied(&self, handle: &SessionHandle, uid: Uid) -> Option<String> {
        let plugins = self.deps.plugins.as_ref()?;
        let token = SessionToken {
            session: session_id(handle),
            uid: uid.0,
            account_id: handle
                .account
                .get()
                .map_or_else(String::new, |account| account.0.to_string()),
            address: address(handle),
        };

        plugins.token_denied(&token)
    }

    pub(super) fn hook_client_packet(
        &mut self,
        plugins: &GatePlugins,
        packet: Packet,
        head: ClientHead,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        let kind = packet.kind();
        if !plugins.hears(Direction::ToServer, kind) {
            return self.route_client_packet(packet, head, out);
        }

        let mut body = Vec::new();
        packet.encode_base(&mut body);
        let session = session_ref(out.handle());
        let (kept, sent) = plugins.hook(Direction::ToServer, session, kind, &body);
        let kept = match kept {
            Kept::Passed => Some(packet),
            Kept::Replaced(replaced) => Some(replaced),
            Kept::Dropped => None,
        };

        let closed = kept.and_then(|packet| self.route_client_packet(packet, head, out));
        closed.or_else(|| self.deliver_sent(sent, out))
    }

    pub(super) fn hook_frame(
        &mut self,
        plugins: &GatePlugins,
        kind: MessageKind,
        client_seq: ClientSeq,
        body: &Bytes,
        flags: FrameFlags,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        if !plugins.hears(Direction::ToClient, kind) {
            forward::to_client(out, kind, client_seq, body, flags);
            return None;
        }

        let session = session_ref(out.handle());
        let (kept, sent) = plugins.hook(Direction::ToClient, session, kind, body);
        match kept {
            Kept::Passed => forward::to_client(out, kind, client_seq, body, flags),
            Kept::Replaced(packet) => {
                forward::packet_to_client(out, &packet, client_seq, Flush::after(flags));
            }
            Kept::Dropped => {}
        }

        self.deliver_sent(sent, out)
    }

    /// Injected packets skip the gate's hooks: they come from one already.
    fn deliver_sent(&mut self, sent: Vec<Sent>, out: &mut Outbound<'_>) -> Option<CloseReason> {
        for sent in sent {
            match sent {
                Sent::ToClient(packet) => {
                    forward::packet_to_client(out, &packet, ClientSeq::NONE, Flush::Now);
                }
                Sent::ToServer(packet) => {
                    if let Some(reason) = self.route_client_packet(packet, INJECTED, out) {
                        return Some(reason);
                    }
                }
            }
        }

        None
    }
}

fn session_id(handle: &SessionHandle) -> u64 {
    u64::from(handle.id.get())
}

/// The player once the token step found one.
fn session_ref(handle: &SessionHandle) -> SessionRef {
    SessionRef {
        session: session_id(handle),
        uid: handle.uid.get().map(|uid| uid.0),
    }
}

/// The client's IP without its port.
fn address(handle: &SessionHandle) -> String {
    handle.peer().ip().to_string()
}
