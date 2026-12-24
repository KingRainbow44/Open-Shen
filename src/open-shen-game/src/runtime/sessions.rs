use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use bytes::Bytes;
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::ServerId;
use open_shen_transport::tunnel::{
    ClientSeq, CloseReason, OutboundBatch, SessionId, SessionKey, Tunnel, TunnelEvent, TunnelTx,
};
use open_shen_types::{Uid, UnixMillis};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{debug, trace, warn};

use super::repeats::ServerValueWrites;
use super::stats::{DropReason, count_dropped, throttle};
use super::{InboundError, InboundPacket, RuntimeEnv, WorldCx, WorldHandle, WorldTaskId};
use crate::login;
use crate::save::{self, LeaveReason};

#[derive(Clone)]
pub struct SessionRef {
    pub key: SessionKey,
    pub tunnel: TunnelTx,
    /// Tells a replacement tunnel's sessions from the old one's, which share the gate id.
    pub(crate) reader: ReaderId,
}

impl SessionRef {
    /// The gate sends no `Closed` back for a session the game closed.
    pub fn close(&self, reason: CloseReason) {
        let mut batch = OutboundBatch::default();
        batch.session_close(self.key.session, reason);
        if let Err(error) = self.tunnel.send(batch) {
            debug!("closing session {} failed: {error}", self.key.session.get());
        }
    }

    /// Keys repeat across tunnels: a restarted gate counts its session ids from 1 again.
    pub(crate) fn same_session(&self, other: &Self) -> bool {
        self.key == other.key && self.reader == other.reader
    }
}

#[derive(Clone)]
pub enum Route {
    Login,
    InWorld { uid: Uid, world: WorldHandle },
    Transferring { uid: Uid },
}

/// Which tunnel reader opened an entry, so a lost tunnel closes only its own sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReaderId(u64);

#[cfg(test)]
impl ReaderId {
    /// Above any id a test's `SessionTable` hands out.
    pub(crate) fn for_tests() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1 << 32);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

struct Entry {
    route: Route,
    session: SessionRef,
}

/// Std lock, never held across an await.
#[derive(Default)]
pub struct SessionTable {
    entries: RwLock<HashMap<SessionKey, Entry>>,
    next_reader: AtomicU64,
}

