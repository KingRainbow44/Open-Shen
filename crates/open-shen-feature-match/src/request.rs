//! Starting, cancelling and confirming a match, the intents to multi and multi's replies.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::dungeon_records::DungeonRecords;
use open_shen_proto::game::{
    MatchReason, MatchType, MpSettingType, OnlinePlayerInfo, PlayerCancelMatchReq,
    PlayerCancelMatchRsp, PlayerConfirmMatchReq, PlayerConfirmMatchRsp, PlayerStartMatchReq,
    PlayerStartMatchRsp, ProfilePicture,
};
use open_shen_types::{DungeonId, Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::MAX_WORLD_PLAYERS;
use crate::facts::MatchFacts;
use crate::match_state::{self, MatchReply, MatchState, MatchTarget, RemoveReason, join, secs};
use crate::punish::{self, MatchPunish};

/// The open state the availability check reads.
const OPEN_STATE_MULTIPLAYER: OpenStateId = OpenStateId(49);

/// The game executes it with `R.multi.match.unit.add` and answers with `on_match_reply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartMatch {
    pub uid: Uid,
    pub target: MatchTarget,
    /// Host first.
    pub players: Vec<MatchPlayer>,
    /// The unit's match params: a general team draws one its units share.
    pub params: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CancelMatch {
    pub uid: Uid,
    pub reason: RemoveReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfirmMatch {
    pub uid: Uid,
    pub reply: MatchReply,
}

/// The host's world membership, for the unit multi keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportMatchMember {
    pub host: Uid,
    pub uid: Uid,
    pub joined: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncMatchUnit {
    pub uid: Uid,
    pub players: Vec<MatchPlayer>,
}

impl Intent for StartMatch {}
impl Intent for CancelMatch {}
impl Intent for ConfirmMatch {}
impl Intent for ReportMatchMember {}
impl Intent for SyncMatchUnit {}

/// A refused start: the retcode and, for a ban or a punishment, when it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchRefusal {
    pub retcode: Retcode,
    pub punish_end: Option<UnixMillis>,
}

impl From<Retcode> for MatchRefusal {
    fn from(retcode: Retcode) -> Self {
        Self { retcode, punish_end: None }
    }
}

/// Set by the game, so card game starts are checked without this crate naming them.
#[derive(Resource, Clone, Copy, Default)]
pub struct CardGameCheck {
    pub check: Option<CardGameCheckFn>,
}

/// The player and the match id, where `Err` refuses the start.
pub type CardGameCheckFn = fn(&World, Entity, u32) -> Result<(), MatchRefusal>;

/// Set by the game to check a chess dungeon start, none being closed.
#[derive(Resource, Clone, Copy, Default)]
pub struct ChessMatchCheck {
    pub check: Option<ChessMatchCheckFn>,
}

/// The player and the dungeon, where `Err` refuses the start.
pub type ChessMatchCheckFn = fn(&World, Entity, DungeonId) -> Result<(), Retcode>;

/// Set by the game to check a general match of an activity's sub type, none being closed.
#[derive(Resource, Clone, Copy, Default)]
pub struct ActivityMatchCheck {
    pub check: Option<ActivityMatchCheckFn>,
}

/// The player, the row's `matchSubType` and the client's match params.
pub type ActivityMatchCheckFn = fn(&World, Entity, &str, &[u32]) -> ActivityMatchResult;

pub type ActivityMatchResult = Result<ActivityMatch, Retcode>;

/// Set by the game to refuse a match that joins players' worlds, none being refused.
#[derive(Resource, Clone, Copy, Default)]
pub struct CoOpCheck {
    pub check: Option<CoOpCheckFn>,
}

/// The player, where `Err` refuses the match.
pub type CoOpCheckFn = fn(&World, Entity) -> Result<(), Retcode>;

/// An activity's answer: the unit's params.
///
/// `limited` refuses a start that met none of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivityMatch {
    pub params: Vec<u32>,
    pub limited: bool,
}

/// Profile fields from `PlayerCard`, enough to rebuild an `OnlinePlayerInfo` for the prompts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchPlayer {
    pub uid: Uid,
    pub nickname: String,
    pub level: u32,
    pub world_level: u32,
    pub name_card_id: u32,
    pub signature: String,
    pub head_avatar_id: u32,
    pub head_costume_id: u32,
    /// Filled by the game's executor from the social blacklist, so empty here.
    pub blacklist: Vec<Uid>,
    /// Filled by the game's executor from the hide and seek count, so 0 here.
    pub hide_and_seek_hider_count: u32,
}

impl MatchPlayer {
    fn of(world: &World, player: Entity, uid: Uid) -> Self {
        let Some(PlayerCard(card)) = world.get::<PlayerCard>(player) else {
            return Self {
                uid,
                level: world.get::<PlayerLevel>(player).map_or(0, |level| level.0),
                world_level: world.get::<WorldLevel>(player).map_or(0, |level| level.0),
                ..Self::default()
            };
        };
        let picture = card.profile_picture.clone().unwrap_or_default();

        Self {
            uid,
            nickname: card.nickname.clone(),
            level: card.player_level,
            world_level: card.world_level,
            name_card_id: card.name_card_id,
            signature: card.signature.clone(),
            head_avatar_id: picture.avatar_id,
            head_costume_id: picture.costume_id,
            blacklist: Vec::new(),
            hide_and_seek_hider_count: 0,
        }
    }

