//! Offline ops: their kinds, the cursor, the runner, and the driver that parks and retries.

use std::collections::HashMap;
use std::time::Duration;

use metrics::{Unit, counter, describe_counter};
use open_shen_data::{OfflineOpRow, OfflineOpSeq};
use open_shen_ecs::prelude::{
    Clock, Component, Entity, Fired, Mut, PersistEntry, PersistScope, PlayerIndex, PlayerUid,
    Repeat, SaveEnvelope, SchemaVersion, TimerId, TimerSpec, WallClock, World, changed_on_root,
    schedule,
};
use open_shen_player_core::item::{
    self, ActionReason, ChargeBackError, Currency, check_grant, count_output, grant,
};
use open_shen_proto::game::ActionReasonType;
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::{
    ListOfflineOpsReq, OfflineOp, OfflineOpNotify, ParkOfflineOpReq, TrimOfflineOpsReq, offline_op,
};
use open_shen_transport::{Broker, Context};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, Uid, UnixMillis};
use tracing::{debug, warn};

use super::queue::AfterAck;
use crate::login::LoginError;
use crate::login::born::AwaitingBornData;
use crate::multi::ServerCalls;
use crate::multi::mail::Relayed;
use crate::proto::OfflineOpCursorBin;
use crate::runtime::{RuntimeEnv, WorldCx, WorldHandle, defer};

/// Byte cap on the reason a parked op carries to dbgate.
const MAX_PARK_REASON: usize = 1024;
const LIST_PAGE: u32 = 100;
const RETRY_AFTER: Duration = Duration::from_secs(60);
const CURSOR_TAG: &str = "game/offline-op-cursor";

/// Keep in sync with the `OfflineOp` oneof in the transport crate's `offline_op.proto`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum OfflineOpKind {
    GrantItems = 1,
    GcgSettle = 2,
    FurnitureMakeHelp = 3,
    SendMail = 4,
    AuditResult = 5,
    ChargeBack = 6,
    AvatarRenameAuditResult = 7,
    ResetAvatarRename = 8,
    ExpeditionAssist = 9,
    VintageDividend = 10,
}

impl OfflineOpKind {
    pub const ALL: [Self; 10] = [
        Self::GrantItems,
        Self::GcgSettle,
        Self::FurnitureMakeHelp,
        Self::SendMail,
        Self::AuditResult,
        Self::ChargeBack,
        Self::AvatarRenameAuditResult,
        Self::ResetAvatarRename,
        Self::ExpeditionAssist,
        Self::VintageDividend,
    ];

    pub fn from_raw(raw: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u32 == raw)
    }

    /// Applied by another server, so no `OfflineOpHandler`; true for `SendMail` only.
    pub const fn is_handoff(self) -> bool {
        matches!(self, Self::SendMail)
    }

    pub const fn of(op: &offline_op::Op) -> Self {
        match op {
            offline_op::Op::GrantItems(_) => Self::GrantItems,
            offline_op::Op::GcgSettle(_) => Self::GcgSettle,
            offline_op::Op::FurnitureMakeHelp(_) => Self::FurnitureMakeHelp,
            offline_op::Op::SendMail(_) => Self::SendMail,
            offline_op::Op::AuditResult(_) => Self::AuditResult,
            offline_op::Op::ChargeBack(_) => Self::ChargeBack,
            offline_op::Op::AvatarRenameAuditResult(_) => Self::AvatarRenameAuditResult,
            offline_op::Op::ResetAvatarRename(_) => Self::ResetAvatarRename,
            offline_op::Op::ExpeditionAssist(_) => Self::ExpeditionAssist,
            offline_op::Op::VintageDividend(_) => Self::VintageDividend,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::GrantItems => "grant_items",
            Self::GcgSettle => "gcg_settle",
            Self::FurnitureMakeHelp => "furniture_make_help",
            Self::SendMail => "send_mail",
            Self::AuditResult => "audit_result",
            Self::ChargeBack => "charge_back",
            Self::AvatarRenameAuditResult => "avatar_rename_audit_result",
            Self::ResetAvatarRename => "reset_avatar_rename",
            Self::ExpeditionAssist => "expedition_assist",
            Self::VintageDividend => "vintage_dividend",
        }
    }
}

fn kind_label(raw: u32) -> &'static str {
    OfflineOpKind::from_raw(raw).map_or("unknown", OfflineOpKind::label)
}

/// The last op applied or parked; ops at or below it are never applied again.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OfflineOpCursor(pub OfflineOpSeq);

pub const OFFLINE_OP_CURSOR: PersistEntry = PersistEntry {
    tag: CURSOR_TAG,
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<OfflineOpCursor>,
    save: |cx, out| {
        let cursor = cx
            .root()
            .get::<OfflineOpCursor>()
            .copied()
            .unwrap_or_default();
        OfflineOpCursorBin {
            seq: cursor.0.0,
            ..OfflineOpCursorBin::default()
        }
        .encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let cursor = OfflineOpCursor(OfflineOpSeq(OfflineOpCursorBin::decode(bytes)?.seq));
        let root = cx.root();
        cx.world().entity_mut(root).insert(cursor);
        Ok(())
    },
};

/// Runs inside one check-then-apply step; a rejection parks the op in the dead-letter list.
pub type OfflineOpHandler = fn(&mut World, Entity, &OfflineOp) -> Result<(), OfflineOpRejected>;

/// One handler per offline op kind; the login and push paths apply ops through it.
pub type OfflineOpTable = HashMap<OfflineOpKind, OfflineOpHandler>;

#[derive(Debug, thiserror::Error)]
#[error("offline op rejected: {0}")]
pub struct OfflineOpRejected(pub String);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OfflineApplyError {
    #[error("uid {0} is not in this world")]
    NotHere(Uid),
    #[error("ops after {cursor:?} up to the pushed seq are missing")]
    Gap { cursor: OfflineOpSeq },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpOutcome {
    Applied,
    Rejected {
        reason: String,
    },
    /// Another server applies it, so the run stops before it like a rejection.
    Handoff,
}

/// Why a run stopped: every pending op applied, an op to park, or a handed-off op to relay.
#[derive(Debug, PartialEq, Eq)]
pub enum RunStop<'a> {
    Done,
    Park {
        op: &'a OfflineOpRow,
        reason: String,
    },
    Relay(&'a OfflineOpRow),
}

/// Ops past the cursor in rising seq order; a seq at or below one already yielded is skipped.
pub fn pending(
    mut cursor: OfflineOpSeq,
    rows: &[OfflineOpRow],
) -> impl Iterator<Item = &OfflineOpRow> {
    rows.iter().filter(move |row| {
        let next = row.seq > cursor;
        if next {
            cursor = row.seq;
        }
        next
    })
}

/// Applies ops past the cursor as it moves, until one leaves the world task; the cursor stays.
pub fn run<'a>(
    mut cursor: OfflineOpSeq,
    rows: &'a [OfflineOpRow],
    mut apply: impl FnMut(&OfflineOpRow) -> OpOutcome,
) -> (OfflineOpSeq, RunStop<'a>) {
    for op in pending(cursor, rows) {
        match apply(op) {
            OpOutcome::Applied => cursor = op.seq,
            OpOutcome::Rejected { mut reason } => {
                reason.truncate(reason.floor_char_boundary(MAX_PARK_REASON));
                return (cursor, RunStop::Park { op, reason });
            }
            OpOutcome::Handoff => return (cursor, RunStop::Relay(op)),
        }
    }
    (cursor, RunStop::Done)
}

