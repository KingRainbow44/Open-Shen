//! Entering a home on this game: the `EnterHome` executor, starting the home and its admission.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::{
    Component, Entity, GameData, PlayerIndex, PlayerUid, Recipient, Registrar, Resource, WallClock,
    World, WorldKind, WorldOwner, send,
};
use open_shen_feature_home::blueprint::FriendCopyOption;
use open_shen_feature_home::{EnterHome, EnterTarget};
use open_shen_feature_match::match_state::MatchState;
use open_shen_proto::game::{FriendEnterHomeOption, TryEnterHomeRsp};
use open_shen_transport::catalogue::{game, multi};
use open_shen_transport::proto::{
    GamePayload, HomeEnterOutcome, HomeEnterReq, HomeEnterRsp, HomeEnterTarget, HomeOwnerFacts,
    HomeOwnerFactsReq, HomeOwnerFactsRsp, PeekBriefsReq,
};
use open_shen_transport::{Context, ServerId};
use open_shen_types::{PointId, Retcode, Uid, UnixMillis};
use open_shen_world_combat::InCombat;
use open_shen_world_home::HomeVisitorKicked;
use open_shen_world_home::module::current_module;
use open_shen_world_home::root::{HomeLevel, HomeOwnerCard, HomeUnlocks, home_root};
use open_shen_world_home::scenes::born_dest;
use open_shen_world_home::visitors::admission;
use open_shen_world_play::gallery::any_running;
use open_shen_world_scene::enter::{
    Arrival, ArrivalFrom, ScenePresence, TransferDest, in_dungeon, in_own_main_world, is_entering,
    set_return_location,
};
use open_shen_world_scene::location::PlayerLocation;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use super::admit::{AllowedGuests, CoopReason, coop_reason};
use super::apply::locate;
use super::home_apply::{self, ApplyingHome, HomeAsk, apply_notify};
use super::home_save::{self, HomeError};
use super::judge::{MpRefusal, blocking_quests};
use super::{CoopTimes, Target};
use crate::multi::partition_of;
use crate::runtime::{RuntimeEnv, WorldCx, WorldHandle, WorldKey, defer};
use crate::save::{LeaveReason, leave_world};
use crate::seam::home::{apply_pending, set_enter_option};
use crate::seam::home_world::{OwnerFacts, apply_owner_facts, owner_facts};

/// Official `checkTryEnterInfo` forgets a try after 10 s.
const TRY_ENTER_TIMEOUT: Duration = Duration::from_secs(10);

/// Called by the seam's home glue, which only runs with both home plugins.
pub(crate) fn register(r: &mut Registrar) {
    r.on_intent(enter_home);
    r.on_event(visitor_kicked);
    home_apply::register(r);
}

pub(crate) fn home_key(owner: Uid) -> WorldKey {
    WorldKey {
        kind: WorldKind::Home,
        owner,
    }
}

/// Where each allowed visitor arrives, taken with its allowance by `home_admits`.
#[derive(Resource, Debug, Default)]
pub(super) struct HomeArrivals(pub(super) BTreeMap<Uid, EnterTarget>);

/// A home's answer short of a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    Allowed,
    /// `judge_entry` only: the option says to ask the owner, who is online.
    AskOwner,
    /// The owner was asked and answers later.
    Asked,
}

/// A `TryEnterHomeReq` waiting for its verdict; official `try_enter_home_uid_` and its time.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct TryingHome {
    owner: Uid,
    until: UnixMillis,
}

/// 075's intent, on the visitor's world: checks here, the verdict in the home, then the move.
fn enter_home(world: &mut World, intent: EnterHome) {
    let EnterHome { uid, owner, target } = intent;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if let Err(refusal) = visitor_refusal(world, player, owner) {
        return answer(world, uid, owner, Err(refusal));
    }

    let until = world
        .resource::<WallClock>()
        .now()
        .saturating_add(TRY_ENTER_TIMEOUT);
    world.entity_mut(player).insert(TryingHome { owner, until });

    let facts = (owner == uid).then(|| owner_facts(world, player));
    let notify = (owner != uid).then(|| apply_notify(world, player));
    defer(world, move |cx| {
        let env = cx.env().clone();
        cx.env().login.spawn(async move {
            let verdict = verdict(&env, uid, owner, target, facts, notify).await;
            let Some(world) = env.login.locator.world_of(uid) else {
                return debug!("home verdict for {uid}, who is gone, dropped");
            };
            if let Err(error) = world.run(move |cx| conclude(cx, uid, owner, verdict)).await {
                debug!("home verdict for {uid} not delivered: {error}");
            }
        });
    });
}

/// Official combat check and `checkEnterHomeAvailability`, a pending try, then the friendship.
pub(crate) fn visitor_refusal(world: &World, player: Entity, owner: Uid) -> Result<(), MpRefusal> {
    let refuse = |retcode| {
        Err(MpRefusal {
            retcode,
            params: Vec::new(),
        })
    };

    let avatar = current_avatar(world, player);
    if avatar.is_some_and(|avatar| world.get::<InCombat>(avatar).is_some()) {
        return refuse(Retcode::HOME_IN_COMBAT);
    }
    if world
        .get::<MatchState>(player)
        .is_some_and(|state| !state.is_idle())
    {
        return refuse(Retcode::HOME_IN_MATCH);
    }
    if in_dungeon(world, player) {
        return refuse(Retcode::HOME_IN_DUNGEON);
    }
    if gallery_started(world, player) {
        return refuse(Retcode::HOME_ANY_GALLERY_STARTED);
    }
    let blocking = blocking_quests(world, player);
    if !blocking.is_empty() {
        return Err(MpRefusal {
            retcode: Retcode::HOME_QUEST_BLOCK_HOME,
            params: blocking,
        });
    }
    let now = world.resource::<WallClock>().now();
    let trying = world.get::<TryingHome>(player);
    if trying.is_some_and(|trying| now < trying.until) || is_entering(world, player) {
        return refuse(Retcode::HOME_IN_TRY_ENTER_PROCESS);
    }
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if uid != Some(owner) && !is_friend(world, player, owner) {
        return refuse(Retcode::NOT_FRIEND);
    }

    Ok(())
}

/// Official `PlayerSceneComp::checkHomeAvailability`: a gallery in a scene of the own world.
fn gallery_started(world: &World, player: Entity) -> bool {
    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return false;
    }
    world.get::<ScenePresence>(player).is_some_and(|presence| {
        presence.kind.world_kind() != WorldKind::Home && any_running(world, presence.scene)
    })
}

#[cfg(feature = "feature-social")]
pub(super) fn is_friend(world: &World, player: Entity, other: Uid) -> bool {
    open_shen_feature_social::cache::is_friend(world, player, other)
}

#[cfg(not(feature = "feature-social"))]
pub(super) fn is_friend(_: &World, _: Entity, _: Uid) -> bool {
    false
}