    pub fn to_online(&self) -> OnlinePlayerInfo {
        let picture = ProfilePicture {
            avatar_id: self.head_avatar_id,
            costume_id: self.head_costume_id,
            ..ProfilePicture::default()
        };
        OnlinePlayerInfo {
            uid: self.uid.0,
            nickname: self.nickname.clone(),
            player_level: self.level,
            world_level: self.world_level,
            name_card_id: self.name_card_id,
            signature: self.signature.clone(),
            profile_picture: Some(picture),
            ..OnlinePlayerInfo::default()
        }
    }
}

/// `uids` that are players of this world, as `MatchPlayer`s, in order.
pub(crate) fn match_players(world: &World, uids: &[Uid]) -> Vec<MatchPlayer> {
    let index = world.resource::<PlayerIndex>();
    uids.iter()
        .filter_map(|&uid| Some(MatchPlayer::of(world, index.get(uid)?, uid)))
        .collect()
}

/// Multi's answer to a call this crate's intents made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiReply {
    Started {
        estimate: Duration,
    },
    /// The start, already answered: the match stops.
    ///
    /// A broker timeout arrives as `FAIL`.
    Failed(Retcode),
    /// `MATCH_NOT_IN_MATCH` when multi held no unit, so no removal push follows.
    Cancelled(Result<(), Retcode>),
    Confirmed(Result<(), Retcode>),
    /// Any error ends the match: multi restarted or dropped the unit.
    Synced(Result<(), Retcode>),
}

/// Checks the match is available, as far as the facts here reach.
pub(crate) fn check_availability(world: &World, player: Entity) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let facts = world.get::<MatchFacts>(player).ok_or(Retcode::FAIL)?;
    if !facts.hosts(uid) || facts.in_dungeon {
        return Err(Retcode::MATCH_INCORRECT_SCENE);
    }

    let idle = world
        .get::<MatchState>(player)
        .is_none_or(MatchState::is_idle);
    if !idle {
        return Err(Retcode::MATCH_ALREADY_IN_MATCH);
    }

    if !is_open(world, player, OPEN_STATE_MULTIPLAYER) {
        return Err(Retcode::MP_OPEN_STATE_FAIL);
    }

    Ok(())
}

/// `check_availability` for a match that joins players' worlds, through the game's hook.
pub(crate) fn check_co_op(world: &World, player: Entity) -> Result<(), Retcode> {
    check_availability(world, player)?;

    let hook = world
        .get_resource::<CoOpCheck>()
        .and_then(|hook| hook.check);

    hook.map_or(Ok(()), |check| check(world, player))
}

/// Runs the start request's checks, then the availability checks.
pub fn check_start(
    world: &World,
    player: Entity,
    req: &PlayerStartMatchReq,
) -> Result<MatchTarget, MatchRefusal> {
    check_unit(world, player, req).map(|(target, _)| target)
}

/// `check_start`, with the unit's params.
fn check_unit(
    world: &World,
    player: Entity,
    req: &PlayerStartMatchReq,
) -> Result<(MatchTarget, Vec<u32>), MatchRefusal> {
    match req.match_type {
        // A duel leaves both players' worlds alone.
        MatchType::GCG => check_availability(world, player)?,
        _ => check_co_op(world, player)?,
    }

    let facts = world.get::<MatchFacts>(player).ok_or(Retcode::FAIL)?;
    if facts.world_members.len() >= MAX_WORLD_PLAYERS {
        return Err(Retcode::MP_WORLD_IS_FULL.into());
    }

    match req.match_type {
        MatchType::DUNGEON => {
            let dungeon = DungeonId(req.dungeon_id);
            check_dungeon(world, player, dungeon)?;

            Ok((MatchTarget::Dungeon(dungeon), Vec::new()))
        }
        MatchType::GENERAL => {
            let params = check_general(world, player, facts, req)?;
            let general = MatchTarget::General {
                match_id: req.match_id,
                param: req.match_param_list.first().copied().unwrap_or(0),
            };

            Ok((general, params))
        }
        MatchType::GCG => {
            check_card_game(world, player, req.match_id)?;
            let gcg = MatchTarget::Gcg { match_id: req.match_id };

            Ok((gcg, Vec::new()))
        }
        MatchType::MECHANICUS => Err(Retcode::MP_MATCH_PLAY_NOT_OPEN.into()),
        _ => Err(Retcode::FAIL.into()),
    }
}

/// Checks the card game through the game's hook.
///
/// A missing hook lets the start through.
fn check_card_game(world: &World, player: Entity, match_id: u32) -> Result<(), MatchRefusal> {
    let hook = world
        .get_resource::<CardGameCheck>()
        .and_then(|hook| hook.check);
    hook.map_or(Ok(()), |check| check(world, player, match_id))
}