/// One stored op through the handler of its kind; anything short of success is a rejection.
pub fn apply(
    world: &mut World,
    player: Entity,
    table: &OfflineOpTable,
    row: &OfflineOpRow,
) -> OpOutcome {
    let rejected = |reason: String| OpOutcome::Rejected { reason };
    let kind = OfflineOpKind::from_raw(row.kind);
    if kind.is_some_and(OfflineOpKind::is_handoff) {
        return OpOutcome::Handoff;
    }
    let Some(handler) = kind.and_then(|kind| table.get(&kind)) else {
        return rejected(format!("no handler for kind {}", row.kind));
    };
    let op = match OfflineOp::decode(&row.payload) {
        Ok(op) => op,
        Err(error) => return rejected(format!("payload does not decode: {error}")),
    };
    let payload_kind = op.op.as_ref().map(OfflineOpKind::of);
    if payload_kind != kind {
        return rejected(format!(
            "kind {} carries a {payload_kind:?} payload",
            row.kind
        ));
    }
    match handler(world, player, &op) {
        Ok(()) => OpOutcome::Applied,
        Err(OfflineOpRejected(reason)) => rejected(reason),
    }
}

/// Runtime only: the ops queued behind a park or relay, and what the driver has in flight.
#[derive(Component, Debug, Default)]
pub(crate) struct OfflineOpDriver {
    rows: Vec<OfflineOpRow>,
    /// A park or a mail relay is in flight.
    parking: bool,
    retry: Option<TimerId>,
    /// The highest cursor dbgate confirmed a trim up to.
    trimmed: OfflineOpSeq,
}

/// The cursor saved in `envelope`, which login lists the queue from before the restore.
pub(crate) fn cursor_in(envelope: &SaveEnvelope) -> OfflineOpSeq {
    let Some(part) = envelope.components.get(CURSOR_TAG) else {
        return OfflineOpSeq(0);
    };
    // A part that does not decode refuses the login at restore anyway.
    OfflineOpSeq(OfflineOpCursorBin::decode(&part.data).map_or(0, |cursor| cursor.seq))
}

/// Every op queued past `after`, a page of 100 at a time, each page on `context`.
pub(crate) async fn list(
    broker: &Broker,
    uid: Uid,
    mut after: OfflineOpSeq,
    context: &Context,
) -> Result<Vec<OfflineOpRow>, LoginError> {
    let route = broker.route(&dbgate::OFFLINE_OP_LIST);
    let mut rows = Vec::new();
    loop {
        let request = ListOfflineOpsReq {
            uid: uid.0,
            after_seq: after.0,
            limit: LIST_PAGE,
            ..ListOfflineOpsReq::default()
        };
        let rsp = broker.request(&route, &request, context).await?;
        if rsp.retcode != Retcode::SUCC.0 {
            return Err(LoginError::LoadRefused(rsp.retcode));
        }
        let page = rsp.ops.into_iter().map(|op| OfflineOpRow {
            seq: OfflineOpSeq(op.seq),
            kind: op.kind,
            payload: op.payload,
            created_at: UnixMillis(op.created_at_ms),
        });
        rows.extend(page);
        match rows.last() {
            Some(last) if rsp.more && last.seq > after => after = last.seq,
            _ => return Ok(rows),
        }
    }
}

/// Queues `rows` behind any backlog and applies what it can; a stop parks off the world task.
pub(crate) fn deliver(cx: &mut WorldCx<'_>, uid: Uid, rows: Vec<OfflineOpRow>) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if rows.is_empty() {
        return;
    }
    let cursor = cursor_of(cx.world, player);
    let driver = &mut driver_mut(cx.world, player).rows;
    driver.extend(rows.into_iter().filter(|row| row.seq > cursor));
    driver.sort_by_key(|row| row.seq);
    driver.dedup_by_key(|row| row.seq);
    resume(cx, uid);
}

fn cursor_of(world: &World, player: Entity) -> OfflineOpSeq {
    world
        .get::<OfflineOpCursor>(player)
        .copied()
        .unwrap_or_default()
        .0
}

fn set_cursor(world: &mut World, player: Entity, cursor: OfflineOpSeq) {
    if cursor > cursor_of(world, player) {
        world.entity_mut(player).insert(OfflineOpCursor(cursor));
    }
}

fn driver_mut(world: &mut World, player: Entity) -> Mut<'_, OfflineOpDriver> {
    if world.get::<OfflineOpDriver>(player).is_none() {
        world.entity_mut(player).insert(OfflineOpDriver::default());
    }
    world
        .get_mut::<OfflineOpDriver>(player)
        .expect("inserted above")
}

/// Applies the backlog until it empties or an op leaves the world task; one stop at a time.
pub(crate) fn resume(cx: &mut WorldCx<'_>, uid: Uid) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    // The born handler resumes after its burst, which the change notifies must not precede.
    if cx.world.get::<AwaitingBornData>(player).is_some() {
        return;
    }
    let mut driver = driver_mut(cx.world, player);
    if driver.parking {
        return;
    }
    let rows = std::mem::take(&mut driver.rows);
    let table = cx.env().offline_ops.clone();
    let start = cursor_of(cx.world, player);
    let (cursor, stop) = run(start, &rows, |row| {
        let outcome = apply(cx.world, player, &table, row);
        if outcome == OpOutcome::Applied {
            let kind = kind_label(row.kind);
            counter!("open_shen_game_offline_ops_applied_total", "kind" => kind).increment(1);
        }
        outcome
    });
    set_cursor(cx.world, player, cursor);
    let (stopped, step) = match stop {
        RunStop::Done => return,
        RunStop::Park { op, reason } => {
            warn!("offline op {} of {uid} parks: {reason}", op.seq.0);
            (op.clone(), Stop::Park(reason))
        }
        RunStop::Relay(op) => (op.clone(), Stop::Relay),
    };
    let mut driver = driver_mut(cx.world, player);
    driver.rows = rows
        .into_iter()
        .filter(|row| row.seq >= stopped.seq)
        .collect();
    driver.parking = true;
    // After the flush, so a login parks or relays once it is attached and has answered.
    defer(cx.world, move |cx| {
        let here = cx.env().directory.get(cx.key());
        let Some(world) = here.filter(|world| world.id() == cx.id()) else {
            return debug!("offline op stop of {uid} dropped, its world is stopping");
        };
        let env = cx.env().clone();
        let calls = crate::multi::calls(cx.world);
        let task = async move {
            match step {
                Stop::Park(reason) => park(env, world, player, uid, stopped, reason).await,
                Stop::Relay => relay(env, calls, world, player, uid, stopped).await,
            }
        };
        cx.env().login.spawn(task);
    });
}

/// What finishes a stopped run off the world task.
enum Stop {
    Park(String),
    Relay,
}

