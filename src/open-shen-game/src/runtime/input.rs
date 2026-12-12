use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use bytes::Bytes;
use open_shen_ecs::prelude::{Outbox, PlayerIndex, Registry, Resource, Schedule, World, settle};
use open_shen_proto::MessageKind;
use open_shen_transport::tunnel::CloseReason;
use open_shen_types::{ClientSeq, Uid, UnixMillis};
use tokio::time::Instant;
use tracing::{field, trace_span};

use super::flush;
use super::task::record_settle;
use super::{RuntimeEnv, SessionRef, WorldKey, WorldStats, WorldTaskId};

pub type WorldCall = Box<dyn FnOnce(&mut WorldCx<'_>) + Send>;

pub enum WorldInput {
    Packet(InboundPacket),
    Run(WorldCall),
    Shutdown,
}

/// A client message still in base encoding, which the world task decodes.
#[derive(Debug)]
pub struct InboundPacket {
    pub uid: Uid,
    pub client_seq: ClientSeq,
    pub sent_ms: Option<UnixMillis>,
    pub rtt_ms: Option<u32>,
    pub kind: MessageKind,
    pub body: Bytes,
    pub received: Instant,
    /// The plugin that injected it, by index, whose own hooks skip it.
    #[cfg(feature = "plugins")]
    pub injected_by: Option<usize>,
}

pub struct WorldCx<'a> {
    pub world: &'a mut World,
    pub registry: &'a Registry,
    pub(super) sessions: &'a mut HashMap<Uid, SessionRef>,
    pub(super) stats: &'a mut WorldStats,
    pub(super) react: &'a mut Schedule,
    pub(super) key: WorldKey,
    pub(super) id: WorldTaskId,
    pub(super) env: &'a RuntimeEnv,
}

impl WorldCx<'_> {
    pub fn key(&self) -> WorldKey {
        self.key
    }

    pub fn id(&self) -> WorldTaskId {
        self.id
    }

    pub fn env(&self) -> &RuntimeEnv {
        self.env
    }

    pub fn stats(&self) -> &WorldStats {
        self.stats
    }

    /// Delivers what this call queued so far, as the settle after it would.
    pub fn settle(&mut self) {
        let limits = self.env.config.settle_limits();
        let report = settle(self.world, self.registry.routes(), self.react, limits);
        record_settle(self.stats, report);
    }

    /// Sends the outbox now, kicking a receiver of an oversize frame.
    pub fn flush(&mut self) {
        let entries = self.world.resource_mut::<Outbox>().take();
        if entries.is_empty() {
            return;
        }

        let (batches, oversize) = flush::group(self.world, self.sessions, entries);
        let receivers: usize = batches
            .iter()
            .flat_map(|batch| &batch.entries)
            .map(|(_, sessions)| sessions.len())
            .sum();

        let span = trace_span!("flush", receivers, frames = field::Empty).entered();
        let frames = flush::send(batches);
        span.record("frames", frames);
        self.stats.frames_sent(frames);

        for uid in oversize {
            self.kick(uid, CloseReason::ServerKick);
        }
    }

    pub fn attach(&mut self, uid: Uid, session: SessionRef) {
        self.sessions.insert(uid, session);
    }

    pub fn detach(&mut self, uid: Uid) -> Option<SessionRef> {
        self.sessions.remove(&uid)
    }

    pub fn session(&self, uid: Uid) -> Option<&SessionRef> {
        self.sessions.get(&uid)
    }

    pub fn is_attached(&self, uid: Uid) -> bool {
        self.sessions.contains_key(&uid)
    }

    /// Closes the player's session on its gate and detaches it, leaving the player in the world.
    pub fn kick(&mut self, uid: Uid, reason: CloseReason) {
        if let Some(session) = self.sessions.remove(&uid) {
            self.env.sessions.kick_session(&session, reason);
        }
    }

    /// Players present in `PlayerIndex`, attached or held for reconnect.
    pub fn players(&self) -> usize {
        self.world.resource::<PlayerIndex>().len()
    }
}

/// Mutex only so the resource is `Sync`, with the world task as its one user.
#[derive(Resource, Default)]
pub(crate) struct Deferred(Mutex<VecDeque<WorldCall>>);

impl Deferred {
    pub(crate) fn pop(&mut self) -> Option<WorldCall> {
        self.calls().pop_front()
    }

    pub(crate) fn len(&mut self) -> usize {
        self.calls().len()
    }

    pub(crate) fn truncate(&mut self, len: usize) {
        self.calls().truncate(len);
    }

    fn calls(&mut self) -> &mut VecDeque<WorldCall> {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Queues `f` to run on this world after the current flush, then settles and flushes again.
pub fn defer(world: &mut World, f: impl FnOnce(&mut WorldCx<'_>) + Send + 'static) {
    world
        .get_resource_or_init::<Deferred>()
        .calls()
        .push_back(Box::new(f));
}