/// Checks the row's `limitLevel` and the activity types.
fn check_dungeon(world: &World, player: Entity, dungeon: DungeonId) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let row = data.dungeon().dungeons.get(dungeon).ok_or(Retcode::FAIL)?;
    let passed = || {
        world
            .get::<DungeonRecords>(player)
            .is_some_and(|records| records.passed.contains(&dungeon))
    };

    let multi = match row.involve_type.as_str() {
        "INVOLVE_ONLY_MULTIPLE" | "INVOLVE_SINGLE_MULTIPLE" => true,
        "INVOLVE_DYNAMIC_MULTIPLE" => passed(),
        _ => false,
    };

    if !multi {
        return Err(Retcode::FAIL);
    }

    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    if level < row.limit_level {
        return Err(Retcode::DUNGEON_ENTER_LEVEL_LIMIT);
    }

    match row.dungeon_type.as_str() {
        "DUNGEON_WIND_FIELD" => Err(Retcode::FAIL),
        "DUNGEON_FLEUR_FAIR" | "DUNGEON_BLITZ_RUSH" | "DUNGEON_SUMMER_V2" => {
            Err(Retcode::ACTIVITY_CLOSE)
        }
        "DUNGEON_CHESS" => {
            let hook = world.get_resource::<ChessMatchCheck>();
            let check = hook.and_then(|hook| hook.check);

            check.map_or(Err(Retcode::ACTIVITY_CLOSE), |check| {
                check(world, player, dungeon)
            })
        }
        _ => Ok(()),
    }
}

/// Checks an activity's sub type through the game's hook.
///
/// A missing hook closes it.
fn check_general(
    world: &World,
    player: Entity,
    facts: &MatchFacts,
    req: &PlayerStartMatchReq,
) -> Result<Vec<u32>, MatchRefusal> {
    let match_id = req.match_id;
    let data = &world.resource::<GameData>().0;
    let row = data
        .dungeon()
        .matches
        .get(match_id)
        .ok_or(Retcode::MP_MATCH_PLAY_NOT_OPEN)?;
    let activity = match row.match_sub_type.as_str() {
        "" | "MATCH_SUB_TYPE_NONE" => ActivityMatch {
            params: req.match_param_list.clone(),
            limited: false,
        },
        sub_type => {
            let hook = world.get_resource::<ActivityMatchCheck>();
            let check = hook.and_then(|hook| hook.check);
            let check = check.ok_or(Retcode::ACTIVITY_CLOSE)?;

            check(world, player, sub_type, &req.match_param_list)?
        }
    };

    let now = world.resource::<WallClock>().now();
    let banned = world
        .get::<MatchPunish>(player)
        .and_then(|punishes| punish::ban_end(punishes, match_id, now));
    if banned.is_some() {
        return Err(MatchRefusal {
            retcode: Retcode::MP_MATCH_IN_PUNISH,
            punish_end: banned,
        });
    }

    let players = facts.world_members.len();
    if players > 1 {
        return Err(Retcode::MP_IN_MP_MODE.into());
    }

    if players > row.max_player_num as usize {
        return Err(Retcode::MP_MATCH_FULL.into());
    }

    if activity.limited && activity.params.is_empty() {
        return Err(Retcode::MP_MATCH_LIMIT.into());
    }

    Ok(activity.params)
}

/// Answered before multi is called.
///
/// Multi's reply follows.
pub(crate) fn on_start(world: &mut World, ctx: &HandlerCtx, req: PlayerStartMatchReq) {
    let checked = check_unit(world, ctx.player, &req);
    let refusal = checked
        .as_ref()
        .err()
        .copied()
        .unwrap_or(Retcode::SUCC.into());
    let rsp = PlayerStartMatchRsp {
        retcode: refusal.retcode.0,
        punish_end_time: refusal.punish_end.map_or(0, secs),
        match_type: req.match_type,
        dungeon_id: req.dungeon_id,
        mp_play_id: req.mp_play_id,
        mechanicus_difficult_level: req.mechanicus_difficult_level,
        match_id: req.match_id,
        ..PlayerStartMatchRsp::default()
    };

    world.resource_mut::<Outbox>().respond(ctx, rsp);

    if let Ok((target, params)) = checked {
        begin(world, ctx.player, ctx.uid, target, params);
    }
}

/// Every type but a card game opens the world to matched guests.
pub(crate) fn begin(
    world: &mut World,
    player: Entity,
    uid: Uid,
    target: MatchTarget,
    params: Vec<u32>,
) {
    let starting = MatchState::Starting { target, params: params.clone() };
    world.entity_mut(player).insert(starting);

    let uids = match target {
        MatchTarget::Gcg { .. } => vec![uid],
        _ => {
            match_state::set_enter_setting(world, player, MpSettingType::ENTER_FREELY);
            world
                .get::<MatchFacts>(player)
                .map_or_else(|| vec![uid], |facts| facts.world_members.clone())
        }
    };

    let players = match_players(world, &uids);
    request(world, StartMatch { uid, target, players, params });
}