/// How a stop settled once its answer is back on the world task.
#[derive(Clone, Copy, Debug)]
enum Settled {
    Parked,
    Relayed,
    /// The named step failed; the cursor holds until a retry settles the op.
    Held(&'static str),
}

/// Off the world task; the cursor moves past the op only once dbgate holds it.
async fn park(
    env: RuntimeEnv,
    world: WorldHandle,
    player: Entity,
    uid: Uid,
    row: OfflineOpRow,
    reason: String,
) {
    let request = ParkOfflineOpReq {
        uid: uid.0,
        seq: row.seq.0,
        kind: row.kind,
        payload: row.payload,
        reason,
        replay_request: rand::random::<u64>().max(1),
        created_at: row.created_at.0,
        ..ParkOfflineOpReq::default()
    };
    let route = env.broker.route(&dbgate::OFFLINE_OP_PARK);
    let reply = env
        .broker
        .request(&route, &request, &Context::for_player(uid))
        .await;
    let parked = match reply {
        Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => true,
        Ok(rsp) => {
            warn!(
                "park of offline op {} of {uid} answered retcode {}",
                row.seq.0, rsp.retcode
            );
            false
        }
        Err(error) => {
            warn!("park of offline op {} of {uid} failed: {error}", row.seq.0);
            false
        }
    };
    let settled = if parked {
        Settled::Parked
    } else {
        Settled::Held("park")
    };
    let (seq, kind) = (row.seq, row.kind);
    if let Err(error) = world
        .run(move |cx| after_stop(cx, player, uid, seq, kind, settled))
        .await
    {
        debug!("park answer for {uid} dropped: {error}");
    }
}

/// Off the world task; multi inserts a mail once per seq, so a resend after a lost reply is safe.
async fn relay(
    env: RuntimeEnv,
    calls: ServerCalls,
    world: WorldHandle,
    player: Entity,
    uid: Uid,
    row: OfflineOpRow,
) {
    let settled = match crate::multi::mail::relay(&calls, uid, &row).await {
        Relayed::Inserted => Settled::Relayed,
        Relayed::Refused(reason) => {
            warn!("offline op {} of {uid} parks: {reason}", row.seq.0);
            return park(env, world, player, uid, row, reason).await;
        }
        Relayed::Held(reason) => {
            warn!(
                "mail relay of offline op {} of {uid} failed: {reason}",
                row.seq.0
            );
            Settled::Held("relay")
        }
    };
    let (seq, kind) = (row.seq, row.kind);
    if let Err(error) = world
        .run(move |cx| after_stop(cx, player, uid, seq, kind, settled))
        .await
    {
        debug!("relay answer for {uid} dropped: {error}");
    }
}

/// `player` is the session that stopped; a later login of the uid runs its own stop.
fn after_stop(
    cx: &mut WorldCx<'_>,
    player: Entity,
    uid: Uid,
    seq: OfflineOpSeq,
    kind: u32,
    settled: Settled,
) {
    if cx.world.resource::<PlayerIndex>().get(uid) != Some(player) {
        return debug!("{uid} left before its stop answered; its next login lists the op again");
    }
    driver_mut(cx.world, player).parking = false;
    let kind = kind_label(kind);
    match settled {
        Settled::Held(step) => {
            counter!("open_shen_game_offline_op_holds_total", "step" => step).increment(1);
            warn!(
                "offline op {} of {uid} holds the cursor until a retry settles it",
                seq.0
            );
            schedule_retry(cx.world, player);
            return;
        }
        Settled::Parked => {
            counter!("open_shen_game_offline_ops_parked_total", "kind" => kind).increment(1);
        }
        Settled::Relayed => {
            counter!("open_shen_game_offline_ops_applied_total", "kind" => kind).increment(1);
            crate::multi::mail::refetch_here(cx.world, uid);
        }
    }

    driver_mut(cx.world, player)
        .rows
        .retain(|row| row.seq > seq);
    set_cursor(cx.world, player, seq);
    resume(cx, uid);
}

/// Owned by the player, so it goes when the player leaves.
fn schedule_retry(world: &mut World, player: Entity) {
    if driver_mut(world, player).retry.is_some() {
        return;
    }
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: RETRY_AFTER,
        repeat: Repeat::Once,
        owner: player,
        callback: retry_fired,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => driver_mut(world, player).retry = Some(id),
        Err(error) => warn!("offline op retry not scheduled: {error}"),
    }
}

fn retry_fired(world: &mut World, fired: Fired) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(fired.owner) else {
        return;
    };
    driver_mut(world, fired.owner).retry = None;
    defer(world, move |cx| resume(cx, uid));
}

/// Applies `pushed` when it is the op after the cursor; else reports the gap to list.
pub fn apply_through(
    cx: &mut WorldCx<'_>,
    uid: Uid,
    upto: OfflineOpSeq,
    pushed: Option<(OfflineOpSeq, OfflineOp)>,
) -> Result<(), OfflineApplyError> {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return Err(OfflineApplyError::NotHere(uid));
    };
    let cursor = cursor_of(cx.world, player);
    let queued = cx.world.get::<OfflineOpDriver>(player);
    let known = queued
        .and_then(|driver| driver.rows.last())
        .map_or(cursor, |row| row.seq.max(cursor));
    if upto <= known {
        return Ok(());
    }
    match pushed {
        Some((seq, op)) if seq == upto && known.0.checked_add(1) == Some(seq.0) => {
            let kind = op.op.as_ref().map_or(0, |op| OfflineOpKind::of(op) as u32);
            let row = OfflineOpRow {
                seq,
                kind,
                payload: op.encode_to_vec(),
                created_at: cx.world.resource::<WallClock>().now(),
            };
            deliver(cx, uid, vec![row]);
            Ok(())
        }
        _ => Err(OfflineApplyError::Gap { cursor: known }),
    }
}

/// The push subscription's handler: the uid's world, then a list from dbgate on a gap.
pub async fn deliver_offline_ops(env: RuntimeEnv, uid: Uid, seq: OfflineOpSeq) {
    let Some(world) = env.login.locator.world_of(uid) else {
        debug!(
            "offline op {} pushed for {uid}, who is not here; its next login lists it",
            seq.0
        );
        return;
    };
    let after = match world.run(move |cx| apply_through(cx, uid, seq, None)).await {
        Ok(Ok(())) => return,
        Ok(Err(OfflineApplyError::Gap { cursor })) => cursor,
        Ok(Err(error)) => return debug!("offline op push for {uid} dropped: {error}"),
        Err(error) => return debug!("offline op push for {uid} dropped: {error}"),
    };
    let context = Context::for_player(uid);
    let rows = match list(&env.broker, uid, after, &context).await {
        Ok(rows) => rows,
        Err(error) => return warn!("offline ops of {uid} not listed after a push: {error}"),
    };
    if let Err(error) = world.run(move |cx| deliver(cx, uid, rows)).await {
        debug!("offline ops listed for {uid} dropped: {error}");
    }
}

/// Lists past the cursor for ops no push delivered, like one pushed before the attach.
pub(crate) fn catch_up(cx: &WorldCx<'_>, uid: Uid) {
    // No push carries seq MAX, so this always reports a gap and lists.
    let delivery = deliver_offline_ops(cx.env().clone(), uid, OfflineOpSeq(u64::MAX));
    cx.env().login.spawn(delivery);
}

