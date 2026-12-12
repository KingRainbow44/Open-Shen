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

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{PingReq, PingRsp, PlayerLoginRsp};
    use open_shen_transport::InProcessBus;
    use open_shen_transport::proto::TunnelSessionOpen;
    use open_shen_transport::tunnel::{OutboundBatch, Tunnel, TunnelEvent, TunnelListener};

    use super::*;
    use crate::plugin::testing::Fixtures;
    use crate::routing::testing::{GAME, Harness, deps, game_listener, next_event};
    use crate::routing::{Phase, TunnelInput};

    const WRITE_PING: &[&str] = &["packet.write.ping_req", "packet.write.ping_rsp"];

    /// A routed session with `fixtures` loaded, the game's end of its tunnel and its listener.
    struct Routed {
        harness: Harness,
        game: Tunnel,
        _listener: TunnelListener,
        _fixtures: Fixtures,
    }

    async fn routed(fixtures: Fixtures) -> Routed {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let deps = Arc::into_inner(deps).unwrap().with_plugins(fixtures.load());
        let deps = Arc::new(deps);
        let mut listener = game_listener(&bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        let game = listener.accept().await.unwrap();
        let mut harness = Harness::new(&deps);
        harness.handle().uid.set(Uid(10_001)).unwrap();
        // The game drops frames for a session it never saw open.
        let mut open = OutboundBatch::default();
        let session = TunnelSessionOpen { uid: 10_001, ..TunnelSessionOpen::default() };
        open.session_open(harness.handle().id, &session, None);
        tunnel.send(open).unwrap();
        harness.routing.phase = Phase::Routed { tunnel };

        Routed {
            harness,
            game,
            _listener: listener,
            _fixtures: fixtures,
        }
    }

    fn encoded(packet: impl Into<Packet>) -> Vec<u8> {
        let mut body = Vec::new();
        packet.into().encode_base(&mut body);
        body
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn ping(seq: u32) -> Packet {
        PingReq { seq, ..PingReq::default() }.into()
    }

    fn pong(retcode: i32) -> PingRsp {
        PingRsp { retcode, ..PingRsp::default() }
    }

    fn frame(packet: impl Into<Packet>) -> TunnelInput {
        let packet = packet.into();
        let kind = packet.kind();
        let body = Bytes::from(encoded(packet));

        TunnelInput::Frame {
            kind,
            client_seq: ClientSeq::NONE,
            body,
            flags: FrameFlags::BATCH_END,
        }
    }

    /// The packets the game received, until the unhooked `PingRsp` sent after them.
    async fn reached_game(game: &mut Tunnel) -> Vec<Packet> {
        let mut reached = Vec::new();
        loop {
            let TunnelEvent::Frame { kind, body, .. } = next_event(game).await else {
                continue;
            };
            let packet = Packet::decode_base(kind, &body).unwrap();
            if kind == MessageKind::PingRsp {
                return reached;
            }

            reached.push(packet);
        }
    }

    fn seqs(packets: &[Packet]) -> Vec<u32> {
        let seq = |packet: &Packet| match packet {
            Packet::PingReq(ping) => ping.seq,
            other => panic!("{other:?}"),
        };

        packets.iter().map(seq).collect()
    }

    fn client(routed: &mut Routed, packet: Packet) {
        assert_eq!(routed.harness.client(packet, ClientSeq(1)), None);
    }

    #[tokio::test]
    async fn a_hooked_client_packet_is_dropped_or_replaced_before_it_routes() {
        let rules = format!(
            "drop ping_req {}\nreplace ping_req {}",
            hex(&encoded(ping(1))),
            hex(&encoded(ping(3)))
        );
        let fixtures =
            Fixtures::new("route-client").add("rules", "packet_rules", WRITE_PING, &rules);
        let mut routed = routed(fixtures).await;

        client(&mut routed, ping(1));
        client(&mut routed, ping(2));
        client(&mut routed, pong(0).into());

        assert_eq!(seqs(&reached_game(&mut routed.game).await), [3]);
    }

    #[tokio::test]
    async fn a_hooked_game_frame_is_dropped_or_replaced_and_what_its_hook_sends_follows() {
        let rules = format!(
            "drop ping_rsp {}\nreplace ping_rsp {}\nsend ping_rsp ping_rsp {}",
            hex(&encoded(pong(1))),
            hex(&encoded(pong(2))),
            hex(&encoded(pong(3)))
        );
        let fixtures =
            Fixtures::new("route-frame").add("rules", "packet_rules", WRITE_PING, &rules);
        let mut routed = routed(fixtures).await;

        assert_eq!(routed.harness.tunnel(frame(pong(1))), None);
        assert_eq!(routed.harness.tunnel(frame(pong(0))), None);

        let retcodes: Vec<i32> = routed
            .harness
            .packets()
            .await
            .into_iter()
            .map(|(packet, _)| match packet {
                Packet::PingRsp(rsp) => rsp.retcode,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(retcodes, [3, 2, 3]);
    }

    #[tokio::test]
    async fn an_injection_skips_its_own_plugins_hooks() {
        let injected = hex(&encoded(ping(7)));
        let rules = format!("inject ping_req ping_req {injected}");
        let fixtures =
            Fixtures::new("inject-own").add("injector", "packet_rules", WRITE_PING, &rules);
        let mut routed = routed(fixtures).await;

        client(&mut routed, ping(1));
        client(&mut routed, pong(0).into());

        assert_eq!(seqs(&reached_game(&mut routed.game).await), [1, 7]);
    }

    #[tokio::test]
    async fn an_injection_goes_through_the_other_plugins_hooks() {
        let injected = hex(&encoded(ping(7)));
        let fixtures = Fixtures::new("inject-other")
            .add(
                "a_injector",
                "packet_rules",
                WRITE_PING,
                &format!("inject ping_req ping_req {injected}"),
            )
            .add(
                "b_dropper",
                "packet_rules",
                WRITE_PING,
                &format!("drop ping_req {injected}"),
            );
        let mut routed = routed(fixtures).await;

        client(&mut routed, ping(1));
        client(&mut routed, pong(0).into());

        assert_eq!(seqs(&reached_game(&mut routed.game).await), [1]);
    }

    async fn logged_after_login_rsp(retcodes: &[Retcode]) -> Vec<String> {
        use crate::plugin::testing::{SESSION_LOG, logged};

        let fixtures = Fixtures::new(&format!("logged-in-{}", retcodes[0].0)).add(
            "session_log",
            "session_log",
            SESSION_LOG,
            "",
        );
        let mut routed = routed(fixtures).await;
        routed.harness.routing.login_unanswered = true;
        for &retcode in retcodes {
            let rsp = PlayerLoginRsp { retcode: retcode.0, ..PlayerLoginRsp::default() };
            assert_eq!(routed.harness.tunnel(frame(rsp)), None);
        }

        logged(routed.harness.routing.deps.plugins.as_ref().unwrap())
    }

    #[tokio::test]
    async fn a_login_the_game_refuses_raises_no_logged_in() {
        let logged = logged_after_login_rsp(&[Retcode::BLACK_UID, Retcode::SUCC]).await;

        assert!(logged.is_empty(), "{logged:?}");
    }

    #[tokio::test]
    async fn a_login_the_game_accepts_raises_logged_in_once() {
        let logged = logged_after_login_rsp(&[Retcode::SUCC, Retcode::SUCC]).await;

        assert_eq!(logged.len(), 1, "{logged:?}");
        assert!(logged[0].ends_with("logged in as 10001"), "{logged:?}");
    }
}