/// Answered at once.
///
/// The stop follows multi's removal push.
pub(crate) fn on_cancel(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerCancelMatchReq,
) -> PlayerCancelMatchRsp {
    let retcode = match check_in_match(world, ctx, req.match_type) {
        Ok(_) => {
            let cancel = CancelMatch { uid: ctx.uid, reason: RemoveReason::Cancelled };
            request(world, cancel);

            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };

    PlayerCancelMatchRsp {
        retcode: retcode.0,
        match_type: req.match_type,
        ..PlayerCancelMatchRsp::default()
    }
}

/// Answered at once.
///
/// Multi's verdict arrives as an event.
pub(crate) fn on_confirm(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerConfirmMatchReq,
) -> PlayerConfirmMatchRsp {
    let reply = MatchReply::from_agree(req.is_agreed);
    let checked = check_in_match(world, ctx, req.match_type);
    if checked.is_ok() {
        if let Some(MatchState::Confirming(confirming)) =
            world.get_mut::<MatchState>(ctx.player).as_deref_mut()
        {
            confirming.reply = Some(reply);
        }
        request(world, ConfirmMatch { uid: ctx.uid, reply });
    }

    PlayerConfirmMatchRsp {
        retcode: checked.err().unwrap_or(Retcode::SUCC).0,
        match_type: req.match_type,
        match_id: checked.map_or(0, MatchTarget::match_id),
        is_agreed: req.is_agreed,
        ..PlayerConfirmMatchRsp::default()
    }
}

/// The checks cancel and confirm share: in the own world, in a match of `match_type`.
fn check_in_match(
    world: &World,
    ctx: &HandlerCtx,
    match_type: MatchType,
) -> Result<MatchTarget, Retcode> {
    let in_own_world = world
        .get::<MatchFacts>(ctx.player)
        .is_some_and(|facts| facts.hosts(ctx.uid));
    if !in_own_world {
        return Err(Retcode::FAIL);
    }

    let target = world
        .get::<MatchState>(ctx.player)
        .and_then(MatchState::target)
        .ok_or(Retcode::MATCH_NOT_IN_MATCH)?;
    if target.match_type() != match_type {
        return Err(Retcode::FAIL);
    }

    Ok(target)
}

/// Re-entry from the game with multi's answer to a call for `uid`.
pub fn on_match_reply(world: &mut World, uid: Uid, reply: MultiReply) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("match reply {reply:?} for {uid}, who is not in this world");
        return;
    };

    let state = world.get::<MatchState>(player).cloned().unwrap_or_default();
    match (state, reply) {
        (MatchState::Starting { target, params }, MultiReply::Started { estimate }) => {
            let begin = world.resource::<WallClock>().now();
            let queued = MatchState::Queued { target, params, begin, estimate };
            world.entity_mut(player).insert(queued);
            match_state::broadcast_info(world, player);
            join::start_sync(world, player);
        }
        (
            MatchState::Queued { .. } | MatchState::Hosting { .. } | MatchState::Confirming(_),
            MultiReply::Started { estimate },
        ) => {
            set_estimate(world, player, estimate);
            match_state::broadcast_info(world, player);
        }
        (MatchState::Idle, MultiReply::Started { .. }) => {
            debug!("{uid}'s match stopped before multi added it, removing the unit");
            let cancel = CancelMatch { uid, reason: RemoveReason::Cancelled };
            request(world, cancel);
        }
        (MatchState::Starting { .. }, MultiReply::Failed(retcode)) => {
            debug!("multi refused {uid}'s match ({retcode:?})");
            match_state::stop(world, player, MatchReason::FAILED);
        }
        (state, MultiReply::Cancelled(Err(retcode))) if !state.is_idle() => {
            debug!("{uid}'s cancel found no unit in multi ({retcode:?}), stopped here");
            match_state::stop(world, player, RemoveReason::Cancelled.match_reason());
        }
        (state, MultiReply::Synced(Err(retcode))) if !state.is_idle() => {
            debug!("{uid}'s unit is gone from multi ({retcode:?})");
            match_state::stop(world, player, MatchReason::SYSTEM_ERROR);
        }
        (state, reply) => debug!("match reply {reply:?} for {uid} in {state:?}, nothing to do"),
    }
}

/// The add reply after a push already moved the match on (`queue_early`).
fn set_estimate(world: &mut World, player: Entity, estimate: Duration) {
    let Some(mut state) = world.get_mut::<MatchState>(player) else {
        return;
    };
    match &mut *state {
        MatchState::Queued { estimate: held, .. } | MatchState::Hosting { estimate: held, .. } => {
            *held = estimate;
        }
        MatchState::Confirming(confirming) => confirming.estimate = estimate,
        MatchState::Idle | MatchState::Starting { .. } => {}
    }
}