pub(crate) fn on_push(env: &RuntimeEnv, notify: OfflineOpNotify) {
    let delivery = deliver_offline_ops(env.clone(), Uid(notify.uid), OfflineOpSeq(notify.seq));
    env.login.spawn(delivery);
}

/// What a save of `player` trims once written: every save asks until dbgate confirms a trim.
pub(crate) fn after_ack(world: &World, player: Entity) -> AfterAck {
    let cursor = cursor_of(world, player);
    let trimmed = world
        .get::<OfflineOpDriver>(player)
        .map_or(OfflineOpSeq(0), |driver| driver.trimmed);
    if cursor <= trimmed {
        return AfterAck::Nothing;
    }
    AfterAck::TrimOfflineOps { upto: cursor }
}

/// Every op at or below `upto` was applied or parked, so dbgate drops the rows.
pub(crate) fn trim(env: &RuntimeEnv, uid: Uid, upto: OfflineOpSeq) {
    let task_env = env.clone();
    env.login.spawn(async move {
        let env = task_env;
        let request = TrimOfflineOpsReq {
            uid: uid.0,
            upto_seq: upto.0,
            ..TrimOfflineOpsReq::default()
        };
        let route = env.broker.route(&dbgate::OFFLINE_OP_TRIM);
        let context = Context::for_player(uid);
        match env.broker.request(&route, &request, &context).await {
            Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => {}
            Ok(rsp) => return debug!("trim of {uid} answered retcode {}", rsp.retcode),
            Err(error) => return debug!("trim of {uid} failed, a later save asks again: {error}"),
        }
        let Some(world) = env.login.locator.world_of(uid) else {
            return;
        };
        let trimmed = move |cx: &mut WorldCx<'_>| {
            if let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) {
                let mut driver = driver_mut(cx.world, player);
                driver.trimmed = driver.trimmed.max(upto);
            }
        };
        if let Err(error) = world.run(trimmed).await {
            debug!("trim of {uid} confirmed after its world stopped: {error}");
        }
    });
}

/// `GrantItems`: the strict bag check, then the grant; a refused check parks the op.
pub(crate) fn grant_items(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::GrantItems(grant_op)) = &op.op else {
        return Err(OfflineOpRejected("not a grant".to_owned()));
    };
    let Ok(reason) = i32::try_from(grant_op.reason) else {
        return Err(OfflineOpRejected(format!(
            "reason {} is out of range",
            grant_op.reason
        )));
    };
    let items: Vec<ItemCount> = grant_op
        .items
        .iter()
        .cloned()
        .map(ItemCount::from)
        .collect();
    let limit = ItemLimitType(grant_op.item_limit_type);
    // A mail's caps were checked at its claim; a GM grant's limit type skips them and the total.
    let grant_limit = match limit {
        ItemLimitType::GM => limit,
        _ => ItemLimitType::NONE,
    };
    // No exceed notify: the player never asked for this grant, and the op parks instead.
    let reason = ActionReason {
        is_show_check_add_item_exceed_limit_notify: false,
        ..ActionReason::limited(ActionReasonType(reason), grant_limit)
    };
    if let Err(retcode) = check_grant(world, player, &items, reason) {
        return Err(OfflineOpRejected(format!(
            "bag check refused with retcode {}",
            retcode.0
        )));
    }
    // The claim checked the caps; one filled since must not cut what already left the mail.
    count_output(world, player, &items, limit);
    grant(world, player, &items, reason);
    Ok(())
}

/// `ChargeBack`: the currency past 0 into debt; one that carries no debt parks the op.
pub(crate) fn charge_back(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::ChargeBack(charge)) = &op.op else {
        return Err(OfflineOpRejected("not a charge back".to_owned()));
    };
    let Some(currency) = Currency::from_item(ItemId(charge.currency)) else {
        return Err(OfflineOpRejected(format!(
            "item {} is no currency",
            charge.currency
        )));
    };
    if currency.debt_prop().is_none() {
        let error = ChargeBackError::NoDebt(currency);
        return Err(OfflineOpRejected(error.to_string()));
    }
    // Official `subCoinNegativeOp` skips a zero amount, so no prop notify goes out.
    if charge.amount == 0 {
        return Ok(());
    }
    item::charge_back(world, player, currency, charge.amount)
        .map_err(|error| OfflineOpRejected(error.to_string()))
}