impl SessionTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn route(&self, key: SessionKey) -> Option<Route> {
        self.read().get(&key).map(|entry| entry.route.clone())
    }

    /// Re-points `session`, returning false once it closed or a newer session took its key.
    pub fn set_route(&self, session: &SessionRef, route: Route) -> bool {
        match self.write().get_mut(&session.key) {
            Some(entry) if entry.session.same_session(session) => {
                entry.route = route;
                true
            }
            _ => false,
        }
    }

    pub fn session(&self, key: SessionKey) -> Option<SessionRef> {
        self.read().get(&key).map(|entry| entry.session.clone())
    }

    pub fn len(&self) -> usize {
        self.read().len()
    }

    pub fn is_empty(&self) -> bool {
        self.read().is_empty()
    }

    /// Closes the session on its gate and forgets it, leaving its world, if any, to the caller.
    pub fn kick(&self, key: SessionKey, reason: CloseReason) -> Option<Route> {
        let entry = self.write().remove(&key)?;
        entry.session.close(reason);

        Some(entry.route)
    }

    /// `kick`, only while the entry is still `session` and not a newer one under its key.
    pub(crate) fn kick_session(&self, session: &SessionRef, reason: CloseReason) -> Option<Route> {
        let mut entries = self.write();
        if !entries.get(&session.key)?.session.same_session(session) {
            return None;
        }

        let entry = entries.remove(&session.key)?;
        drop(entries);
        entry.session.close(reason);

        Some(entry.route)
    }

    /// Forgets `session` while it still waits on its transfer.
    ///
    /// Returns `false` once it closed or moved on.
    pub(crate) fn end_transfer(&self, session: &SessionRef) -> bool {
        let mut entries = self.write();
        let waiting = entries.get(&session.key).is_some_and(|entry| {
            entry.session.same_session(session) && matches!(entry.route, Route::Transferring { .. })
        });

        if waiting {
            entries.remove(&session.key);
        }

        waiting
    }

    /// For a world task that died outside its guard and could not kick its own players.
    pub(crate) fn kick_world(&self, id: WorldTaskId, reason: CloseReason) {
        let mut entries = self.write();
        entries.retain(|_, entry| {
            let in_dead_world =
                matches!(&entry.route, Route::InWorld { world, .. } if world.id() == id);
            if in_dead_world {
                entry.session.close(reason);
            }
            !in_dead_world
        });
    }

    /// Returns the entry the same key replaced.
    fn open(&self, session: SessionRef) -> Option<Entry> {
        let key = session.key;
        let entry = Entry { route: Route::Login, session };

        self.write().insert(key, entry)
    }

    fn own_route(&self, key: SessionKey, reader: ReaderId) -> Option<Route> {
        let entries = self.read();
        let entry = entries.get(&key)?;

        (entry.session.reader == reader).then(|| entry.route.clone())
    }

    /// Only while `reader` still owns the entry, as a replacement tunnel keeps its own.
    fn close(&self, key: SessionKey, reader: ReaderId) -> Option<Entry> {
        let mut entries = self.write();
        if entries.get(&key)?.session.reader != reader {
            return None;
        }

        entries.remove(&key)
    }

    fn close_reader(&self, reader: ReaderId) -> Vec<Entry> {
        self.write()
            .extract_if(|_, entry| entry.session.reader == reader)
            .map(|(_, entry)| entry)
            .collect()
    }

    fn next_reader(&self) -> ReaderId {
        ReaderId(self.next_reader.fetch_add(1, Ordering::Relaxed))
    }

    fn read(&self) -> RwLockReadGuard<'_, HashMap<SessionKey, Entry>> {
        self.entries.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, HashMap<SessionKey, Entry>> {
        self.entries.write().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One per accepted tunnel, ending with the tunnel, which `stop` closes once its queue is written.
pub async fn run_tunnel_reader(tunnel: Tunnel, env: RuntimeEnv, stop: CancellationToken) {
    let Tunnel { peer, tx, mut rx } = tunnel;
    let mut reader = Reader {
        id: env.sessions.next_reader(),
        gate: peer.id,
        tunnel: tx,
        leaves: JoinSet::new(),
        writes: ServerValueWrites::default(),
        env,
    };

    let mut closing = false;
    loop {
        tokio::select! {
            // Dropping `rx` would cut the writer off mid-queue, so keep reading until `Lost`.
            () = stop.cancelled(), if !closing => {
                reader.tunnel.close();
                closing = true;
            }
            Some(left) = reader.leaves.join_next() => {
                if let Err(error) = left {
                    debug!("leave call failed: {error}");
                }
            }
            event = rx.recv() => match event {
                Some(event) => reader.on_event(event),
                None => break,
            },
        }
    }

    while reader.leaves.join_next().await.is_some() {}
}

struct Reader {
    id: ReaderId,
    gate: ServerId,
    tunnel: TunnelTx,
    /// World calls that detach a closed session, awaited off the read path.
    leaves: JoinSet<()>,
    writes: ServerValueWrites,
    env: RuntimeEnv,
}

impl Reader {
    fn key(&self, session: SessionId) -> SessionKey {
        SessionKey { gate: self.gate, session }
    }

    fn on_event(&mut self, event: TunnelEvent) {
        match event {
            TunnelEvent::Opened { session, open, trace } => {
                let key = self.key(session);
                let session = SessionRef { key, tunnel: self.tunnel.clone(), reader: self.id };
                if let Some(stale) = self.env.sessions.open(session.clone()) {
                    self.left(stale, CloseReason::ClientClose);
                }

                trace!("session {} opened", key.session.get());
                login::on_session_open(&self.env, session, open, trace);
            }
            TunnelEvent::Frame {
                session, kind, client_seq, body, sent_ms, rtt_ms, ..
            } => {
                let key = self.key(session);
                self.on_frame(key, kind, client_seq, sent_ms, rtt_ms, body);
            }
            TunnelEvent::Closed { session, reason } => {
                let key = self.key(session);
                self.writes.forget(key);
                if let Some(closed) = self.env.sessions.close(key, self.id) {
                    trace!("session {} closed: {reason:?}", key.session.get());
                    self.left(closed, reason);
                }
            }
            TunnelEvent::Lost(reason) => {
                debug!("tunnel from gate {} lost: {reason:?}", self.gate.get());
                self.writes.forget_all();
                for closed in self.env.sessions.close_reader(self.id) {
                    self.left(closed, CloseReason::Timeout);
                }
            }
            TunnelEvent::GoAway => debug!("gate {} is going away", self.gate.get()),
            TunnelEvent::Fanout { .. } | TunnelEvent::Transfer { .. } => {
                warn!("gate-side tunnel event on the game end, ignored");
            }
        }
    }

    fn on_frame(
        &mut self,
        key: SessionKey,
        kind: MessageKind,
        client_seq: ClientSeq,
        sent_ms: Option<UnixMillis>,
        rtt_ms: Option<u32>,
        body: Bytes,
    ) {
        static NO_ROUTE: AtomicU32 = AtomicU32::new(0);
        static NOT_IN_WORLD: AtomicU32 = AtomicU32::new(0);
        let Some(route) = self.env.sessions.own_route(key, self.id) else {
            count_dropped(DropReason::NoRoute);
            if let Some(count) = throttle(&NO_ROUTE) {
                debug!("frame for closed session, dropped ({count} so far)");
            }
            return;
        };

        let (uid, world) = match route {
            Route::InWorld { uid, world } => (uid, world),
            Route::Login => return self.on_login_frame(key, kind, client_seq, &body),
            Route::Transferring { .. } => {
                if let Some(count) = throttle(&NOT_IN_WORLD) {
                    let name = kind.name();
                    debug!("{name} from a session not in a world, dropped ({count} so far)");
                }
                return;
            }
        };

        if let Some(ability) = self.env.data.try_ability()
            && self
                .writes
                .is_repeat(key, kind, &body, &ability.server_value_keys)
        {
            return count_dropped(DropReason::Repeat);
        }

        let packet = InboundPacket {
            uid,
            client_seq,
            sent_ms,
            rtt_ms,
            kind,
            body,
            received: Instant::now(),
            #[cfg(feature = "plugins")]
            injected_by: None,
        };

        match world.try_packet(packet) {
            Ok(()) => {}
            // Dropping one message would desync the client; waiting would stall the whole gate.
            Err(InboundError::Full) => {
                count_dropped(DropReason::Full);
                warn!("world inbox full, kicking session {}", key.session.get());
                let session = SessionRef { key, tunnel: self.tunnel.clone(), reader: self.id };
                if let Some(route) = self
                    .env
                    .sessions
                    .kick_session(&session, CloseReason::ServerKick)
                {
                    self.writes.forget(key);
                    self.left(Entry { route, session }, CloseReason::ServerKick);
                }
            }
            Err(InboundError::Gone) => count_dropped(DropReason::Gone),
        }
    }

    /// Decoded here, since a session logging in has no world to decode for it.
    fn on_login_frame(&self, key: SessionKey, kind: MessageKind, seq: ClientSeq, body: &[u8]) {
        static UNDECODABLE: AtomicU32 = AtomicU32::new(0);
        match Packet::decode_base(kind, body) {
            Ok(packet) => login::on_frame(&self.env, key, seq, packet),
            Err(error) => {
                if let Some(count) = throttle(&UNDECODABLE) {
                    warn!(
                        "{} from a session logging in did not decode ({count} so far): {error}",
                        kind.name()
                    );
                }
            }
        }
    }

    /// The session is gone from the table: a login stops, a player leaves through its world.
    fn left(&mut self, closed: Entry, reason: CloseReason) {
        let Entry { route, session } = closed;
        let (uid, world) = match route {
            Route::InWorld { uid, world } => (uid, world),
            Route::Login => return login::on_session_closed(&self.env, &session, reason),
            Route::Transferring { .. } => return,
        };
        self.leaves.spawn(async move {
            if let Err(error) = world.run(leave(uid, session, reason)).await {
                debug!("detaching player {} failed: {error}", uid.0);
            }
        });
    }
}

/// Only while the world still holds this session for `uid`, as a newer one stays.
fn leave(
    uid: Uid,
    session: SessionRef,
    reason: CloseReason,
) -> impl FnOnce(&mut WorldCx<'_>) + Send + 'static {
    move |cx| {
        if cx
            .session(uid)
            .is_some_and(|attached| attached.same_session(&session))
        {
            save::leave_world(cx, uid, LeaveReason::Disconnect(reason));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{
        HandlerCtx, PlayerIndex, PlayerRtt, Registrar, Resource, World, spawn_player,
    };
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityInvokeEntry, AbilityScalarValueEntry, AbilityString,
        PingReq, ability_string,
    };
    use open_shen_resources::AbilityTables;
    use open_shen_transport::tunnel::OutFrame;
    use open_shen_types::ClientSeq;

    use super::*;
    use crate::runtime::WorldInput;
    use crate::runtime::testing::{
        Link, big, env, in_world, spawn_reader, test_pack, until, within,
    };

    #[derive(Resource, Default)]
    struct Seen(Vec<(Uid, u32)>);

    #[derive(Resource, Default)]
    struct SeenSentMs(Vec<Option<UnixMillis>>);

    #[derive(Resource, Default)]
    struct SeenRtt(Vec<Option<PlayerRtt>>);

    fn record(world: &mut World, ctx: &HandlerCtx, _: PingReq) {
        world
            .resource_mut::<Seen>()
            .0
            .push((ctx.uid, ctx.client_seq.0));
        world.resource_mut::<SeenSentMs>().0.push(ctx.sent_ms);
        let rtt = world.get::<PlayerRtt>(ctx.player).copied();
        world.resource_mut::<SeenRtt>().0.push(rtt);
    }

    fn registry() -> open_shen_ecs::prelude::Registry {
        let mut registrar = Registrar::new();
        registrar.init_world(|world, _| {
            world.init_resource::<Seen>();
            world.init_resource::<SeenSentMs>();
            world.init_resource::<SeenRtt>();
        });

        registrar.on_notify(record);

        registrar.finish().unwrap()
    }

    fn ping(seq: u32) -> OutFrame {
        OutFrame::encode(&PingReq::default().into(), ClientSeq(seq))
    }

    async fn seen(world: &WorldHandle) -> Vec<(Uid, u32)> {
        world
            .run(|cx| cx.world.resource::<Seen>().0.clone())
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn frames_of_one_session_reach_the_world_in_order() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        gate.send(7, &[ping(1), ping(2), ping(3)]);
        gate.send(7, &[ping(4)]);
        let expected: Vec<_> = (1..=4).map(|seq| (Uid(10001), seq)).collect();
        within(async {
            while seen(&world).await != expected {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_hands_the_gates_sent_ms_to_the_handler() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        let stamped = OutFrame {
            sent_ms: Some(UnixMillis(1_795_046_400_123)),
            ..ping(1)
        };

        gate.send(7, &[stamped, ping(2)]);
        let expected = [Some(UnixMillis(1_795_046_400_123)), None];
        let sent_ms = || world.run(|cx| cx.world.resource::<SeenSentMs>().0.clone());
        within(async {
            while sent_ms().await.unwrap() != expected {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;

        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_rtt_is_the_players_rtt_from_its_handler_on() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        let stamped = OutFrame { rtt_ms: Some(87), ..ping(2) };
        gate.send(7, &[ping(1), stamped, ping(3)]);
        let expected = [None, Some(PlayerRtt(87)), Some(PlayerRtt(87))];
        let rtts = || world.run(|cx| cx.world.resource::<SeenRtt>().0.clone());
        within(async {
            while rtts().await.unwrap() != expected {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;

        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_world_inbox_closes_the_session_with_server_kick() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        gate.open(7);
        until(|| env.sessions.route(gate.key(7)).is_some()).await;
        let (world, mut inbox) = WorldHandle::unserved(big(10001), 1);
        let route = Route::InWorld { uid: Uid(10001), world };
        let session = env.sessions.session(gate.key(7)).unwrap();
        assert!(env.sessions.set_route(&session, route));

        gate.send(7, &[ping(1), ping(2)]);
        match gate.next().await {
            TunnelEvent::Closed { session, reason } => {
                assert_eq!(session, gate.key(7).session);
                assert_eq!(reason, CloseReason::ServerKick);
            }
            other => panic!("expected Closed, got {other:?}"),
        }

        assert!(env.sessions.route(gate.key(7)).is_none());
        assert!(matches!(inbox.recv().await, Some(WorldInput::Packet(_))));
        assert!(matches!(
            within(inbox.recv()).await,
            Some(WorldInput::Run(_))
        ));
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    /// The client's write of server value `name`, as it repeats one it was never given.
    fn server_value_write(seq: u32, name: &str) -> OutFrame {
        let key = AbilityString {
            r#type: Some(ability_string::Type::Str(name.to_owned())),
            ..AbilityString::default()
        };
        let entry = AbilityScalarValueEntry { key: Some(key), ..Default::default() };
        let invoke = AbilityInvokeEntry {
            entity_id: 7,
            ability_data: AbilityData::AbilityMetaGlobalFloatValue(entry),
            ..AbilityInvokeEntry::default()
        };
        let notify = AbilityInvocationsNotify {
            invokes: vec![invoke],
            ..AbilityInvocationsNotify::default()
        };

        OutFrame::encode(&notify.into(), ClientSeq(seq))
    }

    #[tokio::test(start_paused = true)]
    async fn a_repeated_server_value_write_takes_one_place_in_the_inbox() {
        let mut pack = test_pack();
        pack.set_ability(AbilityTables::default());
        let env = RuntimeEnv { data: Arc::new(pack), ..env(registry()) };
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        gate.open(7);
        until(|| env.sessions.route(gate.key(7)).is_some()).await;
        let (world, mut inbox) = WorldHandle::unserved(big(10001), 2);
        let route = Route::InWorld { uid: Uid(10001), world };
        let session = env.sessions.session(gate.key(7)).unwrap();
        assert!(env.sessions.set_route(&session, route));

        let mut frames: Vec<OutFrame> = (1..=50)
            .map(|seq| server_value_write(seq, "SGV_Hat"))
            .collect();
        frames.push(ping(51));
        gate.send(7, &frames);

        let kinds = [MessageKind::AbilityInvocationsNotify, MessageKind::PingReq];
        for kind in kinds {
            match within(inbox.recv()).await {
                Some(WorldInput::Packet(packet)) => assert_eq!(packet.kind, kind),
                _ => panic!("expected a {} packet", kind.name()),
            }
        }
        assert!(env.sessions.route(gate.key(7)).is_some(), "not kicked");
        // The reader's detach call would wait for this world's answer forever.
        drop(inbox);
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_for_a_transferring_session_is_dropped() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;
        let transferring = Route::Transferring { uid: Uid(10001) };
        let session = env.sessions.session(gate.key(7)).unwrap();
        assert!(env.sessions.set_route(&session, transferring));

        gate.send(7, &[ping(1)]);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(seen(&world).await.is_empty());
        assert!(env.sessions.route(gate.key(7)).is_some());
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_closed_session_is_detached_from_its_world() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        let mut batch = OutboundBatch::default();
        batch.session_close(gate.key(7).session, CloseReason::ClientClose);
        gate.tx.send(batch).unwrap();
        until(|| env.sessions.route(gate.key(7)).is_none()).await;
        within(async {
            while world.run(|cx| cx.is_attached(Uid(10001))).await.unwrap() {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;
        let present = world
            .run(|cx| cx.world.resource::<PlayerIndex>().get(Uid(10001)).is_some())
            .await
            .unwrap();
        assert!(present, "a close leaves the player in the world");
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_tunnel_closes_every_session_of_that_gate() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let (other_gate, other_end) = link.gate(3).await;
        let reader = spawn_reader(game_end, &env);
        let other_reader = spawn_reader(other_end, &env);
        in_world(&env, &gate, 7, 10001).await;
        in_world(&env, &gate, 8, 10002).await;
        in_world(&env, &other_gate, 7, 10003).await;

        gate.tx.close();
        within(reader).await.unwrap();
        assert!(env.sessions.route(gate.key(7)).is_none());
        assert!(env.sessions.route(gate.key(8)).is_none());
        assert!(env.sessions.route(other_gate.key(7)).is_some());
        env.shutdown.cancel();
        within(other_reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn an_old_tunnel_neither_closes_nor_feeds_the_session_that_replaced_its_own() {
        let env = env(registry());
        let (mut old_link, mut new_link) = (Link::new().await, Link::new().await);
        let (old_gate, old_end) = old_link.gate(2).await;
        let (new_gate, new_end) = new_link.gate(2).await;
        let old_reader = spawn_reader(old_end, &env);
        let new_reader = spawn_reader(new_end, &env);
        let key = old_gate.key(7);
        old_gate.open(7);
        until(|| env.sessions.route(key).is_some()).await;
        let old = env.sessions.session(key).unwrap().reader;
        new_gate.open(7);
        until(|| {
            env.sessions
                .session(key)
                .is_some_and(|session| session.reader != old)
        })
        .await;
        let world = env.directory.get_or_start(big(10002), &env);
        let session = env.sessions.session(key).unwrap();
        world
            .run(move |cx| {
                spawn_player(cx.world, Uid(10002)).unwrap();
                cx.attach(Uid(10002), session);
            })
            .await
            .unwrap();
        let route = Route::InWorld { uid: Uid(10002), world: world.clone() };
        let session = env.sessions.session(key).unwrap();
        assert!(env.sessions.set_route(&session, route));

        old_gate.send(7, &[ping(1)]);
        let mut batch = OutboundBatch::default();
        batch.session_close(key.session, CloseReason::ClientClose);
        old_gate.tx.send(batch).unwrap();
        old_gate.open(8);
        until(|| env.sessions.route(old_gate.key(8)).is_some()).await;
        assert!(env.sessions.route(key).is_some());
        assert!(seen(&world).await.is_empty());
        env.shutdown.cancel();
        within(old_reader).await.unwrap();
        within(new_reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_session_cannot_route_the_replacement_with_the_same_key() {
        let env = env(registry());
        let (mut old_link, mut new_link) = (Link::new().await, Link::new().await);
        let (old_gate, old_end) = old_link.gate(2).await;
        let (new_gate, new_end) = new_link.gate(2).await;
        let old_reader = spawn_reader(old_end, &env);
        let new_reader = spawn_reader(new_end, &env);
        let key = old_gate.key(7);
        old_gate.open(7);
        until(|| env.sessions.route(key).is_some()).await;
        let old = env.sessions.session(key).unwrap();
        new_gate.open(7);
        until(|| {
            env.sessions
                .session(key)
                .is_some_and(|session| !session.same_session(&old))
        })
        .await;

        let world = env.directory.get_or_start(big(10001), &env);
        let route = Route::InWorld { uid: Uid(10001), world };
        assert!(!env.sessions.set_route(&old, route));
        assert!(matches!(env.sessions.route(key), Some(Route::Login)));
        env.shutdown.cancel();
        within(old_reader).await.unwrap();
        within(new_reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_kicking_an_old_session_leaves_the_replacement_with_the_same_key_open() {
        let env = env(registry());
        let (mut old_link, mut new_link) = (Link::new().await, Link::new().await);
        let (old_gate, old_end) = old_link.gate(2).await;
        let (new_gate, new_end) = new_link.gate(2).await;
        let old_reader = spawn_reader(old_end, &env);
        let new_reader = spawn_reader(new_end, &env);
        let key = old_gate.key(7);
        old_gate.open(7);
        until(|| env.sessions.route(key).is_some()).await;
        let old = env.sessions.session(key).unwrap();
        let old_id = old.reader;
        let world = env.directory.get_or_start(big(10001), &env);
        world
            .run(move |cx| {
                spawn_player(cx.world, Uid(10001)).unwrap();
                cx.attach(Uid(10001), old);
            })
            .await
            .unwrap();
        new_gate.open(7);
        until(|| {
            env.sessions
                .session(key)
                .is_some_and(|session| session.reader != old_id)
        })
        .await;

        world
            .run(|cx| cx.kick(Uid(10001), CloseReason::ServerKick))
            .await
            .unwrap();
        assert!(env.sessions.route(key).is_some());
        env.shutdown.cancel();
        within(old_reader).await.unwrap();
        within(new_reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_leave_keeps_the_newer_session_with_the_same_key_attached() {
        let env = env(registry());
        let (mut old_link, mut new_link) = (Link::new().await, Link::new().await);
        let (old_gate, old_end) = old_link.gate(2).await;
        let (new_gate, new_end) = new_link.gate(2).await;
        let old = old_gate.session_ref(7, &old_end);
        let newer = new_gate.session_ref(7, &new_end);
        let world = env.directory.get_or_start(big(10001), &env);
        world
            .run(move |cx| {
                spawn_player(cx.world, Uid(10001)).unwrap();
                cx.attach(Uid(10001), newer);
            })
            .await
            .unwrap();

        world
            .run(leave(Uid(10001), old, CloseReason::ClientClose))
            .await
            .unwrap();
        let attached = world.run(|cx| cx.is_attached(Uid(10001))).await.unwrap();
        assert!(attached);
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_outlives_the_worlds_until_its_own_token() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let stop = CancellationToken::new();
        let reader = tokio::spawn(run_tunnel_reader(game_end, env.clone(), stop.clone()));
        in_world(&env, &gate, 7, 10001).await;

        env.shutdown.cancel();
        within(env.directory.wait_all()).await;
        match gate.next().await {
            TunnelEvent::Closed { session, reason } => {
                assert_eq!(session, gate.key(7).session);
                assert_eq!(reason, CloseReason::ServerShutdown);
            }
            other => panic!("expected Closed, got {other:?}"),
        }

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!reader.is_finished());
        stop.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn the_same_session_id_on_two_gates_routes_to_two_players() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let (other_gate, other_end) = link.gate(3).await;
        let reader = spawn_reader(game_end, &env);
        let other_reader = spawn_reader(other_end, &env);
        let first = in_world(&env, &gate, 7, 10001).await;
        let second = in_world(&env, &other_gate, 7, 10002).await;

        gate.send(7, &[ping(1)]);
        other_gate.send(7, &[ping(2)]);
        within(async {
            while seen(&first).await.is_empty() || seen(&second).await.is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;
        assert_eq!(seen(&first).await, [(Uid(10001), 1)]);
        assert_eq!(seen(&second).await, [(Uid(10002), 2)]);
        env.shutdown.cancel();
        within(reader).await.unwrap();
        within(other_reader).await.unwrap();
    }
}