/// A match still running is cancelled and the world closed to strangers.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let idle = world
        .get::<MatchState>(player)
        .is_none_or(MatchState::is_idle);
    if idle {
        return;
    }

    join::stop_sync(world, player);
    world.entity_mut(player).insert(MatchState::Idle);
    request(world, CancelMatch { uid, reason: RemoveReason::Logout });
    match_state::set_enter_setting(world, player, MpSettingType::ENTER_AFTER_APPLY);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{PlayerMatchInfoNotify, PlayerMatchStopNotify};

    use super::*;
    use crate::testing::*;

    fn start_req(match_type: MatchType) -> PlayerStartMatchReq {
        PlayerStartMatchReq {
            match_type,
            dungeon_id: DUNGEON.0,
            match_id: GENERAL,
            ..PlayerStartMatchReq::default()
        }
    }

    fn start(harness: &mut Harness, match_type: MatchType) -> Vec<StartMatch> {
        let ctx = harness.ctx(harness.host, HOST);
        on_start(&mut harness.world, &ctx, start_req(match_type));
        harness.settle();

        harness.captured().starts
    }

    fn refused(harness: &mut Harness, match_type: MatchType) -> PlayerStartMatchRsp {
        assert!(start(harness, match_type).is_empty());
        let [rsp] = <[_; 1]>::try_from(harness.sent_of::<PlayerStartMatchRsp>()).unwrap();

        rsp
    }

    #[test]
    fn a_dungeon_start_sends_every_world_member_host_first() {
        let mut harness = Harness::host_with_guest();

        let starts = start(&mut harness, MatchType::DUNGEON);

        assert_eq!(starts.len(), 1);
        assert_eq!(starts[0].target, MatchTarget::Dungeon(DUNGEON));
        let uids: Vec<_> = starts[0].players.iter().map(|player| player.uid).collect();
        assert_eq!(uids, [HOST, GUEST]);
        assert_eq!(starts[0].players[0].nickname, "host");
        assert!(matches!(harness.state(), MatchState::Starting { .. }));
        let rsp = harness.sent_of::<PlayerStartMatchRsp>();
        assert_eq!((rsp[0].retcode, rsp[0].dungeon_id), (0, DUNGEON.0));
    }

    #[test]
    fn a_guest_in_another_world_cannot_start_a_match() {
        let mut harness = Harness::host_with_guest();
        let ctx = harness.ctx(harness.guest, GUEST);

        on_start(&mut harness.world, &ctx, start_req(MatchType::DUNGEON));
        harness.settle();

        let rsp = harness.sent_of::<PlayerStartMatchRsp>();
        assert_eq!(rsp[0].retcode, Retcode::MATCH_INCORRECT_SCENE.0);
        assert!(harness.captured().starts.is_empty());
    }

    #[test]
    fn a_player_in_a_dungeon_cannot_start_a_match() {
        let mut harness = Harness::alone();
        harness.facts_mut(harness.host).in_dungeon = true;

        let rsp = refused(&mut harness, MatchType::DUNGEON);

        assert_eq!(rsp.retcode, Retcode::MATCH_INCORRECT_SCENE.0);
    }

    #[test]
    fn a_player_closed_to_co_op_starts_only_a_card_game() {
        let mut harness = Harness::alone();
        let closed = Retcode::MP_SCENE_MP_IS_LOCKED_FIRMAMENT;
        let check: CoOpCheckFn = |_, _| Err(Retcode::MP_SCENE_MP_IS_LOCKED_FIRMAMENT);
        harness
            .world
            .insert_resource(CoOpCheck { check: Some(check) });

        for match_type in [MatchType::DUNGEON, MatchType::GENERAL] {
            assert_eq!(refused(&mut harness, match_type).retcode, closed.0);
        }

        assert_eq!(start(&mut harness, MatchType::GCG).len(), 1);
    }

    #[test]
    fn a_closed_multiplayer_open_state_refuses_the_start() {
        let mut harness = Harness::alone();
        harness.close_multiplayer();

        let rsp = refused(&mut harness, MatchType::DUNGEON);

        assert_eq!(rsp.retcode, Retcode::MP_OPEN_STATE_FAIL.0);
    }

    #[test]
    fn a_dungeon_without_multiplayer_or_above_the_level_is_refused() {
        let mut harness = Harness::alone();
        let mut req = start_req(MatchType::DUNGEON);

        req.dungeon_id = SINGLE_DUNGEON.0;
        let single = check_start(&harness.world, harness.host, &req);
        req.dungeon_id = HIGH_DUNGEON.0;
        let high = check_start(&harness.world, harness.host, &req);
        req.dungeon_id = CHESS_DUNGEON.0;
        let chess = check_start(&harness.world, harness.host, &req);

        assert_eq!(single, Err(Retcode::FAIL.into()));
        assert_eq!(high, Err(Retcode::DUNGEON_ENTER_LEVEL_LIMIT.into()));
        assert_eq!(chess, Err(Retcode::ACTIVITY_CLOSE.into()));
        harness.pass_dungeon(DYNAMIC_DUNGEON);
        req.dungeon_id = DYNAMIC_DUNGEON.0;
        assert!(check_start(&harness.world, harness.host, &req).is_ok());
    }

    #[test]
    fn a_chess_dungeon_start_asks_the_chess_check() {
        let mut harness = Harness::alone();
        let mut req = start_req(MatchType::DUNGEON);
        req.dungeon_id = CHESS_DUNGEON.0;
        harness.world.insert_resource(ChessMatchCheck {
            check: Some(|_, _, _| Err(Retcode::CHESS_IN_PUNISH_TIME)),
        });

        let punished = check_start(&harness.world, harness.host, &req);
        harness
            .world
            .insert_resource(ChessMatchCheck { check: Some(|_, _, _| Ok(())) });
        let passed = check_start(&harness.world, harness.host, &req);

        assert_eq!(punished, Err(Retcode::CHESS_IN_PUNISH_TIME.into()));
        assert_eq!(passed, Ok(MatchTarget::Dungeon(CHESS_DUNGEON)));
    }

    #[test]
    fn a_mechanicus_match_is_not_open() {
        let mut harness = Harness::alone();

        let rsp = refused(&mut harness, MatchType::MECHANICUS);

        assert_eq!(rsp.retcode, Retcode::MP_MATCH_PLAY_NOT_OPEN.0);
    }

    #[test]
    fn a_general_match_needs_its_row_and_a_single_player_world() {
        let mut harness = Harness::host_with_guest();
        let mut req = start_req(MatchType::GENERAL);

        let crowded = check_start(&harness.world, harness.host, &req);
        req.match_id = 999;
        harness.facts_mut(harness.host).world_members = vec![HOST];
        let unknown = check_start(&harness.world, harness.host, &req);

        assert_eq!(crowded, Err(Retcode::MP_IN_MP_MODE.into()));
        assert_eq!(unknown, Err(Retcode::MP_MATCH_PLAY_NOT_OPEN.into()));
    }

    #[test]
    fn a_general_match_of_an_activity_is_closed_before_the_ban_check() {
        let mut harness = Harness::alone();
        harness.ban(ACTIVITY_MATCH, 600);
        let req = PlayerStartMatchReq {
            match_id: ACTIVITY_MATCH,
            ..start_req(MatchType::GENERAL)
        };

        let checked = check_start(&harness.world, harness.host, &req);

        assert_eq!(checked, Err(Retcode::ACTIVITY_CLOSE.into()));
    }

    fn hide_check(world: &World, _: Entity, sub_type: &str, params: &[u32]) -> ActivityMatchResult {
        assert_eq!(sub_type, "MATCH_SUB_TYPE_HIDE");
        if !params.is_empty() {
            return Err(Retcode::FAIL);
        }

        let met = world.resource::<MetLimits>().0.clone();

        Ok(ActivityMatch { params: met, limited: true })
    }

    #[derive(Resource)]
    struct MetLimits(Vec<u32>);

    fn activity_start(
        harness: &mut Harness,
        met: &[u32],
    ) -> (PlayerStartMatchRsp, Vec<StartMatch>) {
        harness.world.insert_resource(MetLimits(met.to_vec()));
        harness
            .world
            .insert_resource(ActivityMatchCheck { check: Some(hide_check) });
        let req = PlayerStartMatchReq {
            match_id: ACTIVITY_MATCH,
            ..start_req(MatchType::GENERAL)
        };

        let ctx = harness.ctx(harness.host, HOST);
        on_start(&mut harness.world, &ctx, req);
        harness.settle();
        let [rsp] = <[_; 1]>::try_from(harness.sent_of::<PlayerStartMatchRsp>()).unwrap();

        (rsp, harness.captured().starts)
    }

    #[test]
    fn an_activity_general_match_sends_the_limits_the_games_check_found_met() {
        let mut harness = Harness::alone();

        let (rsp, starts) = activity_start(&mut harness, &[1_001_039, 1_001_040]);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(starts[0].params, [1_001_039, 1_001_040]);
        let general = MatchTarget::General { match_id: ACTIVITY_MATCH, param: 0 };
        assert_eq!(starts[0].target, general);
    }

    #[test]
    fn a_queued_activity_general_match_lists_its_met_limits_in_the_info_notify() {
        let mut harness = Harness::alone();
        activity_start(&mut harness, &[1_001_039, 1_001_040]);
        let estimate = Duration::from_secs(90);

        on_match_reply(&mut harness.world, HOST, MultiReply::Started { estimate });
        harness.settle();

        let [info] = <[_; 1]>::try_from(harness.sent_of::<PlayerMatchInfoNotify>()).unwrap();
        assert_eq!(info.match_param_list, [1_001_039, 1_001_040]);
    }

    #[test]
    fn an_activity_general_match_with_no_limit_met_is_refused_after_the_ban() {
        let mut harness = Harness::alone();
        let (rsp, starts) = activity_start(&mut harness, &[]);
        assert_eq!(rsp.retcode, Retcode::MP_MATCH_LIMIT.0);
        assert!(starts.is_empty());

        let mut banned = Harness::alone();
        banned.ban(ACTIVITY_MATCH, 600);
        let (rsp, _) = activity_start(&mut banned, &[]);
        assert_eq!(rsp.retcode, Retcode::MP_MATCH_IN_PUNISH.0);
    }

    #[test]
    fn an_activity_general_match_the_games_check_refuses_answers_its_retcode() {
        let mut harness = Harness::alone();
        harness
            .world
            .insert_resource(ActivityMatchCheck { check: Some(hide_check) });
        let req = PlayerStartMatchReq {
            match_id: ACTIVITY_MATCH,
            match_param_list: vec![3],
            ..start_req(MatchType::GENERAL)
        };

        let checked = check_start(&harness.world, harness.host, &req);

        assert_eq!(checked, Err(Retcode::FAIL.into()));
    }

    #[test]
    fn a_general_match_without_a_sub_type_sends_the_clients_params() {
        let mut harness = Harness::alone();
        let req = PlayerStartMatchReq {
            match_param_list: vec![4, 5],
            ..start_req(MatchType::GENERAL)
        };

        let ctx = harness.ctx(harness.host, HOST);

        on_start(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(harness.captured().starts[0].params, [4, 5]);
    }

    #[test]
    fn a_card_game_start_is_a_one_player_unit() {
        let mut harness = Harness::host_with_guest();

        let starts = start(&mut harness, MatchType::GCG);

        assert_eq!(starts[0].target, MatchTarget::Gcg { match_id: GENERAL });
        let uids: Vec<_> = starts[0].players.iter().map(|player| player.uid).collect();
        assert_eq!(uids, [HOST]);
    }

    fn refuse_card_game(_: &World, _: Entity, _: u32) -> Result<(), MatchRefusal> {
        Err(MatchRefusal {
            retcode: Retcode::GCG_MATCH_IN_PUNISH,
            punish_end: Some(UnixMillis(NOW.0 + 600_000)),
        })
    }

    fn pass_card_game(_: &World, _: Entity, _: u32) -> Result<(), MatchRefusal> {
        Ok(())
    }

    #[test]
    fn a_card_game_refusal_answers_the_start_with_its_retcode_and_punish_end() {
        let mut harness = Harness::alone();
        harness
            .world
            .insert_resource(CardGameCheck { check: Some(refuse_card_game) });

        let rsp = refused(&mut harness, MatchType::GCG);

        assert_eq!(rsp.retcode, Retcode::GCG_MATCH_IN_PUNISH.0);
        assert_eq!(rsp.punish_end_time, (NOW.0 / 1000) as u32 + 600);
        assert!(harness.state().is_idle());
    }

    #[test]
    fn a_card_game_start_the_check_passes_is_answered_and_sent_to_multi() {
        let mut harness = Harness::alone();
        harness
            .world
            .insert_resource(CardGameCheck { check: Some(pass_card_game) });

        let starts = start(&mut harness, MatchType::GCG);

        assert_eq!(starts.len(), 1);
        let rsp = harness.sent_of::<PlayerStartMatchRsp>();
        assert_eq!((rsp[0].retcode, rsp[0].punish_end_time), (0, 0));
    }

    #[test]
    fn a_dungeon_start_sets_enter_freely_and_a_card_game_start_leaves_the_setting() {
        let mut dungeon = Harness::alone();
        let mut card_game = Harness::alone();

        start(&mut dungeon, MatchType::DUNGEON);
        start(&mut card_game, MatchType::GCG);

        assert_eq!(dungeon.enter_setting(), MpSettingType::ENTER_FREELY);
        assert_eq!(card_game.enter_setting(), MpSettingType::ENTER_AFTER_APPLY);
    }

    #[test]
    fn a_banned_player_is_told_the_ban_end() {
        let mut harness = Harness::alone();
        harness.ban(GENERAL, 600);

        let rsp = refused(&mut harness, MatchType::GENERAL);

        assert_eq!(rsp.retcode, Retcode::MP_MATCH_IN_PUNISH.0);
        assert_eq!(rsp.punish_end_time, (NOW.0 / 1000) as u32 + 600);
    }

    #[test]
    fn starting_twice_is_refused_as_already_in_match() {
        let mut harness = Harness::alone();
        harness.set_state(queued(DUNGEON));

        let rsp = refused(&mut harness, MatchType::DUNGEON);

        assert_eq!(rsp.retcode, Retcode::MATCH_ALREADY_IN_MATCH.0);
    }

    #[test]
    fn a_multi_reply_moves_starting_to_queued_and_broadcasts_the_info() {
        let mut harness = Harness::host_with_guest();
        start(&mut harness, MatchType::DUNGEON);
        harness.sent();
        let estimate = Duration::from_secs(90);

        on_match_reply(&mut harness.world, HOST, MultiReply::Started { estimate });
        harness.settle();

        let state = harness.state();
        assert!(matches!(state, MatchState::Queued { estimate: e, .. } if e == estimate));
        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        let info = PlayerMatchInfoNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(
            (info.dungeon_id, info.estimate_match_cost_time),
            (DUNGEON.0, 90)
        );
        assert_eq!(info.match_begin_time, (NOW.0 / 1000) as u32);
    }

    #[test]
    fn a_failed_start_stops_the_match_and_resets_the_setting() {
        let mut harness = Harness::alone();
        start(&mut harness, MatchType::DUNGEON);
        harness.sent();

        on_match_reply(
            &mut harness.world,
            HOST,
            MultiReply::Failed(Retcode::MP_MATCH_FULL),
        );
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let stops = harness.sent_of::<PlayerMatchStopNotify>();
        assert_eq!(stops[0].reason, MatchReason::FAILED);
        assert_eq!(harness.enter_setting(), MpSettingType::ENTER_AFTER_APPLY);
    }

    #[test]
    fn a_start_multi_accepts_after_the_match_stopped_removes_the_unit_again() {
        let mut harness = Harness::alone();
        start(&mut harness, MatchType::DUNGEON);
        let lost = Err(Retcode::MATCH_NOT_IN_MATCH);
        on_match_reply(&mut harness.world, HOST, MultiReply::Cancelled(lost));
        harness.settle();
        harness.captured();

        let estimate = Duration::from_secs(1);
        on_match_reply(&mut harness.world, HOST, MultiReply::Started { estimate });
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let cancel = CancelMatch { uid: HOST, reason: RemoveReason::Cancelled };
        assert_eq!(harness.captured().cancels, [cancel]);
    }

    #[test]
    fn cancelling_while_idle_answers_without_calling_multi() {
        let mut harness = Harness::alone();
        let ctx = harness.ctx(harness.host, HOST);
        let req = PlayerCancelMatchReq {
            match_type: MatchType::DUNGEON,
            ..PlayerCancelMatchReq::default()
        };

        let rsp = on_cancel(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, Retcode::MATCH_NOT_IN_MATCH.0);
        assert!(harness.captured().cancels.is_empty());
    }

    #[test]
    fn a_cancel_calls_multi_and_a_cancel_multi_did_not_know_stops_at_once() {
        let mut harness = Harness::alone();
        harness.set_state(queued(DUNGEON));
        let ctx = harness.ctx(harness.host, HOST);
        let req = PlayerCancelMatchReq {
            match_type: MatchType::DUNGEON,
            ..PlayerCancelMatchReq::default()
        };

        let rsp = on_cancel(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!(rsp.retcode, 0);
        let cancels = harness.captured().cancels;
        assert_eq!(cancels[0].reason, RemoveReason::Cancelled);
        assert!(matches!(harness.state(), MatchState::Queued { .. }));
        let lost = Err(Retcode::MATCH_NOT_IN_MATCH);
        on_match_reply(&mut harness.world, HOST, MultiReply::Cancelled(lost));
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let stops = harness.sent_of::<PlayerMatchStopNotify>();
        assert_eq!(stops[0].reason, MatchReason::PLAYER_CANCEL);
    }

    #[test]
    fn a_confirm_of_another_match_type_is_refused() {
        let mut harness = Harness::alone();
        harness.set_state(queued(DUNGEON));
        let ctx = harness.ctx(harness.host, HOST);
        let req = PlayerConfirmMatchReq {
            match_type: MatchType::GENERAL,
            is_agreed: true,
            ..PlayerConfirmMatchReq::default()
        };

        let rsp = on_confirm(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.captured().confirms.is_empty());
    }

    #[test]
    fn a_confirm_is_relayed_and_kept_on_the_prompt() {
        let mut harness = Harness::alone();
        harness.set_state(offered(DUNGEON, GUEST));
        let ctx = harness.ctx(harness.host, HOST);
        let req = PlayerConfirmMatchReq {
            match_type: MatchType::DUNGEON,
            is_agreed: true,
            ..PlayerConfirmMatchReq::default()
        };

        let rsp = on_confirm(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!((rsp.retcode, rsp.is_agreed), (0, true));
        assert_eq!(harness.captured().confirms[0].reply, MatchReply::Agree);
        let MatchState::Confirming(confirming) = harness.state() else {
            panic!("still confirming");
        };

        assert_eq!(confirming.reply, Some(MatchReply::Agree));
    }

    #[test]
    fn every_match_end_sets_enter_after_apply() {
        let mut harness = Harness::alone();
        start(&mut harness, MatchType::DUNGEON);
        let estimate = Duration::from_secs(1);
        on_match_reply(&mut harness.world, HOST, MultiReply::Started { estimate });
        harness.settle();
        assert_eq!(harness.enter_setting(), MpSettingType::ENTER_FREELY);

        on_leaving(&mut harness.world, harness.host);
        harness.settle();

        assert_eq!(harness.enter_setting(), MpSettingType::ENTER_AFTER_APPLY);
        assert_eq!(harness.captured().cancels[0].reason, RemoveReason::Logout);
    }
}