/// Off the world task: the owner's home started here if need be, then its judgement.
async fn verdict(
    env: &RuntimeEnv,
    uid: Uid,
    owner: Uid,
    target: EnterTarget,
    facts: Option<OwnerFacts>,
    notify: Option<GamePayload>,
) -> Result<Entry, Retcode> {
    let facts = match facts {
        Some(facts) => Some(facts),
        None => online_facts(env, owner).await,
    };
    let online = facts.is_some();
    let here = env.broker.identity().id;
    let home = match start_home(env, owner, facts.clone()).await {
        Ok(home) => home,
        Err(HomeError::HostedElsewhere { game, .. }) => {
            let mut request = enter_request(uid, owner, here.get(), target, facts.as_ref());
            request.apply_notify = notify;
            return enter_elsewhere(env, game, request).await;
        }
        Err(error) => {
            debug!("home of {owner} did not start for {uid}: {error}");
            return Err(error.retcode());
        }
    };

    let judged = judge_started(env, &home, uid, owner, target, online).await;
    let ask = HomeAsk {
        uid,
        owner,
        target,
        visitor_game: Some(here),
        notify,
    };
    ask_if_needed(env, &home, judged, ask).await
}

/// The owner asked when `judge_entry` says so, else the judgement as it stands.
async fn ask_if_needed(
    env: &RuntimeEnv,
    home: &WorldHandle,
    judged: Result<Entry, Retcode>,
    ask: HomeAsk,
) -> Result<Entry, Retcode> {
    match judged {
        Ok(Entry::AskOwner) => home_apply::ask_owner(env, home, ask).await,
        judged => judged,
    }
}

/// `R.game.{host}.home.enter`: the hosting game judges.
async fn enter_elsewhere(
    env: &RuntimeEnv,
    host: ServerId,
    request: HomeEnterReq,
) -> Result<Entry, Retcode> {
    let (uid, owner) = (Uid(request.visitor_uid), Uid(request.owner_uid));
    let route = env.broker.route_to(&game::HOME_ENTER, host);

    match env
        .broker
        .request(&route, &request, &Context::for_player(uid))
        .await
    {
        Ok(rsp) => elsewhere_verdict(&rsp),
        Err(error) => {
            debug!("home of {owner} on game {host:?} did not answer for {uid}: {error}");
            Err(Retcode::FAIL)
        }
    }
}

/// `home.enter` with the requested spot, and the owner's facts while the owner is online.
fn enter_request(
    uid: Uid,
    owner: Uid,
    visitor_game: u32,
    target: EnterTarget,
    facts: Option<&OwnerFacts>,
) -> HomeEnterReq {
    let (target, target_point) = match target {
        EnterTarget::Default => (HomeEnterTarget::DEFAULT, 0),
        EnterTarget::MainHouse => (HomeEnterTarget::MAIN_HOUSE, 0),
        EnterTarget::SafePoint => (HomeEnterTarget::SAFE_POINT, 0),
        EnterTarget::Point(point) => (HomeEnterTarget::POINT, point),
    };
    HomeEnterReq {
        visitor_uid: uid.0,
        owner_uid: owner.0,
        visitor_game_id: visitor_game,
        target,
        target_point,
        owner_facts: facts.map(facts_to_wire),
        ..HomeEnterReq::default()
    }
}

fn requested_target(req: &HomeEnterReq) -> EnterTarget {
    match req.target {
        HomeEnterTarget::MAIN_HOUSE => EnterTarget::MainHouse,
        HomeEnterTarget::SAFE_POINT => EnterTarget::SafePoint,
        HomeEnterTarget::POINT => EnterTarget::Point(req.target_point),
        _ => EnterTarget::Default,
    }
}

fn facts_to_wire(facts: &OwnerFacts) -> HomeOwnerFacts {
    let (level, exp) = facts.level.map_or((0, 0), |level| (level.level, level.exp));
    let unlocks = &facts.unlocks;
    HomeOwnerFacts {
        module_id: facts.module.unwrap_or(0),
        level,
        exp,
        modules: unlocks.modules.iter().copied().collect(),
        suites: unlocks.suites.iter().copied().collect(),
        bgms: unlocks.bgms.iter().copied().collect(),
        nickname: facts.nickname.clone(),
        enter_option: facts.enter_option,
        allow_friend_copy: facts.blueprint_option.allow_copy,
        need_owner_confirm: facts.blueprint_option.owner_confirms,
        ..HomeOwnerFacts::default()
    }
}

/// A zero realm or trust rank is `None`, as `owner_facts` never reads either as zero.
fn facts_from_wire(wire: HomeOwnerFacts) -> OwnerFacts {
    let level = (wire.level > 0).then_some(HomeLevel {
        level: wire.level,
        exp: wire.exp,
    });
    let unlocks = HomeUnlocks {
        modules: wire.modules.into_iter().collect(),
        suites: wire.suites.into_iter().collect(),
        bgms: wire.bgms.into_iter().collect(),
    };
    OwnerFacts {
        module: (wire.module_id != 0).then_some(wire.module_id),
        level,
        unlocks,
        nickname: wire.nickname,
        enter_option: wire.enter_option,
        blueprint_option: FriendCopyOption {
            allow_copy: wire.allow_friend_copy,
            owner_confirms: wire.need_owner_confirm,
        },
    }
}

/// `HomeEnterRsp` as the visitor's verdict.
fn elsewhere_verdict(rsp: &HomeEnterRsp) -> Result<Entry, Retcode> {
    if rsp.retcode != Retcode::SUCC.0 {
        return Err(Retcode::FAIL);
    }
    match rsp.outcome {
        HomeEnterOutcome::ALLOWED => Ok(Entry::Allowed),
        HomeEnterOutcome::QUEUED => Ok(Entry::Asked),
        HomeEnterOutcome::REFUSED => Err(Retcode(rsp.enter_retcode)),
        _ => Err(Retcode::FAIL),
    }
}

/// `home.enter` on the hosting game: the home started here if need be, then `judge_entry`.
pub(crate) async fn serve_enter(env: &RuntimeEnv, req: HomeEnterReq) -> HomeEnterRsp {
    let (uid, owner) = (Uid(req.visitor_uid), Uid(req.owner_uid));
    let target = requested_target(&req);
    let facts = match req.owner_facts {
        Some(carried) => Some(facts_from_wire(carried)),
        None => online_facts(env, owner).await,
    };
    let online = facts.is_some();

    let judged = match start_home(env, owner, facts).await {
        Ok(home) => {
            let judged = judge_started(env, &home, uid, owner, target, online).await;
            let ask = HomeAsk {
                uid,
                owner,
                target,
                visitor_game: ServerId::new(req.visitor_game_id),
                notify: req.apply_notify,
            };
            ask_if_needed(env, &home, judged, ask).await
        }
        Err(error) => {
            debug!("home of {owner} did not start for {uid} of another game: {error}");
            Err(error.retcode())
        }
    };

    let (outcome, enter_retcode) = match judged {
        Ok(Entry::Asked) => (HomeEnterOutcome::QUEUED, Retcode::SUCC),
        Ok(_) => (HomeEnterOutcome::ALLOWED, Retcode::SUCC),
        Err(retcode) => (HomeEnterOutcome::REFUSED, retcode),
    };
    HomeEnterRsp {
        retcode: Retcode::SUCC.0,
        outcome,
        enter_retcode: enter_retcode.0,
        ..HomeEnterRsp::default()
    }
}