pub fn describe_metrics() {
    describe_counter!(
        "open_shen_game_offline_ops_applied_total",
        Unit::Count,
        "Offline ops applied by their handler, by kind"
    );
    describe_counter!(
        "open_shen_game_offline_ops_parked_total",
        Unit::Count,
        "Offline ops parked after a rejection or a missing handler, by kind"
    );
    describe_counter!(
        "open_shen_game_offline_op_holds_total",
        Unit::Count,
        "Parks that failed and held the cursor, by step"
    );
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{
        GameData, PlayerIndex, Registrar, WorldInit, WorldKind, WorldRole, spawn_player,
    };
    use open_shen_player_core::item::{CurrencyDebt, ItemLimitRecords, ObtainTotals, count};
    use open_shen_resources::{
        ItemLimitKey, ItemLimits, ItemTables, MaterialRow, OutputLimit, ResourcePack, Table,
    };
    use open_shen_transport::proto::{
        ChargeBack, GrantItems, ParkOfflineOpRsp, SavePlayerRsp, SaveResult, TrimOfflineOpsRsp,
    };
    use open_shen_types::{CloseReason, ItemType};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::born::tests::saved_offline;
    use crate::runtime::WorldHandle;
    use crate::runtime::testing::{
        Harness, fixture_pack, game_broker, login_registry, test_pack, until, within,
    };
    use crate::save::{LeaveReason, leave_world, save_now};

    pub(crate) const UID: u32 = 10001;
    /// The test grant handler refuses a grant logged under this reason.
    pub(crate) const REFUSED: u32 = 99;

    fn op(seq: u64) -> OfflineOpRow {
        OfflineOpRow {
            seq: OfflineOpSeq(seq),
            kind: 1,
            payload: Vec::new(),
            created_at: UnixMillis(0),
        }
    }

    fn rejected(reason: &str) -> OpOutcome {
        OpOutcome::Rejected {
            reason: reason.to_owned(),
        }
    }

    pub(crate) fn grant_op(count: u32, reason: u32) -> OfflineOp {
        grant_of(ItemId(202), count, reason)
    }

    pub(crate) fn grant_of(item: ItemId, count: u32, reason: u32) -> OfflineOp {
        let items = vec![ItemCount { item, count }.into()];
        let grant = GrantItems {
            items,
            reason,
            ..GrantItems::default()
        };
        OfflineOp {
            op: Some(offline_op::Op::GrantItems(grant)),
            ..OfflineOp::default()
        }
    }

    pub(crate) fn row(seq: u64, op: &OfflineOp) -> OfflineOpRow {
        let kind = op.op.as_ref().map_or(0, |op| OfflineOpKind::of(op) as u32);
        OfflineOpRow {
            seq: OfflineOpSeq(seq),
            kind,
            payload: op.encode_to_vec(),
            created_at: UnixMillis(1_000),
        }
    }

    /// Runtime only: the item counts the test grant handler added.
    #[derive(Component, Default)]
    pub(crate) struct Granted(pub u32);

    fn test_grant(
        world: &mut World,
        player: Entity,
        op: &OfflineOp,
    ) -> Result<(), OfflineOpRejected> {
        let Some(offline_op::Op::GrantItems(grant)) = &op.op else {
            return Err(OfflineOpRejected("not a grant".to_owned()));
        };
        if grant.reason == REFUSED {
            return Err(OfflineOpRejected("bag full".to_owned()));
        }
        let count: u32 = grant.items.iter().map(|item| item.count).sum();
        let mut entity = world.entity_mut(player);
        let total = entity.get::<Granted>().map_or(0, |granted| granted.0);
        entity.insert(Granted(total + count));
        Ok(())
    }

    pub(crate) fn grant_table() -> OfflineOpTable {
        OfflineOpTable::from([(OfflineOpKind::GrantItems, test_grant as OfflineOpHandler)])
    }

    #[test]
    fn offline_ops_at_or_below_the_cursor_are_skipped() {
        let rows = [op(3), op(4), op(5), op(5), op(4), op(6)];
        let seqs: Vec<u64> = pending(OfflineOpSeq(4), &rows).map(|op| op.seq.0).collect();
        assert_eq!(seqs, [5, 6]);
    }

    #[test]
    fn offline_ops_apply_in_sequence_order_and_advance_the_cursor() {
        let rows = [op(1), op(2), op(5)];
        let mut applied = Vec::new();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| {
            applied.push(op.seq.0);
            OpOutcome::Applied
        });
        assert_eq!(applied, [1, 2, 5]);
        assert_eq!((cursor, stop), (OfflineOpSeq(5), RunStop::Done));
    }

    #[test]
    fn a_rejected_offline_op_is_parked_before_the_cursor_passes_it() {
        let rows = [op(1), op(2)];
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| match op.seq.0 {
            2 => rejected("bag full"),
            _ => OpOutcome::Applied,
        });
        assert_eq!(cursor, OfflineOpSeq(1));
        let reason = "bag full".to_owned();
        assert_eq!(
            stop,
            RunStop::Park {
                op: &rows[1],
                reason
            }
        );
    }

    #[test]
    fn ops_after_a_rejected_op_wait_for_its_park() {
        let rows = [op(1), op(2), op(3)];
        let mut applied = Vec::new();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| {
            applied.push(op.seq.0);
            match op.seq.0 {
                2 => rejected("unknown item"),
                _ => OpOutcome::Applied,
            }
        });
        assert_eq!(applied, [1, 2]);
        let RunStop::Park { op: parked, .. } = stop else {
            panic!("op 2 should stop the run, got {stop:?}");
        };
        assert_eq!(cursor, OfflineOpSeq(1));

        let (cursor, stop) = run(parked.seq, &rows, |op| {
            applied.push(op.seq.0);
            OpOutcome::Applied
        });
        assert_eq!(applied, [1, 2, 3]);
        assert_eq!((cursor, stop), (OfflineOpSeq(3), RunStop::Done));
    }

    #[test]
    fn a_seq_the_run_already_passed_is_skipped() {
        let rows = [op(5), op(5), op(3), op(6)];
        let mut applied = Vec::new();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| {
            applied.push(op.seq.0);
            OpOutcome::Applied
        });
        assert_eq!(applied, [5, 6]);
        assert_eq!((cursor, stop), (OfflineOpSeq(6), RunStop::Done));
    }

    #[test]
    fn a_handoff_outcome_stops_the_run_before_the_op_for_relay() {
        let rows = [op(1), op(2), op(3)];
        let mut applied = Vec::new();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |op| {
            applied.push(op.seq.0);
            match op.seq.0 {
                2 => OpOutcome::Handoff,
                _ => OpOutcome::Applied,
            }
        });
        assert_eq!(applied, [1, 2]);
        assert_eq!((cursor, stop), (OfflineOpSeq(1), RunStop::Relay(&rows[1])));
    }

    fn parked_reason(reason: &str) -> String {
        let rows = [op(1)];
        match run(OfflineOpSeq(0), &rows, |_| rejected(reason)) {
            (_, RunStop::Park { reason, .. }) => reason,
            (_, stop) => panic!("a rejected op should park, got {stop:?}"),
        }
    }

    #[test]
    fn a_long_rejection_reason_is_cut_at_1024_bytes_on_a_char_boundary() {
        let reason = format!("{}{}", "a".repeat(1023), "é".repeat(10));
        let cut = parked_reason(&reason);
        assert_eq!(cut.len(), 1023);
        assert!(reason.starts_with(&cut));

        let ascii = "b".repeat(2000);
        assert_eq!(parked_reason(&ascii).len(), 1024);
        assert_eq!(parked_reason("short"), "short");
    }

    #[test]
    fn offline_op_kind_numbers_match_the_oneof_field_numbers() {
        let ops = [
            offline_op::Op::GrantItems(GrantItems::default()),
            offline_op::Op::FurnitureMakeHelp(Default::default()),
            offline_op::Op::SendMail(Default::default()),
            offline_op::Op::AuditResult(Default::default()),
            offline_op::Op::ChargeBack(Default::default()),
            offline_op::Op::AvatarRenameAuditResult(Default::default()),
            offline_op::Op::ResetAvatarRename(Default::default()),
            offline_op::Op::ExpeditionAssist(Default::default()),
            offline_op::Op::VintageDividend(Default::default()),
        ];
        for variant in ops {
            let kind = OfflineOpKind::of(&variant);
            let op = OfflineOp {
                op: Some(variant),
                ..OfflineOp::default()
            };
            let field = op.encode_to_vec()[0] >> 3;
            assert_eq!(u32::from(field), kind as u32, "{kind:?}");
            assert_eq!(OfflineOpKind::from_raw(kind as u32), Some(kind));
        }
    }

    fn world_with_player() -> (World, Entity) {
        world_on(test_pack())
    }

    fn world_on(pack: ResourcePack) -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.insert_resource(GameData(Arc::new(pack)));
        let player = spawn_player(&mut world, Uid(UID)).unwrap();
        (world, player)
    }

    #[test]
    fn an_offline_op_kind_without_a_handler_is_parked_with_its_kind_in_the_reason() {
        let (mut world, player) = world_with_player();
        let mut charge_back = row(1, &grant_op(1, 0));
        charge_back.kind = OfflineOpKind::ChargeBack as u32;
        let rows = [charge_back];
        let table = grant_table();
        let (cursor, stop) = run(OfflineOpSeq(0), &rows, |row| {
            apply(&mut world, player, &table, row)
        });
        assert_eq!(cursor, OfflineOpSeq(0));
        let RunStop::Park { reason, .. } = stop else {
            panic!("an op without a handler parks, got {stop:?}");
        };
        assert_eq!(reason, "no handler for kind 6");
    }

    #[test]
    fn a_handoff_kind_without_a_handler_is_not_parked() {
        let (mut world, player) = world_with_player();
        let mut mail = row(1, &grant_op(1, 0));
        mail.kind = OfflineOpKind::SendMail as u32;
        let outcome = apply(&mut world, player, &grant_table(), &mail);
        assert_eq!(outcome, OpOutcome::Handoff);
        assert!(OfflineOpKind::SendMail.is_handoff());
        let others = OfflineOpKind::ALL
            .into_iter()
            .filter(|kind| kind.is_handoff());
        assert_eq!(others.count(), 1);
    }

    #[test]
    fn an_op_whose_payload_is_another_kind_is_rejected() {
        let (mut world, player) = world_with_player();
        let mut row = row(1, &grant_op(1, 0));
        row.kind = OfflineOpKind::AuditResult as u32;
        let table = OfflineOpTable::from([(OfflineOpKind::AuditResult, test_grant as _)]);
        let outcome = apply(&mut world, player, &table, &row);
        assert!(matches!(outcome, OpOutcome::Rejected { .. }), "{outcome:?}");
        assert!(world.get::<Granted>(player).is_none());
    }

    #[test]
    fn a_grant_of_an_item_the_pack_lacks_is_rejected() {
        let (mut world, player) = world_on(fixture_pack());
        let unknown = grant_of(ItemId(999_999), 5, 0);
        let rejected = grant_items(&mut world, player, &unknown);
        assert!(rejected.is_err());
    }

    /// `ore` stacks to 100 and `BLOSSOM_CHEST_DROP` caps it at 1, forbidding past 2.
    fn capped_ore_pack(ore: ItemId) -> ResourcePack {
        let row = MaterialRow {
            id: ore,
            item_type: ItemType::Material,
            stack_limit: 100,
            ..MaterialRow::default()
        };
        let key = ItemLimitKey {
            item_type: ItemType::Material,
            index: ore.0,
        };
        let capped = OutputLimit {
            caps: [(key, 1)].into(),
            forbiddable: [key].into(),
            ..OutputLimit::default()
        };
        let items = ItemTables {
            materials: Table::from_rows("materials", vec![row]).unwrap(),
            item_limits: ItemLimits([(ItemLimitType::BLOSSOM_CHEST_DROP, capped)].into()),
            ..ItemTables::default()
        };
        let mut pack = test_pack();
        pack.set_item(items);

        pack
    }

    /// A world of player-core alone on `pack`, with its owner restored.
    fn core_world(pack: ResourcePack) -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_player_core::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: Uid(UID),
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
            now: UnixMillis(1_795_003_200_000),
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        let player = registry
            .restore_player(
                &mut world,
                Uid(UID),
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();

        (world, player)
    }

    #[test]
    fn a_grant_applied_after_its_cap_filled_arrives_whole_and_is_counted() {
        let ore = ItemId(104_001);
        let (mut world, player) = core_world(capped_ore_pack(ore));

        let limited = |count| {
            let mut op = grant_of(ore, count, ActionReasonType::MAIL_ATTACHMENT.0 as u32);
            if let Some(offline_op::Op::GrantItems(grant)) = &mut op.op {
                grant.item_limit_type = ItemLimitType::BLOSSOM_CHEST_DROP.0;
            }
            op
        };

        grant_items(&mut world, player, &limited(2)).unwrap();
        grant_items(&mut world, player, &limited(3)).unwrap();

        assert_eq!(count(&world, player, ore), 5);
        let records = world.get::<ItemLimitRecords>(player).unwrap();
        let key = ItemLimitKey {
            item_type: ItemType::Material,
            index: ore.0,
        };
        assert_eq!(
            records.0[&ItemLimitType::BLOSSOM_CHEST_DROP].counts[&key],
            5
        );
    }

    #[test]
    fn an_admin_give_under_gm_skips_the_lifetime_item_limit() {
        let keepsake = ItemId(101_501);
        let row = MaterialRow {
            id: keepsake,
            item_type: ItemType::Material,
            stack_limit: 100,
            global_item_limit: 10,
            ..MaterialRow::default()
        };
        let mut pack = test_pack();
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![row]).unwrap(),
            ..ItemTables::default()
        });
        let (mut world, player) = core_world(pack);
        let mut give = grant_of(keepsake, 20, ActionReasonType::GM.0 as u32);
        if let Some(offline_op::Op::GrantItems(grant)) = &mut give.op {
            grant.item_limit_type = ItemLimitType::GM.0;
        }

        grant_items(&mut world, player, &give).unwrap();

        assert_eq!(count(&world, player, keepsake), 20);
        assert_eq!(world.get::<ObtainTotals>(player), None);
    }

    fn charge_back_of(currency: u32, amount: u32) -> OfflineOp {
        let charge = ChargeBack {
            currency,
            amount,
            ..ChargeBack::default()
        };
        OfflineOp {
            op: Some(offline_op::Op::ChargeBack(charge)),
            ..OfflineOp::default()
        }
    }

    fn debt(world: &World, player: Entity, currency: Currency) -> u32 {
        world
            .get::<CurrencyDebt>(player)
            .map_or(0, |debt| debt.get(currency))
    }

    #[test]
    fn a_charge_back_op_owes_what_the_player_does_not_hold() {
        let (mut world, player) = world_on(fixture_pack());
        let op = charge_back_of(Currency::Primogem.item_id().0, 100);
        charge_back(&mut world, player, &op).unwrap();
        assert_eq!(debt(&world, player, Currency::Primogem), 100);
        assert_eq!(count(&world, player, Currency::Primogem.item_id()), 0);
    }

    #[test]
    fn a_charge_back_op_of_an_item_that_carries_no_debt_is_rejected() {
        let (mut world, player) = world_on(fixture_pack());
        for item in [Currency::Resin.item_id().0, 102, 999_999] {
            let rejected = charge_back(&mut world, player, &charge_back_of(item, 5));
            assert!(rejected.is_err(), "{item}");
        }
        let nothing = charge_back_of(Currency::Resin.item_id().0, 0);
        assert!(charge_back(&mut world, player, &nothing).is_err());
        assert!(world.get::<CurrencyDebt>(player).is_none());
    }

    #[test]
    fn a_charge_back_op_of_nothing_applies_and_owes_nothing() {
        let (mut world, player) = world_on(fixture_pack());
        let op = charge_back_of(Currency::Mora.item_id().0, 0);
        charge_back(&mut world, player, &op).unwrap();
        assert_eq!(debt(&world, player, Currency::Mora), 0);
    }

    #[tokio::test]
    async fn every_list_page_carries_the_context_it_was_given() {
        use open_shen_transport::{
            BrokerConfig, Delivery, Identity, QueueGroup, Region, Scope, ServerId, ServiceKind,
            TraceId,
        };

        let (bus, game) = game_broker();
        let scope = Scope::Region(Region::new("dev").unwrap());
        let server = ServerId::new(1).unwrap();
        let identity = Identity::new(scope, ServiceKind::Dbgate, server).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let dbgate_broker = Broker::in_process(&bus, identity, &config);
        let route = dbgate_broker.route(&dbgate::OFFLINE_OP_LIST);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
        let mut lists = dbgate_broker.serve(&route, group).await.unwrap();
        let login = Context {
            trace: TraceId::new(0x0A0B),
            uid: Some(Uid(UID)),
        };

        let listing =
            tokio::spawn(async move { list(&game, Uid(UID), OfflineOpSeq(0), &login).await });
        let request = within(lists.next()).await.unwrap();
        assert_eq!(request.context.trace, TraceId::new(0x0A0B));
        let empty = open_shen_transport::proto::ListOfflineOpsRsp {
            retcode: Retcode::SUCC.0,
            ..Default::default()
        };
        request.reply(&empty).await.unwrap();
        assert!(listing.await.unwrap().unwrap().is_empty());
    }

    #[test]
    fn the_cursor_part_encodes_to_the_envelope_golden_bytes() {
        let mut out = Vec::new();
        OfflineOpCursorBin {
            seq: 7,
            ..OfflineOpCursorBin::default()
        }
        .encode(&mut out);
        assert_eq!(out, [0x08, 0x07]);
        let mut envelope = SaveEnvelope::default();
        let blob = open_shen_ecs::prelude::StoredBlob {
            schema: SchemaVersion(1),
            data: Arc::from(out.as_slice()),
        };
        envelope.components.insert(CURSOR_TAG.to_owned(), blob);
        assert_eq!(cursor_in(&envelope), OfflineOpSeq(7));
        assert_eq!(cursor_in(&SaveEnvelope::default()), OfflineOpSeq(0));
    }

    async fn harness(ops: &[OfflineOpRow]) -> Harness {
        let login_save = LoginSaveConfig::default();
        let mut harness =
            Harness::with_offline_ops(login_registry(), login_save, grant_table()).await;
        harness.dbgate.queue_offline_ops(ops);
        harness.log_in_new(7, UID).await;
        // The login's own list, then the catch-up once attached.
        until(|| harness.dbgate.lists() == 2).await;
        harness
    }

    /// The test grant total and the cursor of the logged-in player.
    pub(crate) async fn state(harness: &Harness) -> (u32, OfflineOpSeq) {
        state_in(&harness.world(UID)).await
    }

    async fn state_in(world: &WorldHandle) -> (u32, OfflineOpSeq) {
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                let granted = cx
                    .world
                    .get::<Granted>(player)
                    .map_or(0, |granted| granted.0);
                let cursor = cx.world.get::<OfflineOpCursor>(player).copied();
                (granted, cursor.unwrap_or_default().0)
            })
            .await
            .unwrap()
    }

    async fn push(harness: &Harness, seq: u64, op: OfflineOp) -> Result<(), OfflineApplyError> {
        let pushed = Some((OfflineOpSeq(seq), op));
        harness
            .world(UID)
            .run(move |cx| apply_through(cx, Uid(UID), OfflineOpSeq(seq), pushed))
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn listed_ops_apply_at_login_and_move_the_cursor() {
        let harness = harness(&[row(1, &grant_op(3, 0)), row(2, &grant_op(4, 0))]).await;
        assert_eq!(state(&harness).await, (7, OfflineOpSeq(2)));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_pushed_op_right_after_the_cursor_applies_without_listing() {
        let harness = harness(&[row(1, &grant_op(3, 0))]).await;
        let listed = harness.dbgate.lists();
        push(&harness, 2, grant_op(4, 0)).await.unwrap();
        assert_eq!(state(&harness).await, (7, OfflineOpSeq(2)));
        assert_eq!(harness.dbgate.lists(), listed);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_pushed_op_past_a_gap_reports_the_gap() {
        let harness = harness(&[row(1, &grant_op(3, 0))]).await;
        let gap = push(&harness, 3, grant_op(4, 0)).await;
        let cursor = OfflineOpSeq(1);
        assert_eq!(gap, Err(OfflineApplyError::Gap { cursor }));
        assert_eq!(state(&harness).await, (3, cursor));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_pushed_op_at_or_below_the_cursor_is_skipped() {
        let harness = harness(&[row(1, &grant_op(3, 0)), row(2, &grant_op(4, 0))]).await;
        push(&harness, 2, grant_op(100, 0)).await.unwrap();
        push(&harness, 1, grant_op(100, 0)).await.unwrap();
        assert_eq!(state(&harness).await, (7, OfflineOpSeq(2)));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_pushed_op_without_a_seq_after_the_cursor_is_listed_from_dbgate() {
        let mut harness = harness(&[row(1, &grant_op(3, 0))]).await;
        harness.dbgate.queue_offline_ops(&[row(2, &grant_op(4, 0))]);
        let env = harness.env.clone();
        deliver_offline_ops(env, Uid(UID), OfflineOpSeq(2)).await;
        assert_eq!(state(&harness).await, (7, OfflineOpSeq(2)));
        assert!(harness.dbgate.lists() >= 2);
        harness.dbgate.no_park().await;
        harness.shutdown().await;
    }

    pub(crate) async fn answer_park(harness: &mut Harness, retcode: Retcode) -> ParkOfflineOpReq {
        let request = harness.dbgate.next_park().await;
        reply_park(request, retcode).await
    }

    async fn reply_park(
        request: open_shen_transport::Request<ParkOfflineOpReq, ParkOfflineOpRsp>,
        retcode: Retcode,
    ) -> ParkOfflineOpReq {
        let park = request.message.clone();
        let reply = ParkOfflineOpRsp {
            retcode: retcode.0,
            ..ParkOfflineOpRsp::default()
        };
        request.reply(&reply).await.unwrap();
        park
    }

    async fn leave_and_save(harness: &mut Harness) -> (Vec<u8>, u32) {
        let leave = |cx: &mut WorldCx<'_>| {
            leave_world(cx, Uid(UID), LeaveReason::Kick(CloseReason::ServerKick));
        };
        harness.world(UID).run(leave).await.unwrap();
        saved_offline(harness).await
    }

    async fn log_in_saved(harness: &mut Harness, (blob, version): (Vec<u8>, u32)) {
        harness.start_login(8, UID);
        harness.node.commit().await;
        harness.answer_load(Some(blob), version).await;
        harness.gate.login_rsp(8).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_rejected_op_is_parked_before_the_cursor_passes_it() {
        let refused = row(2, &grant_op(4, REFUSED));
        let ops = [
            row(1, &grant_op(3, 0)),
            refused.clone(),
            row(3, &grant_op(5, 0)),
        ];
        let mut harness = harness(&ops).await;
        assert_eq!(state(&harness).await, (3, OfflineOpSeq(1)));
        let park = answer_park(&mut harness, Retcode::SUCC).await;
        assert_eq!((park.uid, park.seq, park.kind), (UID, 2, 1));
        assert_eq!(
            (park.payload, park.reason),
            (refused.payload, "bag full".to_owned())
        );
        assert_eq!(park.created_at, 1_000);
        assert_ne!(park.replay_request, 0);
        within(async {
            while state(&harness).await != (8, OfflineOpSeq(3)) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_op_without_a_handler_is_parked_with_its_kind_in_the_reason() {
        let mut charge_back = row(1, &grant_op(1, 0));
        charge_back.kind = OfflineOpKind::ChargeBack as u32;
        let mut harness = harness(&[charge_back]).await;
        let park = answer_park(&mut harness, Retcode::SUCC).await;
        assert_eq!(
            (park.kind, park.reason.as_str()),
            (6, "no handler for kind 6")
        );
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_park_leaves_the_cursor_before_the_op() {
        let mut harness = harness(&[row(1, &grant_op(4, REFUSED))]).await;
        answer_park(&mut harness, Retcode::FAIL).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(state(&harness).await, (0, OfflineOpSeq(0)));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_park_keeps_the_cursor_and_retries_after_sixty_seconds() {
        let mut harness = harness(&[row(1, &grant_op(4, REFUSED))]).await;
        answer_park(&mut harness, Retcode::FAIL).await;
        tokio::time::sleep(Duration::from_secs(59)).await;
        harness.dbgate.no_park().await;
        assert_eq!(state(&harness).await, (0, OfflineOpSeq(0)));
        tokio::time::sleep(Duration::from_secs(2)).await;
        let park = answer_park(&mut harness, Retcode::SUCC).await;
        assert_eq!(park.seq, 1);
        within(async {
            while state(&harness).await != (0, OfflineOpSeq(1)) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        harness.shutdown().await;
    }

    async fn retry_scheduled(harness: &Harness) {
        let scheduled = |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            let driver = cx.world.get::<OfflineOpDriver>(player);
            driver.is_some_and(|driver| driver.retry.is_some())
        };
        within(async {
            while !harness.world(UID).run(scheduled).await.unwrap() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_retry_timer_stops_when_the_player_leaves() {
        let mut harness = harness(&[row(1, &grant_op(4, REFUSED))]).await;
        answer_park(&mut harness, Retcode::FAIL).await;
        retry_scheduled(&harness).await;
        let saved = leave_and_save(&mut harness).await;
        // Back inside the world's idle unload, so a leaked retry would still fire at 60 s.
        tokio::time::sleep(Duration::from_secs(20)).await;
        log_in_saved(&mut harness, saved).await;
        answer_park(&mut harness, Retcode::FAIL).await;
        tokio::time::sleep(Duration::from_secs(50)).await;
        harness.dbgate.no_park().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_park_answer_for_a_session_that_left_is_dropped() {
        let mut harness = harness(&[row(1, &grant_op(4, REFUSED))]).await;
        let first = harness.dbgate.next_park().await;
        let saved = leave_and_save(&mut harness).await;
        log_in_saved(&mut harness, saved).await;
        let _second = harness.dbgate.next_park().await;
        reply_park(first, Retcode::FAIL).await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        harness.dbgate.no_park().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_park_answered_before_the_player_is_in_the_locator_still_moves_the_cursor() {
        let ops = [row(1, &grant_op(4, REFUSED)), row(2, &grant_op(3, 0))];
        let mut harness = harness(&ops).await;
        let world = harness.world(UID);
        // As between the login's restore and its attach.
        let locator = &harness.env.login.locator;
        locator.remove_from(Uid(UID), world.id());
        answer_park(&mut harness, Retcode::SUCC).await;
        within(async {
            while state_in(&world).await != (3, OfflineOpSeq(2)) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_op_queued_after_the_login_listed_applies_without_a_push() {
        let login_save = LoginSaveConfig::default();
        let mut harness =
            Harness::with_offline_ops(login_registry(), login_save, grant_table()).await;
        harness.dbgate.queue_offline_ops(&[row(1, &grant_op(3, 0))]);
        let late = [row(2, &grant_op(4, 0))];
        harness.dbgate.queue_offline_ops_after_the_next_list(&late);
        harness.log_in_new(7, UID).await;
        within(async {
            while state(&harness).await != (7, OfflineOpSeq(2)) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        harness.shutdown().await;
    }

    async fn trim_asked(world: &WorldHandle) -> AfterAck {
        let asked = |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            after_ack(cx.world, player)
        };
        world.run(asked).await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn every_save_asks_for_the_trim_until_dbgate_confirms_it() {
        let mut harness = harness(&[row(1, &grant_op(3, 0))]).await;
        let world = harness.world(UID);
        let upto = OfflineOpSeq(1);
        let trim_upto = AfterAck::TrimOfflineOps { upto };
        assert_eq!(trim_asked(&world).await, trim_upto);
        assert_eq!(trim_asked(&world).await, trim_upto);
        trim(&harness.env, Uid(UID), upto);
        let request = harness.dbgate.next_trim().await;
        assert_eq!((request.message.uid, request.message.upto_seq), (UID, 1));
        assert!(request.message.dead.is_empty());
        let reply = TrimOfflineOpsRsp {
            retcode: Retcode::SUCC.0,
            ..TrimOfflineOpsRsp::default()
        };
        request.reply(&reply).await.unwrap();
        within(async {
            while trim_asked(&world).await != AfterAck::Nothing {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_retried_behind_a_newer_one_still_trims() {
        let mut harness = harness(&[row(1, &grant_op(3, 0))]).await;
        let save = |cx: &mut WorldCx<'_>| save_now(cx, Uid(UID));
        harness.world(UID).run(save).await.unwrap();
        let first = harness.dbgate.next_save().await;
        harness.world(UID).run(save).await.unwrap();
        let failed = SavePlayerRsp {
            retcode: Retcode::FAIL.0,
            ..SavePlayerRsp::default()
        };
        first.reply(&failed).await.unwrap();
        let second = harness.dbgate.next_save().await;
        let written = SavePlayerRsp {
            retcode: Retcode::SUCC.0,
            result: SaveResult::WRITTEN,
            stored_data_version: second.message.data_version,
            ..SavePlayerRsp::default()
        };
        second.reply(&written).await.unwrap();
        let request = harness.dbgate.next_trim().await;
        assert_eq!(request.message.upto_seq, 1);
        harness.shutdown().await;
    }

    /// Saves now and answers with `result`, as if dbgate stored our own version.
    async fn save_answered(harness: &mut Harness, result: SaveResult) {
        let save = |cx: &mut WorldCx<'_>| save_now(cx, Uid(UID));
        harness.world(UID).run(save).await.unwrap();

        let request = harness.dbgate.next_save().await;
        let reply = SavePlayerRsp {
            retcode: Retcode::SUCC.0,
            result,
            stored_data_version: request.message.data_version,
            ..SavePlayerRsp::default()
        };
        request.reply(&reply).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_written_save_trims_up_to_the_cursor() {
        let mut harness = harness(&[row(1, &grant_op(3, 0))]).await;
        save_answered(&mut harness, SaveResult::WRITTEN).await;
        assert_eq!(harness.dbgate.next_trim().await.message.upto_seq, 1);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_superseded_save_does_not_trim_and_the_next_written_one_does() {
        let mut harness = harness(&[row(1, &grant_op(3, 0))]).await;
        save_answered(&mut harness, SaveResult::SUPERSEDED).await;
        harness.dbgate.no_trim().await;

        save_answered(&mut harness, SaveResult::WRITTEN).await;
        assert_eq!(harness.dbgate.next_trim().await.message.upto_seq, 1);
        harness.shutdown().await;
    }

    // dbgate answers an equal version WRITTEN, so this reply only pins the `Stale` arm.
    #[tokio::test(start_paused = true)]
    async fn a_stale_save_of_our_own_version_does_not_trim() {
        let mut harness = harness(&[row(1, &grant_op(3, 0))]).await;
        save_answered(&mut harness, SaveResult::STALE).await;
        harness.dbgate.no_trim().await;
        harness.shutdown().await;
    }
}
