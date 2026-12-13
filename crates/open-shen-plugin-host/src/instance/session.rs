//! A gate worker's call for one session, and the packets its plugin sends toward that session.

use open_shen_proto::{MessageKind, Packet};

use crate::instance::PluginInstance;
use crate::instance::state::InstanceState;
use crate::wit::packets::{Direction, PacketAction, PacketTarget};
use crate::wit::types::HostError;

/// The gate session a worker call runs for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionRef {
    pub session: u64,
    /// Set once the token check found it.
    pub uid: Option<u32>,
}

/// A packet a worker sent toward its call's session, granted and decoded already.
#[derive(Debug)]
pub enum Sent {
    ToClient(Packet),
    /// Goes on as if the session's client sent it.
    ToServer(Packet),
}

/// The session of the running worker call and what its plugin sent so far.
#[derive(Debug)]
pub(crate) struct SessionCall {
    session: SessionRef,
    sent: Vec<Sent>,
}

impl SessionRef {
    /// The player once the token check found one, the session before.
    pub fn target(self) -> PacketTarget {
        match self.uid {
            Some(uid) => PacketTarget::Player(uid),
            None => PacketTarget::Session(self.session),
        }
    }

    fn names(self, target: &PacketTarget) -> bool {
        match *target {
            PacketTarget::Session(session) => session == self.session,
            PacketTarget::Player(uid) => self.uid == Some(uid),
            PacketTarget::Players(_) => false,
        }
    }
}

impl InstanceState {
    /// Keeps `sent` for the gate, which delivers it once the call returns.
    pub(crate) fn send_in_session(
        &mut self,
        target: &PacketTarget,
        sent: Sent,
    ) -> Result<(), HostError> {
        let Some(call) = &mut self.session else {
            let why = "a gate worker sends only from a packet hook";
            return Err(HostError::Unavailable(why.into()));
        };
        if !call.session.names(target) {
            let why = "a gate worker sends only toward the session of its call";
            return Err(HostError::InvalidArgument(why.into()));
        }

        call.sent.push(sent);

        Ok(())
    }
}

impl PluginInstance {
    /// A worker's hook on a packet of `session`, with what the plugin sent toward the session.
    ///
    /// A fault passes the packet and sends nothing.
    pub fn on_session_packet(
        &mut self,
        session: SessionRef,
        direction: Direction,
        kind: MessageKind,
        body: &[u8],
    ) -> (PacketAction, Vec<Sent>) {
        let target = session.target();
        let kind = kind.to_u16();
        let called = self.call(|bindings, store| {
            store.data_mut().session = Some(SessionCall { session, sent: Vec::new() });
            let action = bindings.call_on_packet(&mut *store, direction, &target, kind, body);
            let sent = store.data_mut().session.take().map(|call| call.sent);

            action.map(|action| (action, sent.unwrap_or_default()))
        });

        called.unwrap_or_else(|_| (PacketAction::Pass, Vec::new()))
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ServerAnnounceNotify;

    use super::*;
    use crate::testing::{LOGIN, Loaded, clock};
    use crate::wit::packets::Host as _;
    use crate::wit::types::InstanceKind;

    const WRITE_ANNOUNCE: &str = "packet.write.server_announce_notify";
    const SESSION: u64 = 7;
    const UID: u32 = 10_001;

    fn announce_body() -> Vec<u8> {
        let mut body = Vec::new();
        Packet::from(ServerAnnounceNotify::default()).encode_base(&mut body);
        body
    }

    fn worker(loaded: &Loaded) -> PluginInstance {
        loaded.plugin().instance(InstanceKind::Worker(0), clock())
    }

    #[test]
    fn the_target_is_the_session_before_login_and_the_player_after() {
        let before = SessionRef { session: SESSION, uid: None };
        let after = SessionRef { session: SESSION, uid: Some(UID) };

        assert!(matches!(before.target(), PacketTarget::Session(SESSION)));
        assert!(matches!(after.target(), PacketTarget::Player(UID)));
    }

    #[test]
    fn a_worker_sends_only_toward_the_session_of_its_call() {
        let loaded = Loaded::new("session-send", "noop", &[WRITE_ANNOUNCE]);
        let kind = MessageKind::ServerAnnounceNotify.to_u16();
        let session = SessionRef { session: SESSION, uid: Some(UID) };

        let called = worker(&loaded).call(|_, store| {
            let state = store.data_mut();
            state.session = Some(SessionCall { session, sent: Vec::new() });
            let mut send = |target| state.send_to_client(target, kind, announce_body());
            let answers = [
                send(PacketTarget::Session(SESSION)),
                send(PacketTarget::Player(UID)),
                send(PacketTarget::Session(SESSION + 1)),
                send(PacketTarget::Players(vec![UID])),
                state.inject_from_client(PacketTarget::Player(UID), kind, announce_body()),
            ];
            let sent = state.session.take().map(|call| call.sent);

            Ok((answers, sent))
        });

        let ([own, player, other, players, injected], sent) = called.unwrap();
        assert!(own.is_ok() && player.is_ok() && injected.is_ok());
        assert!(matches!(other, Err(HostError::InvalidArgument(_))));
        assert!(matches!(players, Err(HostError::InvalidArgument(_))));
        let sent = sent.unwrap();
        assert!(matches!(
            sent.as_slice(),
            [Sent::ToClient(_), Sent::ToClient(_), Sent::ToServer(_)]
        ));
    }

    #[test]
    fn a_worker_outside_a_packet_hook_sends_nothing() {
        let loaded = Loaded::new("session-none", "noop", &[WRITE_ANNOUNCE]);
        let kind = MessageKind::ServerAnnounceNotify.to_u16();

        let sent = worker(&loaded).call(|_, store| {
            let target = PacketTarget::Session(SESSION);
            Ok(store
                .data_mut()
                .send_to_client(target, kind, announce_body()))
        });

        assert!(matches!(sent, Ok(Err(HostError::Unavailable(_)))));
    }

    #[test]
    fn a_hook_answer_comes_back_with_what_the_plugin_sent() {
        let nodes = ["packet.write.ping_req", "packet.write.ping_rsp"];
        let rules = "drop ping_req\nsend ping_req ping_rsp\ninject ping_req ping_req";
        let loaded = Loaded::with("session-hook", "packet_rules", &nodes, |operator| {
            operator.config = rules.into();
        });
        let session = SessionRef { session: SESSION, uid: None };
        let mut worker = worker(&loaded);

        let (action, sent) =
            worker.on_session_packet(session, Direction::ToServer, MessageKind::PingReq, &[]);

        assert!(matches!(action, PacketAction::Drop));
        assert!(matches!(
            sent.as_slice(),
            [
                Sent::ToClient(Packet::PingRsp(_)),
                Sent::ToServer(Packet::PingReq(_))
            ]
        ));
        assert!(worker.state_mut().unwrap().session.is_none());
    }

    #[test]
    fn a_worker_hook_past_its_deadline_passes_and_sends_nothing() {
        let loaded = Loaded::with("session-spin", "spin", &[LOGIN], |operator| {
            operator.deadline_ms = None;
        });
        let session = SessionRef { session: SESSION, uid: Some(UID) };
        let mut worker = worker(&loaded);

        let (action, sent) =
            worker.on_session_packet(session, Direction::ToServer, MessageKind::PingReq, &[]);

        assert!(matches!(action, PacketAction::Pass));
        assert!(sent.is_empty());
        assert!(!worker.is_live());
    }
}