/// On a started home: an offline owner's last published option over its saved one, then the judge.
async fn judge_started(
    env: &RuntimeEnv,
    home: &WorldHandle,
    uid: Uid,
    owner: Uid,
    target: EnterTarget,
    online: bool,
) -> Result<Entry, Retcode> {
    let briefed = if online {
        None
    } else {
        briefed_option(env, owner).await
    };
    let judged = home.run(move |cx| {
        if let Some(option) = briefed {
            set_enter_option(cx.world, option);
        }
        judge_entry(cx.world, uid, target, online)
    });

    judged.await.unwrap_or(Err(Retcode::FAIL))
}

/// The enter option of `owner`'s stored brief; `None` without one or when multi is unreachable.
async fn briefed_option(env: &RuntimeEnv, owner: Uid) -> Option<u32> {
    let context = Context::for_player(owner);
    let req = PeekBriefsReq {
        uids: vec![owner.0],
        ..PeekBriefsReq::default()
    };
    let peeked = async {
        let partition = partition_of(&env.broker, owner.0, &context).await?;
        let route = env
            .broker
            .route_part(&multi::SOCIAL_BRIEF_PEEK, partition.0);
        let reply = env.broker.request(&route, &req, &context).await;
        reply.map_err(|error| error.to_string())
    };

    let rsp = match peeked.await {
        Ok(rsp) => rsp,
        Err(error) => {
            debug!("brief of {owner} not read, its saved home option stands: {error}");
            return None;
        }
    };
    let brief = rsp.briefs.into_iter().find(|brief| brief.uid == owner.0)?;

    brief.home.map(|home| home.enter_option)
}

/// The owner's facts from the game it is online on; `None` while offline or not answering.
async fn online_facts(env: &RuntimeEnv, owner: Uid) -> Option<OwnerFacts> {
    if let Some(facts) = local_facts(env, owner).await {
        return Some(facts);
    }

    let context = Context::for_player(owner);
    let here = env.broker.identity().id;
    let game = facts_game(here, locate(env, owner, &context).await)?;
    let req = HomeOwnerFactsReq {
        owner_uid: owner.0,
        ..HomeOwnerFactsReq::default()
    };
    let route = env.broker.route_to(&game::HOME_OWNER_FACTS, game);

    match env.broker.request(&route, &req, &context).await {
        Ok(rsp) => rsp.facts.map(facts_from_wire),
        Err(error) => {
            debug!("facts of {owner} on game {game:?} not read, judged offline: {error}");
            None
        }
    }
}

/// Node's game for the owner, unless that is this one, whose locator just missed it.
fn facts_game(here: ServerId, located: Option<ServerId>) -> Option<ServerId> {
    located.filter(|game| *game != here)
}

async fn local_facts(env: &RuntimeEnv, owner: Uid) -> Option<OwnerFacts> {
    let world = env.login.locator.world_of(owner)?;
    let facts = world.run(move |cx| {
        let player = cx.world.resource::<PlayerIndex>().get(owner)?;
        Some(owner_facts(cx.world, player))
    });
    facts.await.ok().flatten()
}

/// `home.owner_facts` on the owner's game: its facts only while it is online here.
pub(crate) async fn serve_owner_facts(
    env: &RuntimeEnv,
    req: HomeOwnerFactsReq,
) -> HomeOwnerFactsRsp {
    let facts = local_facts(env, Uid(req.owner_uid)).await;
    HomeOwnerFactsRsp {
        facts: facts.as_ref().map(facts_to_wire),
        ..HomeOwnerFactsRsp::default()
    }
}

/// Claimed and loaded first, then `facts`, so a queued first realm can't shadow them.
pub(crate) async fn start_home(
    env: &RuntimeEnv,
    owner: Uid,
    facts: Option<OwnerFacts>,
) -> Result<WorldHandle, HomeError> {
    let mut last = env.homes.lock(owner).await;
    let home = match env.directory.get(home_key(owner)) {
        Some(home) => home,
        None => {
            // Its stop save is queued once it finished, so the load below finds it.
            if let Some(stopping) = last.take() {
                stopping.finished().await;
            }
            let home = home_save::host(env, owner, facts.is_some()).await?;
            *last = Some(home.clone());
            home
        }
    };

    let started = home.run(move |cx| {
        if let Some(facts) = facts {
            apply_owner_facts(cx.world, &facts);
        }
        apply_pending(cx);
    });
    started.await?;

    Ok(home)
}

/// On the home: official `onServerGetFriendEnterHomeOptionRsp`, then `HomeWorld::canTryEnter`.
pub(super) fn judge_entry(
    world: &mut World,
    uid: Uid,
    target: EnterTarget,
    owner_online: bool,
) -> Result<Entry, Retcode> {
    let owner = world.resource::<WorldOwner>().uid;
    if uid != owner {
        let option = home_root(world)
            .and_then(|root| world.get::<HomeOwnerCard>(root))
            .map_or(0, |card| card.enter_option);
        match FriendEnterHomeOption(option as i32) {
            FriendEnterHomeOption::DIRECT => {}
            FriendEnterHomeOption::REFUSE => return Err(Retcode::HOME_HOME_REFUSE_GUEST_ENTER),
            _ if owner_online => return Ok(Entry::AskOwner),
            _ => return Err(Retcode::HOME_OWNER_OFFLINE),
        }
    }
    if current_module(world).is_none() {
        return Err(Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME);
    }
    let now = world.resource::<WallClock>().now();
    let allowed = world.get_resource_or_init::<AllowedGuests>().uids(now);
    admission(world, uid, &allowed)?;

    let ttl = world
        .get_resource::<CoopTimes>()
        .copied()
        .unwrap_or_default();
    let until = now.saturating_add(ttl.enter_ttl);
    world.resource_mut::<AllowedGuests>().allow(uid, until);
    world
        .get_resource_or_init::<HomeArrivals>()
        .0
        .insert(uid, target);
    Ok(Entry::Allowed)
}

