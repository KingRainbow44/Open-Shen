//! Where a session meets its plugins: events, the token check and both packet hooks.

use std::sync::Arc;

use bytes::Bytes;
use open_shen_plugin_host::wit::events::SessionToken;
use open_shen_plugin_host::wit::packets::Direction;
use open_shen_plugin_host::{Kept, Sent, SessionRef};
use open_shen_proto::{MessageKind, Packet, Version};
use open_shen_transport::tunnel::FrameFlags;
use open_shen_types::{ClientSeq, CloseReason, Retcode, Uid};

use crate::plugin::GatePlugins;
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

    /// Raised once the game accepts a fresh login, not when the gate forwards it.
    fn raise_logged_in(&mut self, handle: &SessionHandle, kind: MessageKind, body: &[u8]) {
        if !self.login_unanswered || kind != MessageKind::PlayerLoginRsp {
            return;
        }

        self.login_unanswered = false;
        let accepted = matches!(
            Packet::decode_base(kind, body),
            Ok(Packet::PlayerLoginRsp(rsp)) if rsp.retcode == Retcode::SUCC.0
        );
        if let (true, Some(plugins), Some(uid)) = (accepted, &self.deps.plugins, handle.uid.get()) {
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

    /// The plugins when one of them hooks `kind` going `direction`.
    pub(super) fn hooking(
        &self,
        direction: Direction,
        kind: MessageKind,
    ) -> Option<Arc<GatePlugins>> {
        let plugins = self.deps.plugins.as_ref()?;

        plugins.hears(direction, kind).then(|| Arc::clone(plugins))
    }

    pub(super) fn hook_client_packet(
        &mut self,
        plugins: &GatePlugins,
        packet: Packet,
        head: ClientHead,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        let (kept, sent) = to_server_hooks(plugins, packet, None, out.handle());
        let closed = kept.and_then(|packet| self.route_client_packet(packet, head, out));

        closed.or_else(|| self.deliver_sent(Some(plugins), sent, out))
    }

    pub(super) fn on_game_frame(
        &mut self,
        kind: MessageKind,
        client_seq: ClientSeq,
        body: &Bytes,
        flags: FrameFlags,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        self.raise_logged_in(out.handle(), kind, body);
        let Some(plugins) = self.hooking(Direction::ToClient, kind) else {
            forward::to_client(out, kind, client_seq, body, flags);
            return None;
        };

        let session = session_ref(out.handle());
        let (kept, sent) = plugins.hook(Direction::ToClient, session, kind, body, None);
        match kept {
            Kept::Passed => forward::to_client(out, kind, client_seq, body, flags),
            Kept::Replaced(packet) => {
                forward::packet_to_client(out, &packet, client_seq, Flush::after(flags));
            }
            Kept::Dropped => {}
        }

        self.deliver_sent(Some(&plugins), sent, out)
    }

    /// Sends what hooks sent, an injection through the other plugins' to-server hooks first.
    ///
    /// With no `plugins`, injections skip the hooks.
    fn deliver_sent(
        &mut self,
        plugins: Option<&GatePlugins>,
        sent: Vec<(usize, Sent)>,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        for (sender, sent) in sent {
            let closed = match (sent, plugins) {
                (Sent::ToClient(packet), _) => {
                    forward::packet_to_client(out, &packet, ClientSeq::NONE, Flush::Now);
                    None
                }
                (Sent::ToServer(packet), Some(plugins)) => {
                    self.hook_injected(plugins, sender, packet, out)
                }
                (Sent::ToServer(packet), None) => self.route_client_packet(packet, INJECTED, out),
            };
            if closed.is_some() {
                return closed;
            }
        }

        None
    }

    fn hook_injected(
        &mut self,
        plugins: &GatePlugins,
        sender: usize,
        packet: Packet,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        if !plugins.hears(Direction::ToServer, packet.kind()) {
            return self.route_client_packet(packet, INJECTED, out);
        }

        let (kept, sent) = to_server_hooks(plugins, packet, Some(sender), out.handle());
        let closed = kept.and_then(|packet| self.route_client_packet(packet, INJECTED, out));

        // Unhooked, so two plugins can't inject at each other forever.
        closed.or_else(|| self.deliver_sent(None, sent, out))
    }
}

/// The packet the to-server hooks kept, if any, and what they sent.
fn to_server_hooks(
    plugins: &GatePlugins,
    packet: Packet,
    injected_by: Option<usize>,
    handle: &SessionHandle,
) -> (Option<Packet>, Vec<(usize, Sent)>) {
    let kind = packet.kind();
    let mut body = Vec::new();
    packet.encode_base(&mut body);

    let session = session_ref(handle);
    let (kept, sent) = plugins.hook(Direction::ToServer, session, kind, &body, injected_by);
    let kept = match kept {
        Kept::Passed => Some(packet),
        Kept::Replaced(replaced) => Some(replaced),
        Kept::Dropped => None,
    };

    (kept, sent)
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