/// Back on the visitor's world: the answer, then the move an allowed verdict starts.
fn conclude(cx: &mut WorldCx<'_>, uid: Uid, owner: Uid, verdict: Result<Entry, Retcode>) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let asked = verdict == Ok(Entry::Asked);
    let Some(outcome) = settle(cx.world, player, owner, verdict) else {
        return debug!("home verdict for {uid} without its pending try, dropped");
    };
    // Official replies to an asked owner's visitor only from the owner's answer.
    if asked {
        return;
    }
    let allowed = outcome.is_ok();
    answer(cx.world, uid, owner, outcome);
    if allowed {
        let home = LeaveReason::Transfer(Target::Home(owner));
        defer(cx.world, move |cx| leave_world(cx, uid, home));
    }
}

/// Official `onServerTryEnterHomeRsp`: only the pending try's verdict, rechecked; `None` drops it.
fn settle(
    world: &mut World,
    player: Entity,
    owner: Uid,
    verdict: Result<Entry, Retcode>,
) -> Option<Result<(), MpRefusal>> {
    let pending = world.get::<TryingHome>(player);
    if pending.is_none_or(|pending| pending.owner != owner) {
        return None;
    }
    world.entity_mut(player).remove::<TryingHome>();

    if verdict == Ok(Entry::Asked) {
        let now = world.resource::<WallClock>().now();
        let applying = ApplyingHome::new(owner, now);
        world.entity_mut(player).insert(applying);
        home_apply::refuse_when_run_out(world, player, applying.until);
        return Some(Ok(()));
    }
    let outcome = match verdict {
        Ok(_) => visitor_refusal(world, player, owner),
        Err(retcode) => Err(MpRefusal {
            retcode,
            params: Vec::new(),
        }),
    };
    if outcome.is_ok() {
        remember_return(world, player);
    }

    Some(outcome)
}

/// Official `setMyCurSceneId` before the move, so leaving the home or relogging lands here.
pub(super) fn remember_return(world: &mut World, player: Entity) {
    if !in_own_main_world(world, player) {
        return;
    }
    let Some(scene_id) = world.get::<ScenePresence>(player).map(|at| at.scene_id) else {
        return;
    };
    let location = world
        .get::<PlayerLocation>(player)
        .copied()
        .unwrap_or_default();
    let (pos, rot) = (location.last_valid_pos, location.last_valid_rot);
    set_return_location(world, player, scene_id, pos, rot);
}

pub(super) fn answer(world: &mut World, uid: Uid, owner: Uid, outcome: Result<(), MpRefusal>) {
    let (retcode, param_list) = match outcome {
        Ok(()) => (Retcode::SUCC, Vec::new()),
        Err(refusal) => (refusal.retcode, refusal.params),
    };
    let rsp = TryEnterHomeRsp {
        retcode: retcode.0,
        target_uid: owner.0,
        param_list,
        ..TryEnterHomeRsp::default()
    };
    send(world, Recipient::Player(uid), rsp);
}

/// The login half of a transfer into `owner`'s home: its world and where the visitor arrives.
pub(crate) async fn admit_home(
    env: &RuntimeEnv,
    uid: Uid,
    owner: Uid,
) -> Result<(WorldHandle, Arrival), Retcode> {
    let home = env.directory.get(home_key(owner)).ok_or(Retcode::FAIL)?;
    let admitted = home.run(move |cx| home_admits(cx.world, uid)).await;
    let arrival = admitted.map_err(|error| {
        debug!("{uid} could not reach the home of {owner}: {error}");
        Retcode::FAIL
    })??;
    Ok((home, arrival))
}

/// On the home: the visitor's allowance consumed into an arrival at its requested spot.
pub(crate) fn home_admits(world: &mut World, uid: Uid) -> Result<Arrival, Retcode> {
    let now = world.resource::<WallClock>().now();
    let ttl = world
        .get_resource::<CoopTimes>()
        .copied()
        .unwrap_or_default();
    let until = now.saturating_add(ttl.enter_ttl);
    let mut allowed = world.get_resource_or_init::<AllowedGuests>();
    if !allowed.reserve(uid, now, until) {
        return Err(Retcode::FAIL);
    }
    let target = world
        .get_resource_or_init::<HomeArrivals>()
        .0
        .remove(&uid)
        .unwrap_or(EnterTarget::Default);
    let dest = arrival_dest(world, target).ok_or(Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME)?;
    Ok(Arrival {
        dest,
        reason: coop_reason(CoopReason::EnterHome, None),
        from: ArrivalFrom::Elsewhere,
    })
}

/// The current exterior's born pose, its main house, or one of its scene points.
fn arrival_dest(world: &World, target: EnterTarget) -> Option<TransferDest> {
    let module = current_module(world)?;
    let scene_id = module.exterior;
    let exterior = module.scenes.get(&scene_id)?;
    let born = born_dest(exterior);
    let dest = match target {
        EnterTarget::MainHouse => match exterior.main_house {
            Some(house) => TransferDest::Pos {
                scene_id,
                pos: house.pose.pos,
                rot: Some(house.pose.rot),
            },
            None => born,
        },
        EnterTarget::Point(point) => {
            let point_id = PointId(point);
            let data = &world.resource::<GameData>().0;
            let points = data.scene().points.get(&scene_id);
            match points.and_then(|points| points.get(point_id)) {
                Some(_) => TransferDest::Point { scene_id, point_id },
                None => born,
            }
        }
        EnterTarget::Default | EnterTarget::SafePoint => born,
    };
    Some(dest)
}

/// 052 told the visitor it was kicked; it goes back to its own world.
fn visitor_kicked(world: &mut World, event: &HomeVisitorKicked) {
    let uid = event.uid;
    let own = LeaveReason::Transfer(Target::Player(uid));
    defer(world, move |cx| leave_world(cx, uid, own));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_common::proto::{PlayerBrief, PlayerHomeBrief};
    use open_shen_ecs::prelude::{
        Registrar, Registry, SaveEnvelope, SignalQueue, WorldInit, WorldRole, fire_due,
        rewind_wall_clock,
    };
    use open_shen_feature_match::match_state::MatchTarget;
    use open_shen_proto::game::MpSettingType;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
    use open_shen_transport::proto::{ApplyKind, MpApplyResultNotify, transfer_target};
    use open_shen_types::{AccountId, DungeonId, PermissionSet, SceneId, Vec3};
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_home::arrangement::SceneArrangement;
    use open_shen_world_home::module::{HomeModules, ModuleState, choose_first_module};
    use open_shen_world_scene::enter::{LeavingWorld, TransferReason};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::location::SavedPresence;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::coop::testing::{self, Coop, GUEST, HOST, NOW, PEER, THERE, into_dungeon};
    use crate::login::{LoginEpoch, OnlineEntry};
    use crate::runtime::testing::{Briefs, Homes, LEVEL, big, env_on, fixture_pack, game_broker};
    use crate::runtime::{HomeFact, RuntimeConfig};

    const OWNER: Uid = HOST;

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_home::PLUGIN);
        registrar.add(open_shen_feature_home::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        registrar.finish().unwrap()
    }

    fn real_pack() -> Option<ResourcePack> {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return None;
        };
        let dir = PackDir::open(&ResourcesConfig { path: path.into() }).unwrap();
        Some(ResourcePack::load_from(&dir, &Area::ALL).unwrap())
    }

    /// `OWNER`'s home over `pack`, with `players` restored in it.
    fn home(pack: ResourcePack, players: &[Uid]) -> World {
        let registry = Arc::new(registry());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Home,
            seed: 1,
            data: Arc::new(pack),
            now: NOW,
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        for &uid in players {
            let role = if uid == OWNER {
                WorldRole::Owner
            } else {
                WorldRole::Guest
            };
            let envelope = SaveEnvelope::default();
            registry
                .restore_player(&mut world, uid, &envelope, role)
                .unwrap();
        }
        world
    }

    fn retcode(result: Result<(), MpRefusal>) -> Result<(), Retcode> {
        result.map_err(|refusal| refusal.retcode)
    }

    fn trying(world: &mut World, player: Entity, owner: Uid) {
        let until = NOW.saturating_add(TRY_ENTER_TIMEOUT);
        world.entity_mut(player).insert(TryingHome { owner, until });
    }

    fn set_option(world: &mut World, option: FriendEnterHomeOption) {
        let root = home_root(world).unwrap();
        world.get_mut::<HomeOwnerCard>(root).unwrap().enter_option = option.0 as u32;
    }

    #[test]
    fn a_visitor_in_a_dungeon_or_on_the_move_is_refused() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        assert_eq!(visitor_refusal(&world, player, HOST), Ok(()));

        world.entity_mut(player).insert(LeavingWorld);
        let moving = retcode(visitor_refusal(&world, player, HOST));
        world.entity_mut(player).remove::<LeavingWorld>();
        into_dungeon(&mut world, player, DungeonKind::Fight);
        let in_dungeon = retcode(visitor_refusal(&world, player, HOST));

        assert_eq!(moving, Err(Retcode::HOME_IN_TRY_ENTER_PROCESS));
        assert_eq!(in_dungeon, Err(Retcode::HOME_IN_DUNGEON));
    }

    #[test]
    fn another_players_home_needs_a_friendship() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        assert_eq!(
            retcode(visitor_refusal(&world, player, GUEST)),
            Err(Retcode::NOT_FRIEND)
        );
    }

    #[test]
    fn a_visitor_in_a_match_is_refused_before_its_dungeon() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        into_dungeon(&mut world, player, DungeonKind::Fight);
        let starting = MatchState::Starting {
            target: MatchTarget::Dungeon(DungeonId(1)),
            params: Vec::new(),
        };
        world.entity_mut(player).insert(starting);

        let refused = retcode(visitor_refusal(&world, player, HOST));

        assert_eq!(refused, Err(Retcode::HOME_IN_MATCH));
    }

    #[test]
    fn a_second_try_waits_for_the_first_until_it_times_out() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        trying(&mut world, player, HOST);

        let pending = retcode(visitor_refusal(&world, player, HOST));
        let later = NOW.saturating_add(TRY_ENTER_TIMEOUT);
        world.resource_mut::<WallClock>().set(later);
        let expired = retcode(visitor_refusal(&world, player, HOST));

        assert_eq!(pending, Err(Retcode::HOME_IN_TRY_ENTER_PROCESS));
        assert_eq!(expired, Ok(()));
    }

    #[test]
    fn a_verdict_without_its_pending_try_is_dropped() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);

        let untried = settle(&mut world, player, HOST, Ok(Entry::Allowed));
        trying(&mut world, player, GUEST);
        let other_home = settle(&mut world, player, HOST, Ok(Entry::Allowed));

        assert_eq!(untried, None);
        assert_eq!(other_home, None);
        assert!(world.get::<TryingHome>(player).is_some());
    }

    #[test]
    fn an_allowed_verdict_is_refused_after_the_visitor_went_into_a_dungeon() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        trying(&mut world, player, HOST);
        into_dungeon(&mut world, player, DungeonKind::Fight);

        let settled = settle(&mut world, player, HOST, Ok(Entry::Allowed));

        assert_eq!(settled.map(retcode), Some(Err(Retcode::HOME_IN_DUNGEON)));
        assert!(world.get::<TryingHome>(player).is_none());
    }

    #[test]
    fn an_allowed_verdict_keeps_the_spot_a_resume_from_the_home_comes_back_to() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let location = PlayerLocation {
            last_valid_pos: Vec3::new(10.0, 20.0, 30.0),
            last_valid_rot: Vec3::new(0.0, 90.0, 0.0),
            ..PlayerLocation::default()
        };
        world.entity_mut(player).insert(location);
        trying(&mut world, player, HOST);

        let settled = settle(&mut world, player, HOST, Ok(Entry::Allowed));

        let saved = world.get::<SavedPresence>(player).copied().unwrap();
        assert_eq!(settled, Some(Ok(())));
        assert_eq!(saved.prev_scene, Some(SceneId(3)));
        assert_eq!(
            (saved.prev_pos, saved.prev_rot),
            (location.last_valid_pos, location.last_valid_rot)
        );
        assert!(saved.resume_at_prev);
    }

    async fn asked_and_left_waiting(coop: &Coop, refuse_run_out: bool) {
        let world = coop.world(GUEST);
        let asked = world.run(move |cx| {
            let times = CoopTimes {
                refuse_home_apply_run_out: refuse_run_out,
                ..CoopTimes::default()
            };
            cx.world.insert_resource(times);
            let player = cx.world.resource::<PlayerIndex>().get(GUEST).unwrap();
            trying(cx.world, player, HOST);
            conclude(cx, GUEST, HOST, Ok(Entry::Asked));
        });
        asked.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_visitor_whose_owner_never_answers_is_refused_when_its_wait_runs_out() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        asked_and_left_waiting(&coop, true).await;

        let early = coop.none(8, MessageKind::TryEnterHomeRsp).await;
        coop.pass(10).await;
        let notify = coop
            .next(8, MessageKind::PlayerApplyEnterHomeResultNotify)
            .await;
        let rsp = coop.next(8, MessageKind::TryEnterHomeRsp).await;

        assert!(early, "refused before the wait ran out");
        let Packet::PlayerApplyEnterHomeResultNotify(notify) = notify else {
            unreachable!("next stops at its kind");
        };
        assert!(!notify.is_agreed);
        assert_eq!(notify.target_uid, HOST.0);
        let Packet::TryEnterHomeRsp(rsp) = rsp else {
            unreachable!("next stops at its kind");
        };
        assert_eq!(rsp.retcode, Retcode::HOME_APPLY_ENTER_OTHER_HOME_FAIL.0);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_owners_answer_after_the_run_out_refusal_is_dropped() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        asked_and_left_waiting(&coop, true).await;
        coop.pass(10).await;
        coop.next(8, MessageKind::TryEnterHomeRsp).await;
        let agreed = MpApplyResultNotify {
            kind: ApplyKind::HOME,
            applicant_uid: GUEST.0,
            target_uid: HOST.0,
            agreed: true,
            ..MpApplyResultNotify::default()
        };

        home_apply::deliver(&coop.harness.env, agreed).await;

        assert!(coop.none(8, MessageKind::TryEnterHomeRsp).await);
        coop.shutdown().await;
    }

    #[test]
    fn a_wait_runs_out_into_a_refusal_even_after_the_clock_was_set_back() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, GUEST);
        let player = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        trying(&mut world, player, HOST);
        settle(&mut world, player, HOST, Ok(Entry::Asked));

        let back = NOW.saturating_sub(Duration::from_secs(60));
        rewind_wall_clock(&mut world, back);
        let run_out = back.saturating_add(Duration::from_secs(10));
        world.resource_mut::<WallClock>().set(run_out);
        fire_due(&mut world, &mut |_| {});

        let answered = testing::sent(&mut world)
            .into_iter()
            .find_map(|(_, packet)| match packet {
                Packet::TryEnterHomeRsp(rsp) => Some(rsp.retcode),
                _ => None,
            });
        assert_eq!(answered, Some(Retcode::HOME_APPLY_ENTER_OTHER_HOME_FAIL.0));
        assert!(world.get::<ApplyingHome>(player).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn with_the_run_out_refusal_off_the_visitor_hears_nothing_as_official() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        asked_and_left_waiting(&coop, false).await;

        coop.pass(11).await;

        assert!(coop.none(8, MessageKind::TryEnterHomeRsp).await);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_visitor_whose_owner_was_asked_gets_no_reply_until_the_owner_answers() {
        let mut coop = Coop::pair(MpSettingType::ENTER_FREELY).await;
        let world = coop.world(GUEST);
        let concluded = world.run(|cx| {
            let player = cx.world.resource::<PlayerIndex>().get(GUEST).unwrap();
            trying(cx.world, player, HOST);
            conclude(cx, GUEST, HOST, Ok(Entry::Asked));
            cx.world
                .get::<ApplyingHome>(player)
                .map(|applying| applying.owner)
        });

        let applying = concluded.await.unwrap();

        assert_eq!(applying, Some(HOST));
        assert!(coop.none(8, MessageKind::TryEnterHomeRsp).await);
        coop.shutdown().await;
    }

    #[test]
    fn a_verdict_that_asked_the_owner_waits_for_the_owner() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        trying(&mut world, player, GUEST);

        let settled = settle(&mut world, player, GUEST, Ok(Entry::Asked));

        let applying = world.get::<ApplyingHome>(player).copied();
        assert_eq!(settled.map(retcode), Some(Ok(())));
        assert_eq!(applying.map(|applying| applying.owner), Some(GUEST));
        assert!(world.get::<TryingHome>(player).is_none());
    }

    #[test]
    fn a_friend_is_turned_away_or_the_owner_asked_by_the_homes_option() {
        let mut world = home(fixture_pack(), &[]);
        let judge =
            |world: &mut World, online| judge_entry(world, GUEST, EnterTarget::Default, online);

        set_option(&mut world, FriendEnterHomeOption::REFUSE);
        let refused = judge(&mut world, false);
        set_option(&mut world, FriendEnterHomeOption::NEED_CONFIRM);
        let offline = judge(&mut world, false);
        let online = judge(&mut world, true);

        assert_eq!(refused, Err(Retcode::HOME_HOME_REFUSE_GUEST_ENTER));
        assert_eq!(offline, Err(Retcode::HOME_OWNER_OFFLINE));
        assert_eq!(online, Ok(Entry::AskOwner));
    }

    #[test]
    fn a_home_without_a_realm_takes_nobody_in() {
        let mut world = home(fixture_pack(), &[]);

        let judged = judge_entry(&mut world, OWNER, EnterTarget::Default, true);

        assert_eq!(judged, Err(Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME));
        assert_eq!(home_admits(&mut world, OWNER), Err(Retcode::FAIL));
    }

    #[test]
    fn an_allowed_friend_arrives_once_at_the_exteriors_born_pose() {
        let Some(pack) = real_pack() else {
            return;
        };
        let mut world = home(pack, &[]);
        choose_first_module(&mut world, 1).unwrap();
        set_option(&mut world, FriendEnterHomeOption::DIRECT);

        judge_entry(&mut world, GUEST, EnterTarget::Default, false).unwrap();
        let first = home_admits(&mut world, GUEST);
        let again = home_admits(&mut world, GUEST);

        let module = current_module(&world).unwrap();
        let born = born_dest(&module.scenes[&module.exterior]);
        let arrival = first.unwrap();
        assert_eq!(arrival.dest, born);
        assert_eq!(arrival.reason, TransferReason::EnterHome);
        assert_eq!(again, Err(Retcode::FAIL));
    }

    #[test]
    fn the_owner_comes_home_past_its_own_refusing_option_to_the_main_house() {
        let Some(pack) = real_pack() else {
            return;
        };
        let mut world = home(pack, &[]);
        choose_first_module(&mut world, 1).unwrap();
        set_option(&mut world, FriendEnterHomeOption::REFUSE);

        judge_entry(&mut world, OWNER, EnterTarget::MainHouse, true).unwrap();
        let arrival = home_admits(&mut world, OWNER).unwrap();

        let module = current_module(&world).unwrap();
        let house = module.scenes[&module.exterior].main_house.unwrap();
        let expected = TransferDest::Pos {
            scene_id: module.exterior,
            pos: house.pose.pos,
            rot: Some(house.pose.rot),
        };
        assert_eq!(arrival.dest, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_queued_first_realm_gives_way_to_the_owners_realm_and_trust_rank() {
        let Some(pack) = real_pack() else {
            return;
        };
        let (mut env, _homes) = hosting().await;
        env.data = Arc::new(pack);
        let first = |world: &mut World| {
            choose_first_module(world, 1).ok();
        };
        env.home_pending
            .push(OWNER, HomeFact::FirstModule, Box::new(first));
        let facts = OwnerFacts {
            module: Some(2),
            level: Some(HomeLevel { level: 5, exp: 30 }),
            ..OwnerFacts::default()
        };

        let home = start_home(&env, OWNER, Some(facts)).await.unwrap();

        let started = home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            let module = current_module(cx.world).map(|module| module.module_id);
            (module, cx.world.get::<HomeLevel>(root).copied())
        });
        let (module, level) = started.await.unwrap();
        assert_eq!(module, Some(2));
        assert_eq!(level, Some(HomeLevel { level: 5, exp: 30 }));
    }

    async fn hosting() -> (RuntimeEnv, Homes) {
        let (bus, broker) = game_broker();
        let homes = Homes::serve(&bus).await;
        let config = RuntimeConfig::default();
        let (env, _events) = env_on(registry(), config, broker, LoginSaveConfig::default());
        (env, homes)
    }

    /// One module with its exterior laid out bare, enough for `judge_entry`.
    fn realm() -> HomeModules {
        let exterior = SceneArrangement {
            scene_id: SceneId(2001),
            ..SceneArrangement::default()
        };
        let module = ModuleState {
            module_id: 1,
            exterior: SceneId(2001),
            room_scene: SceneId(2002),
            scenes: BTreeMap::from([(SceneId(2001), exterior)]),
        };
        HomeModules {
            current: Some(1),
            modules: BTreeMap::from([(1, module)]),
        }
    }

    fn enter_rsp(retcode: Retcode, outcome: HomeEnterOutcome, enter: Retcode) -> HomeEnterRsp {
        HomeEnterRsp {
            retcode: retcode.0,
            outcome,
            enter_retcode: enter.0,
            ..HomeEnterRsp::default()
        }
    }

    #[test]
    fn the_hosting_games_answer_is_the_visitors_verdict() {
        let allowed = enter_rsp(Retcode::SUCC, HomeEnterOutcome::ALLOWED, Retcode::SUCC);
        let refused = enter_rsp(
            Retcode::SUCC,
            HomeEnterOutcome::REFUSED,
            Retcode::HOME_HOME_REFUSE_GUEST_ENTER,
        );
        let failed = enter_rsp(Retcode::FAIL, HomeEnterOutcome::NONE, Retcode::SUCC);

        assert_eq!(elsewhere_verdict(&allowed), Ok(Entry::Allowed));
        assert_eq!(
            elsewhere_verdict(&refused),
            Err(Retcode::HOME_HOME_REFUSE_GUEST_ENTER)
        );
        assert_eq!(elsewhere_verdict(&failed), Err(Retcode::FAIL));
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_enter_from_another_game_is_judged_on_the_home_hosted_here() {
        let (mut env, _homes) = hosting().await;
        env.data = Arc::new(fixture_pack());
        let req = HomeEnterReq {
            visitor_uid: GUEST.0,
            owner_uid: OWNER.0,
            visitor_game_id: 2,
            ..HomeEnterReq::default()
        };
        let unsaved = serve_enter(&env, req.clone()).await;
        let facts = OwnerFacts::default();
        let home = start_home(&env, OWNER, Some(facts)).await.unwrap();
        home.run(|cx| set_option(cx.world, FriendEnterHomeOption::REFUSE))
            .await
            .unwrap();

        let refused = serve_enter(&env, req).await;

        let no_home = Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME;
        let expected = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, no_home);
        assert_eq!(unsaved, expected);
        let option = Retcode::HOME_HOME_REFUSE_GUEST_ENTER;
        let expected = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, option);
        assert_eq!(refused, expected);
    }

    #[test]
    fn the_requested_spot_and_the_owners_facts_survive_home_enter() {
        let facts = OwnerFacts {
            module: Some(2),
            level: Some(HomeLevel { level: 5, exp: 30 }),
            unlocks: HomeUnlocks {
                modules: [1, 2].into(),
                suites: [7].into(),
                bgms: [9].into(),
            },
            nickname: "Owner".to_owned(),
            enter_option: FriendEnterHomeOption::REFUSE.0 as u32,
            blueprint_option: FriendCopyOption {
                allow_copy: true,
                owner_confirms: true,
            },
        };
        let targets = [
            EnterTarget::Default,
            EnterTarget::MainHouse,
            EnterTarget::SafePoint,
            EnterTarget::Point(4),
        ];
        for target in targets {
            let req = enter_request(GUEST, OWNER, 2, target, Some(&facts));
            assert_eq!(requested_target(&req), target);
            assert_eq!(req.owner_facts.map(facts_from_wire), Some(facts.clone()));
        }

        let fresh = OwnerFacts::default();
        let bare = enter_request(GUEST, OWNER, 2, EnterTarget::Default, Some(&fresh));
        let unknown = enter_request(GUEST, OWNER, 2, EnterTarget::Default, None);

        assert_eq!(bare.owner_facts.map(facts_from_wire), Some(fresh));
        assert_eq!(unknown.owner_facts, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_enter_from_another_game_lands_on_the_spot_it_asked_for() {
        let (mut env, _homes) = hosting().await;
        env.data = Arc::new(fixture_pack());
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.entity_mut(root).insert(realm());
            set_option(cx.world, FriendEnterHomeOption::DIRECT);
        })
        .await
        .unwrap();
        let req = enter_request(GUEST, OWNER, 2, EnterTarget::MainHouse, None);

        let rsp = serve_enter(&env, req).await;

        let arrival = home.run(|cx| {
            let arrivals = cx.world.resource::<HomeArrivals>();
            arrivals.0.get(&GUEST).copied()
        });
        let allowed = enter_rsp(Retcode::SUCC, HomeEnterOutcome::ALLOWED, Retcode::SUCC);
        assert_eq!(rsp, allowed);
        assert_eq!(arrival.await.unwrap(), Some(EnterTarget::MainHouse));
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_enter_judges_on_the_owners_facts_it_carries() {
        let (mut env, _homes) = hosting().await;
        env.data = Arc::new(fixture_pack());
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        home.run(|cx| set_option(cx.world, FriendEnterHomeOption::DIRECT))
            .await
            .unwrap();
        let carrying = |option: FriendEnterHomeOption| {
            let facts = OwnerFacts {
                enter_option: option.0 as u32,
                ..OwnerFacts::default()
            };
            enter_request(GUEST, OWNER, 2, EnterTarget::Default, Some(&facts))
        };
        let bare = enter_request(GUEST, OWNER, 2, EnterTarget::Default, None);

        let refused = serve_enter(&env, carrying(FriendEnterHomeOption::REFUSE)).await;
        let asking = serve_enter(&env, carrying(FriendEnterHomeOption::NEED_CONFIRM)).await;
        let offline = serve_enter(&env, bare).await;

        let refuse = Retcode::HOME_HOME_REFUSE_GUEST_ENTER;
        let refusal = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, refuse);
        assert_eq!(refused, refusal);
        let cardless = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, Retcode::FAIL);
        assert_eq!(asking, cardless);
        let owner_offline = Retcode::HOME_OWNER_OFFLINE;
        let expected = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, owner_offline);
        assert_eq!(offline, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_enter_for_an_online_owner_without_a_saved_home_starts_from_its_facts() {
        let (mut env, _homes) = hosting().await;
        env.data = Arc::new(fixture_pack());
        let world = env.directory.get_or_start(big(OWNER.0), &env);
        let placed = world.run(|cx| {
            let envelope = SaveEnvelope::default();
            let role = WorldRole::Owner;
            let restored = cx.registry.restore_player(cx.world, OWNER, &envelope, role);
            restored.map(|_| ())
        });
        placed.await.unwrap().unwrap();
        let online = OnlineEntry {
            world,
            session: None,
            epoch: LoginEpoch::new(1).unwrap(),
            account: AccountId(1),
            permissions: PermissionSet::empty(),
            created_at: NOW,
            account_updated_at: Default::default(),
        };
        env.login.locator.insert(OWNER, online);
        let req = HomeEnterReq {
            visitor_uid: GUEST.0,
            owner_uid: OWNER.0,
            visitor_game_id: 2,
            ..HomeEnterReq::default()
        };

        let rsp = serve_enter(&env, req).await;

        let no_home = Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME.0;
        assert_ne!(rsp.enter_retcode, no_home);
        assert!(env.directory.get(home_key(OWNER)).is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_claimed_elsewhere_is_entered_there() {
        let mut coop = Coop::apart().await;
        let homes = coop.harness.homes().await;
        coop.born(7, OWNER).await;
        let there = coop.peer.as_ref().unwrap().env.clone();
        let home = start_home(&there, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.entity_mut(root).insert(realm());
        })
        .await
        .unwrap();
        homes.hosted_elsewhere(OWNER, PEER);

        coop.on(OWNER, |world| {
            let target = EnterTarget::Default;
            let enter = EnterHome {
                uid: OWNER,
                owner: OWNER,
                target,
            };
            world.resource_mut::<SignalQueue>().intent(enter);
        })
        .await;
        let rsp = coop.next(7, MessageKind::TryEnterHomeRsp).await;
        let (target, _, _) = coop.transferred(7, OWNER).await;

        let Packet::TryEnterHomeRsp(rsp) = rsp else {
            unreachable!("next stops at the kind");
        };
        assert_eq!((rsp.retcode, rsp.target_uid), (Retcode::SUCC.0, OWNER.0));
        let home_target = transfer_target::Target::HomeOwnerUid(OWNER.0);
        assert_eq!(target.target, Some(home_target));
        assert!(coop.harness.env.directory.get(home_key(OWNER)).is_none());
        coop.shutdown().await;
    }

    fn live_facts(world: &mut World) -> OwnerFacts {
        let player = world.resource::<PlayerIndex>().get(OWNER).unwrap();
        owner_facts(world, player)
    }

    #[test]
    fn the_owners_facts_are_asked_of_the_game_holding_it_never_of_this_one() {
        let here = ServerId::new(1).unwrap();
        let there = ServerId::new(PEER).unwrap();

        assert_eq!(facts_game(here, Some(there)), Some(there));
        assert_eq!(facts_game(here, Some(here)), None);
        assert_eq!(facts_game(here, None), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_facts_request_is_answered_only_for_an_owner_online_here() {
        let mut coop = Coop::start().await;
        coop.born(7, OWNER).await;
        let ask = |uid: Uid| HomeOwnerFactsReq {
            owner_uid: uid.0,
            ..HomeOwnerFactsReq::default()
        };

        let online = serve_owner_facts(&coop.harness.env, ask(OWNER)).await;
        let offline = serve_owner_facts(&coop.harness.env, ask(GUEST)).await;

        let live = coop.on(OWNER, live_facts).await;
        assert_eq!(online.facts.map(facts_from_wire), Some(live));
        assert_eq!(offline.facts, None);
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_enter_judges_an_owner_on_another_game_on_its_live_facts() {
        let mut coop = Coop::apart().await;
        let _homes = coop.harness.homes().await;
        coop.born(THERE + 7, OWNER).await;
        let here = coop.harness.env.clone();
        let saved = OwnerFacts {
            nickname: "Saved".to_owned(),
            enter_option: FriendEnterHomeOption::REFUSE.0 as u32,
            ..OwnerFacts::default()
        };
        let home = start_home(&here, OWNER, Some(saved)).await.unwrap();
        home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.entity_mut(root).insert(realm());
        })
        .await
        .unwrap();
        let req = enter_request(GUEST, OWNER, 3, EnterTarget::Default, None);

        let rsp = serve_enter(&here, req).await;

        let live = coop.on(OWNER, live_facts).await;
        let card = home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.get::<HomeOwnerCard>(root).cloned()
        });
        let card = card.await.unwrap().unwrap();
        assert_eq!(card.enter_option, live.enter_option);
        assert_eq!(card.nickname, live.nickname);
        let cardless = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, Retcode::FAIL);
        assert_eq!(rsp, cardless);
        coop.shutdown().await;
    }

    fn briefed(option: FriendEnterHomeOption) -> PlayerBrief {
        let home = PlayerHomeBrief {
            enter_option: option.0 as u32,
            ..PlayerHomeBrief::default()
        };
        PlayerBrief {
            uid: OWNER.0,
            home: Some(home),
            ..PlayerBrief::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_offline_owners_home_is_judged_on_the_option_its_brief_published() {
        let (bus, broker) = game_broker();
        let _homes = Homes::serve(&bus).await;
        let briefs = Briefs::serve(&bus).await;
        let config = RuntimeConfig::default();
        let (mut env, _events) = env_on(registry(), config, broker, LoginSaveConfig::default());
        env.data = Arc::new(fixture_pack());
        let saved = OwnerFacts {
            enter_option: FriendEnterHomeOption::REFUSE.0 as u32,
            ..OwnerFacts::default()
        };
        let home = start_home(&env, OWNER, Some(saved)).await.unwrap();
        home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.entity_mut(root).insert(realm());
        })
        .await
        .unwrap();
        let req = enter_request(GUEST, OWNER, 2, EnterTarget::Default, None);

        let unpublished = serve_enter(&env, req.clone()).await;
        briefs.publish(briefed(FriendEnterHomeOption::NEED_CONFIRM));
        let confirming = serve_enter(&env, req.clone()).await;
        briefs.publish(briefed(FriendEnterHomeOption::DIRECT));
        let direct = serve_enter(&env, req).await;

        let card = home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world
                .get::<HomeOwnerCard>(root)
                .map(|card| card.enter_option)
        });
        let refuse = Retcode::HOME_HOME_REFUSE_GUEST_ENTER;
        let saved_refusal = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, refuse);
        assert_eq!(unpublished, saved_refusal);
        let offline = Retcode::HOME_OWNER_OFFLINE;
        let owner_offline = enter_rsp(Retcode::SUCC, HomeEnterOutcome::REFUSED, offline);
        assert_eq!(confirming, owner_offline);
        let allowed = enter_rsp(Retcode::SUCC, HomeEnterOutcome::ALLOWED, Retcode::SUCC);
        assert_eq!(direct, allowed);
        let direct_option = FriendEnterHomeOption::DIRECT.0 as u32;
        assert_eq!(card.await.unwrap(), Some(direct_option));
    }
}
