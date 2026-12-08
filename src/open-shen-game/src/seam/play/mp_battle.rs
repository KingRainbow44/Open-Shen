//! The mp play battle over the play records: the jump, prepare, battle and its reward.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_feature_match::match_state::{MatchState, MatchTarget, RemoveReason};
use open_shen_feature_match::play::mp::JumpMpPlay;
use open_shen_feature_match::play::mp_battle::{
    Cleared, CountStep, MpPlayState, PrepareStep, drop_limit_type,
};
use open_shen_feature_match::play::{ClosedMpPlay, PlayRecord, PlayRecords};
use open_shen_feature_match::request::CancelMatch;
use open_shen_lua::ScriptEvent;
use open_shen_player_core::item::{
    ActionReason, Cost, check_cost, check_grant, flush_item_notifies, grant, pay,
};
use open_shen_player_watcher::WatcherEvent;
use open_shen_proto::game::{
    ActionReasonType, GadgetBornType, MpPlayPrepareInterruptNotify, MpPlayPrepareNotify,
    MpPlayRewardInfo, Retcode, VisionType,
};
use open_shen_resources::{MpPlayGroupRow, MpPlayWatcherRow, TypeName, WatcherTriggerType};
use open_shen_types::{
    ConfigId, EntityId, GadgetId, GroupId, ItemCount, ItemId, SceneId, Uid, Vec3,
};
use open_shen_world_gadget::Interactable;
use open_shen_world_gadget::gadget::{GadgetSpawn, leave_dead_as, spawn_gadget};
use open_shen_world_gadget::interact::{InteractReward, ItemLimit};
use open_shen_world_gadget::play::{
    BattleInfo, BattleTitle, MpPlayBattleEnd, MpPlayBattleHooks, MpPlayRewardPoint, TitleTrigger,
    assign_titles,
};
use open_shen_world_group::api::find_or_load_group;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::load::block_group_script;
use open_shen_world_play::scene_play::BattleWatchers;
use open_shen_world_scene::enter::{
    Entering, ScenePresence, TransferDest, TransferReason, begin_transfer,
};
use open_shen_world_scene::entity::{Transform, VisionContext};
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::scene::{get_or_spawn_scene, scene_entity};
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::{WorldMode, WorldState, notify_mp_mode, set_mode};
use tracing::warn;

use super::scene::entry;
use crate::seam::quest::exec::own_world;
use crate::seam::watcher::{feed_uid, finished_mp_play_watchers};

const MAIN_WORLD_SCENE: SceneId = SceneId(3);

/// How often a jumped play counts the players in the battle area.
const COUNT_PERIOD: Duration = Duration::from_secs(5);

/// A player this close to the battle centre stays in place on a jump.
const STAY_RADIUS: f32 = 80.0;

/// Slot 0 is the reward gadget id.
///
/// The 7.2 value is a `MpPlayRewardPoint` gadget.
const MP_PLAY_CONFIG: &str = "CONST_VALUE_MP_PLAY_CONFIG";

const ORIGINAL_RESIN: ItemId = ItemId(106);

const TAKE_REASON: ActionReasonType = ActionReasonType::MP_PLAY_TAKE_REWARD;

const DIE: VisionContext = VisionContext { kind: VisionType::DIE, param: 0 };

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_intent(jump_by_intent);
    r.init_world(|world, _| {
        let hooks = MpPlayBattleHooks {
            start: battle_started,
            scored: battle_scored,
            stop: battle_stopped,
            join: joined_halfway,
            exit: left_halfway,
        };
        world.insert_resource(hooks);
    });
}

/// Jumps the play for a skipped match.
fn jump_by_intent(world: &mut World, intent: JumpMpPlay) {
    if let Err(error) = jump(world, intent.host, intent.play_id) {
        warn!("{intent:?}: {error}");
    }
}

/// Jumps the host's play once its match succeeds.
///
/// No record means nothing to run.
pub(super) fn on_match_succ(world: &mut World, host: Uid, play_id: u32) {
    let held = world
        .resource::<PlayerIndex>()
        .get(host)
        .and_then(|player| world.get::<PlayRecords>(player))
        .is_some_and(|records| records.mp_plays.contains_key(&play_id));
    if !held {
        return;
    }

    if let Err(error) = jump(world, host, play_id) {
        warn!("mp play {play_id} of {host} not jumped after its match: {error}");
    }
}

/// Starts the play's jump.
///
/// A play already under way changes nothing.
pub(crate) fn jump(world: &mut World, uid: Uid, play_id: u32) -> Result<(), String> {
    let player = world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or("no player here")?;
    if !own_world(world, uid) {
        return Err(format!("{uid} is not in its own world"));
    }

    let record = live_record(world, player, play_id).ok_or("the play is not open")?;
    if record.battle.state != MpPlayState::None {
        return Ok(());
    }
    let row = entry(world, record.entry_id).ok_or("no entry for the play")?;

    let forced = world.resource::<WorldState>().mode != WorldMode::Multi;
    if forced {
        set_mode(world, WorldMode::Multi);
        notify_mp_mode(world, Recipient::World { except: None });
        crate::seam::refresh_facts(world);
    }
    transfer_to_born(world, &row, forced)?;

    let cleared = with_record(world, player, play_id, PlayRecord::jump);
    release(world, cleared);
    start_count_timer(world, player, play_id);

    Ok(())
}

fn start_count_timer(world: &mut World, player: Entity, play_id: u32) {
    let timer = TimerSpec {
        clock: Clock::Wall,
        delay: COUNT_PERIOD,
        repeat: Repeat::Every(COUNT_PERIOD),
        owner: player,
        callback: on_count_timer,
        payload: play_id.into(),
    };

    match schedule(world, timer) {
        Ok(timer) => {
            with_record(world, player, play_id, |record| {
                record.battle.count_timer = Some(timer);
            });
        }
        Err(error) => warn!("mp play {play_id}: player count timer not started: {error}"),
    }
}

/// Moves players to the born point: everyone when forced, else those away from the battle.
fn transfer_to_born(world: &mut World, row: &MpPlayGroupRow, forced: bool) -> Result<(), String> {
    let (pos, rot) = born_point(world, row).ok_or("no born point")?;
    let players: Vec<(Uid, Entity)> = world.resource::<PlayerIndex>().iter().collect();

    for (uid, player) in players {
        if !forced && in_battle_area(world, player, row, STAY_RADIUS) {
            continue;
        }
        jump_to(world, uid, player, pos, rot);
    }

    Ok(())
}

/// Counts the battle area's players and steps the play.
///
/// A cleared record stops its timer.
fn on_count_timer(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let Ok(play_id) = u32::try_from(fired.payload) else {
        return;
    };
    let Some(record) = live_record(world, player, play_id) else {
        cancel(world, fired.id);
        return;
    };
    let (state, entry_id) = (record.battle.state, record.entry_id);

    let Some(row) = entry(world, entry_id) else {
        warn!("mp play {play_id}: no entry {entry_id}");
        return;
    };

    let players: Vec<(Uid, Entity)> = world.resource::<PlayerIndex>().iter().collect();
    let radius = row.center_radius as f32;
    let (inside, outside): (Vec<_>, Vec<_>) = players
        .into_iter()
        .partition(|&(_, other)| in_battle_area(world, other, &row, radius));

    let in_mp_mode = world.resource::<WorldState>().mode == WorldMode::Multi;
    let Some(min_players) = min_players(world, play_id, state) else {
        return;
    };

    let inside = u32::try_from(inside.len()).unwrap_or(u32::MAX);
    let step = live_record(world, player, play_id).map_or(CountStep::Wait, |record| {
        record.count_step(inside, min_players, in_mp_mode)
    });

    match step {
        CountStep::Wait => {}
        CountStep::Prepare => prepare(world, player, play_id, &row),
        CountStep::Interrupt => interrupt(world, player, play_id, &row),
        CountStep::PullBack => pull_back(world, &row, &outside),
    }
}

/// Only the jump state asks for players.
///
/// `None` when its match row is missing.
fn min_players(world: &World, play_id: u32, state: MpPlayState) -> Option<u32> {
    if state != MpPlayState::Jump {
        return Some(0);
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(matched) = data.dungeon().mp_play_matches.get(play_id) else {
        warn!("mp play {play_id}: no match row, the jump waits");
        return None;
    };

    Some(matched.min_players)
}

/// Pulls back connected players with an avatar that are not moving.
fn pull_back(world: &mut World, row: &MpPlayGroupRow, outside: &[(Uid, Entity)]) {
    let Some((pos, rot)) = born_point(world, row) else {
        warn!(
            "mp play entry {}: no born point to pull players back to",
            row.entry_id
        );
        return;
    };

    for &(uid, player) in outside {
        let moving = world.get::<Entering>(player).is_some();
        let away = world.get::<Disconnected>(player).is_some();
        if moving || away || current_avatar(world, player).is_none() {
            continue;
        }
        jump_to(world, uid, player, pos, rot);
    }
}

/// Starts the countdown with its notify and event, or the battle at once.
fn prepare(world: &mut World, player: Entity, play_id: u32, row: &MpPlayGroupRow) {
    let now_s = now_s(world);
    let prepare_secs = row.prepare_secs;
    let step = with_record(world, player, play_id, |record| {
        record.prepare(now_s, prepare_secs)
    });

    let Some(step) = step else {
        return;
    };

    if step == PrepareStep::Countdown {
        let timer = TimerSpec {
            clock: Clock::Wall,
            delay: Duration::from_secs(prepare_secs.into()),
            repeat: Repeat::Once,
            owner: player,
            callback: on_start_timer,
            payload: play_id.into(),
        };

        match schedule(world, timer) {
            Ok(timer) => {
                with_record(world, player, play_id, |record| {
                    record.battle.start_timer = Some(timer);
                });
            }
            Err(error) => warn!("mp play {play_id}: prepare countdown not started: {error}"),
        }
    }

    let notify = MpPlayPrepareNotify {
        mp_play_id: play_id,
        prepare_end_time: now_s.saturating_add(prepare_secs),
        ..MpPlayPrepareNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);
    raise_on_notify_groups(world, row, EventType::MpPlayPrepare, play_id);
    if step == PrepareStep::Battle {
        raise_on_notify_groups(world, row, EventType::MpPlayBattle, play_id);
    }
}

/// Starts the battle, only while still preparing.
fn on_start_timer(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let Ok(play_id) = u32::try_from(fired.payload) else {
        return;
    };
    let Some(record) = live_record(world, player, play_id) else {
        return;
    };

    if record.battle.state != MpPlayState::Prepare {
        warn!(
            "mp play {play_id}: countdown over in {:?}",
            record.battle.state
        );
        return;
    }
    let entry_id = record.entry_id;

    with_record(world, player, play_id, |record| {
        record.battle.start_timer = None;
        record.battle();
    });
    if let Some(row) = entry(world, entry_id) {
        raise_on_notify_groups(world, &row, EventType::MpPlayBattle, play_id);
    }
}

/// Clears the prepare state and tells the world.
fn interrupt(world: &mut World, player: Entity, play_id: u32, row: &MpPlayGroupRow) {
    let cleared = with_record(world, player, play_id, PlayRecord::clear);
    release(world, cleared);
    tell_interrupted(world, play_id, row);
}

fn tell_interrupted(world: &mut World, play_id: u32, row: &MpPlayGroupRow) {
    let notify = MpPlayPrepareInterruptNotify {
        mp_play_id: play_id,
        ..MpPlayPrepareInterruptNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);
    raise_on_notify_groups(world, row, EventType::MpPlayPrepareInterrupt, play_id);
}

/// What closing a play does past the record: an interrupt, then the leftovers go.
pub(super) fn on_closed(world: &mut World, play_id: u32, closed: ClosedMpPlay) {
    release(world, Some(closed.cleared));
    if !closed.interrupted {
        return;
    }

    if let Some(row) = entry(world, closed.entry_id) {
        tell_interrupted(world, play_id, &row);
    }
}

/// Marks the play started and joins each player's battle watchers.
fn battle_started(world: &mut World, _scene: Entity, play_id: u32) {
    let Some(player) = owner(world) else {
        return;
    };

    let held = with_record(world, player, play_id, |record| {
        record.battle.battle_started = true;
    });
    if held.is_none() {
        return;
    }

    let Some(watchers) = world.get_resource::<BattleWatchers>().copied() else {
        return;
    };

    for uid in world_uids(world) {
        (watchers.join)(world, uid, play_id);
    }
}

/// A halfway join drops and re-adds the player's battle watchers.
fn joined_halfway(world: &mut World, uid: Uid, play_id: u32) {
    if let Some(watchers) = world.get_resource::<BattleWatchers>().copied() {
        (watchers.join)(world, uid, play_id);
    }
}

/// A player leaving the world mid-battle exits the battle watchers.
fn left_halfway(world: &mut World, uid: Uid, play_id: u32) {
    if let Some(watchers) = world.get_resource::<BattleWatchers>().copied() {
        (watchers.exit)(world, uid, play_id);
    }
}

/// Feeds the crucible events, then names each title from the battle watchers they moved.
fn battle_scored(
    world: &mut World,
    _scene: Entity,
    play_id: u32,
    info: &BattleInfo,
) -> BTreeMap<Uid, BattleTitle> {
    for (uid, event) in crucible_events(info) {
        feed_uid(world, uid, &event);
    }

    let data = world.resource::<GameData>().0.clone();
    let rows = data.dungeon().mp_play_watchers_of(play_id);
    let ids: Vec<u32> = rows.iter().map(|row| row.id).collect();
    let players = world_uids(world);
    let finished: BTreeMap<Uid, _> = players
        .iter()
        .map(|&uid| (uid, finished_mp_play_watchers(world, uid, play_id)))
        .collect();
    let titles = assign_titles(&ids, &players, |uid, id| {
        finished.get(&uid).is_some_and(|done| done.contains(&id))
    });

    let title = |(uid, watcher_id)| {
        let row = rows.iter().find(|row| row.id == watcher_id).copied();
        let trigger = row.map_or(TitleTrigger::Other, title_trigger);
        let title = BattleTitle { watcher_id, trigger };
        (uid, title)
    };

    titles.into_iter().map(title).collect()
}

/// The crucible events in order: the top score, the balls, the most balls.
fn crucible_events(info: &BattleInfo) -> Vec<(Uid, WatcherEvent)> {
    let mut events = Vec::new();
    if let Some((uid, _)) = info.max_score {
        events.push((uid, WatcherEvent::CrucibleMaxScore));
    }

    for ball in &info.balls {
        let submitted = WatcherEvent::CrucibleBallSubmitted {
            element_type: ball.element.code(),
            num: ball.num,
        };
        events.push((ball.uid, submitted));
    }

    if let Some((uid, _)) = info.max_ball {
        events.push((uid, WatcherEvent::CrucibleMaxBall));
    }

    events
}

fn title_trigger(row: &MpPlayWatcherRow) -> TitleTrigger {
    match row.trigger_config.trigger {
        TypeName::Known(WatcherTriggerType::CrucibleMaxScore) => TitleTrigger::MaxScore,
        TypeName::Known(WatcherTriggerType::CrucibleMaxBall) => TitleTrigger::MaxBall,
        _ => TitleTrigger::Other,
    }
}

/// Settles the record, then exits each player's battle watchers.
fn battle_stopped(world: &mut World, _scene: Entity, end: MpPlayBattleEnd) {
    let Some(player) = owner(world) else {
        return;
    };
    let play_id = end.mp_play_id;
    let levels = world_levels(world);

    let Some(cleared) = with_record(world, player, play_id, |record| {
        record.settle(end.is_win, &levels)
    }) else {
        return;
    };

    release(world, Some(cleared));

    let record = live_or_closed(world, player, play_id);
    let owed = record.is_some_and(|record| !record.reward_remaining.is_empty());
    let play_type = record.map_or(0, |record| record.play_type);

    if owed && let Err(error) = create_reward_gadget(world, player, play_id) {
        warn!("mp play {play_id}: reward gadget not created: {error}");
    }

    let battle_world_level = world.get::<WorldLevel>(player).map_or(0, |level| level.0);
    for uid in world_uids(world) {
        let settled = settle_event(&end, play_type, battle_world_level, uid);
        feed_uid(world, uid, &settled);
    }

    #[cfg(feature = "feature-activity")]
    crucible_settled(world, &end, play_type, battle_world_level);

    cancel_own_match(world, player, play_id);
    exit_battle_watchers(world, play_id);
}

fn cancel_own_match(world: &mut World, player: Entity, play_id: u32) {
    let target = world.get::<MatchState>(player).and_then(MatchState::target);
    if target == Some(MatchTarget::MpPlay(play_id))
        && let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player)
    {
        let reason = RemoveReason::Cancelled;
        request(world, CancelMatch { uid, reason });
    }
}

fn exit_battle_watchers(world: &mut World, play_id: u32) {
    if let Some(watchers) = world.get_resource::<BattleWatchers>().copied() {
        for uid in world_uids(world) {
            (watchers.exit)(world, uid, play_id);
        }
    }
}

/// The settle event for one world player, its own element score included.
fn settle_event(
    end: &MpPlayBattleEnd,
    play_type: u32,
    battle_world_level: u32,
    uid: Uid,
) -> WatcherEvent {
    WatcherEvent::MpPlayBattleSettled {
        play_type,
        is_win: end.is_win,
        score: end.uid_scores.get(&uid).copied().unwrap_or(0),
        team_score: end.team_score,
        battle_world_level,
    }
}

/// The settle as each world player's Crucible activity hears it.
#[cfg(feature = "feature-activity")]
fn crucible_settled(
    world: &mut World,
    end: &MpPlayBattleEnd,
    play_type: u32,
    battle_world_level: u32,
) {
    use open_shen_feature_activity::activities::crucible::{CrucibleSettle, battle_settled};

    let uids = world_uids(world);
    let settle = CrucibleSettle {
        play_type,
        is_win: end.is_win,
        cost_time: end.cost_time,
        battle_world_level,
        uids: uids.clone(),
    };

    for uid in uids {
        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            battle_settled(world, player, &settle);
        }
    }
}

fn world_uids(world: &World) -> Vec<Uid> {
    let mut uids: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    uids.sort_unstable();

    uids
}

/// Each player's own world level, 0 when it cannot be read.
fn world_levels(world: &World) -> Vec<(Uid, u32)> {
    let players = world.resource::<PlayerIndex>().iter();
    players
        .map(|(uid, player)| {
            let level = world.get::<WorldLevel>(player).map_or(0, |level| level.0);
            (uid, level)
        })
        .collect()
}

/// Spawns one reward gadget at the entry's reward point.
pub(super) fn create_reward_gadget(
    world: &mut World,
    player: Entity,
    play_id: u32,
) -> Result<(), String> {
    let scene = get_or_spawn_scene(world, MAIN_WORLD_SCENE).map_err(|error| error.to_string())?;

    let record = live_or_closed(world, player, play_id).ok_or("no record")?;
    let row = entry(world, record.entry_id).ok_or("no entry for the play")?;
    let info = reward_info(record, row.resin_cost);
    let data = world.resource::<GameData>().0.clone();
    let gadget_id = data
        .item()
        .const_values
        .u32_at(MP_PLAY_CONFIG, 0)
        .ok_or("no mp play reward gadget id")?;
    let at = point(world, row.reward_group_id, row.reward_config_id).ok_or("no reward point")?;

    let stale = with_record(world, player, play_id, |record| {
        record.battle.reward_gadget.take()
    });
    if let Some(stale) = stale.flatten() {
        leave_dead_as(world, stale, DIE);
    }

    let reward = MpPlayRewardPoint { mp_play_id: play_id, info };
    let gadget = spawn_reward_gadget(world, scene, GadgetId(gadget_id), at, reward)?;
    with_record(world, player, play_id, |record| {
        record.battle.reward_gadget = Some(gadget);
    });

    Ok(())
}

/// The reward rides on the entity before the spawn, so the first appear carries it.
fn spawn_reward_gadget(
    world: &mut World,
    scene: Entity,
    gadget_id: GadgetId,
    (pos, rot): (Vec3, Vec3),
    reward: MpPlayRewardPoint,
) -> Result<Entity, String> {
    let entity = world.spawn(reward).id();
    let spawn = GadgetSpawn {
        entity: Some(entity),
        scene,
        gadget_id,
        pos,
        rot,
        born: GadgetBornType::NONE,
        state: 0,
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };

    spawn_gadget(world, spawn).map_err(|error| {
        world.despawn(entity);
        error.to_string()
    })
}

/// An mp play's reward gadget in the player's scene.
pub(in crate::seam) fn reward_gadget_at(
    world: &World,
    player: Entity,
    id: EntityId,
) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, id)
        .filter(|gadget| world.get::<MpPlayRewardPoint>(*gadget).is_some())
}

/// Checks the take on the world owner's play, then takes the reward.
pub(in crate::seam) fn take_reward(
    world: &mut World,
    player: Entity,
    gadget: Entity,
    start_only: bool,
) -> Result<(), Retcode> {
    let play_id = world
        .get::<MpPlayRewardPoint>(gadget)
        .ok_or(Retcode::FAIL)?
        .mp_play_id;
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let owner = owner(world).ok_or(Retcode::FAIL)?;
    let record = live_or_closed(world, owner, play_id).ok_or(Retcode::FAIL)?;
    let row = entry(world, record.entry_id).unwrap_or_default();
    let level = record.reward_world_levels.get(&uid).copied();
    let drop = level
        .and_then(|level| row.reward_for(level))
        .map(|reward| reward.drop_id);
    let reason = ActionReason::limited(TAKE_REASON, drop_limit_type(record.play_type));
    let resin =
        (row.resin_cost != 0).then_some(ItemCount { item: ORIGINAL_RESIN, count: row.resin_cost });
    let token = resin.map(|cost| check_cost(world, player, &Cost(vec![cost]), TAKE_REASON));
    let resin_short = token.as_ref().is_some_and(Result::is_err);
    record
        .check_take_reward(uid, drop, resin_short)
        .map_err(|code| Retcode(code.0))?;
    if start_only {
        return Ok(());
    }

    let drop = drop.ok_or(Retcode::MP_PLAY_NO_REWARD)?;
    let roll = InteractReward::Drop {
        drop,
        count: 1,
        owner_items: ItemLimit::MpPlay(reason.item_limit),
    };
    let items = crate::seam::interact::reward_items(world, player, &roll)?;
    let taken = with_record(world, owner, play_id, |record| record.take_reward(uid));
    if taken != Some(true) {
        warn!("mp play {play_id}: {uid} took a reward it was not owed");
        return Err(Retcode::FAIL);
    }

    if let Some(Ok(token)) = token {
        pay(world, token);
    }
    grant_or_drop(world, player, (gadget, uid), &items, reason)?;

    let remain =
        live_or_closed(world, owner, play_id).map(|record| reward_info(record, row.resin_cost));
    if let (Some(info), Some(mut point)) = (remain, world.get_mut::<MpPlayRewardPoint>(gadget)) {
        point.info = info;
    }

    Ok(())
}

/// The whole roll goes to the bag when it fits, else all of it drops at the gadget.
fn grant_or_drop(
    world: &mut World,
    player: Entity,
    at: (Entity, Uid),
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    if check_grant(world, player, items, reason).is_ok() {
        grant(world, player, items, reason);
    } else {
        crate::seam::interact::drop_at_gadget(world, player, at, items, reason)?;
    }
    flush_item_notifies(world, player);

    Ok(())
}

/// The gadget's reward info: the resin cost, who qualifies and who has yet to take it.
pub(super) fn reward_info(record: &PlayRecord, resin: u32) -> MpPlayRewardInfo {
    MpPlayRewardInfo {
        resin,
        qualify_uid_list: record.reward_world_levels.keys().map(|uid| uid.0).collect(),
        remain_uid_list: record.reward_remaining.iter().map(|uid| uid.0).collect(),
        ..MpPlayRewardInfo::default()
    }
}

/// Drops each play a GM clear took, with its timers and reward gadget.
pub(crate) fn clear_by_gm(world: &mut World, player: Entity) {
    for cleared in open_shen_feature_match::play::mp_battle::clear_by_gm(world, player) {
        release(world, Some(cleared));
    }
}

/// Cancels a clear's timers and takes its reward gadget away.
fn release(world: &mut World, cleared: Option<Cleared>) {
    let Some(cleared) = cleared else {
        return;
    };

    for timer in cleared.timers {
        cancel(world, timer);
    }
    if let Some(gadget) = cleared.reward_gadget {
        leave_dead_as(world, gadget, DIE);
    }
}

/// Raises the event on each notify group, loading it if needed.
fn raise_on_notify_groups(world: &mut World, row: &MpPlayGroupRow, kind: EventType, play_id: u32) {
    let Some(scene) = scene_entity(world, MAIN_WORLD_SCENE) else {
        warn!("mp play {play_id}: no main world scene for {kind:?}");
        return;
    };
    let evt = ScriptEvent { param1: play_id.into(), ..ScriptEvent::default() };

    for group_id in row.notify_groups() {
        if let Some(group) = find_or_load_group(world, scene, group_id) {
            let event = GroupEvent::new(kind, GroupTarget::Group(group), evt.clone());
            raise_now(world, event);
        }
    }
}

/// Whether the current avatar is on the main world scene, inside `radius`.
fn in_battle_area(world: &World, player: Entity, row: &MpPlayGroupRow, radius: f32) -> bool {
    let Some(center) = row.center() else {
        return false;
    };
    let main = scene_entity(world, MAIN_WORLD_SCENE);
    let here = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| Some(presence.scene) == main);
    let avatar = current_avatar(world, player).filter(|_| here);
    let pos = avatar.and_then(|avatar| world.get::<Transform>(avatar));

    pos.is_some_and(|pos| radius > pos.pos.distance(center))
}

fn born_point(world: &mut World, row: &MpPlayGroupRow) -> Option<(Vec3, Vec3)> {
    point(world, row.born_group_id, row.born_config_id)
}

/// A point of the group's script, found by group id alone.
fn point(world: &mut World, group: GroupId, config: ConfigId) -> Option<(Vec3, Vec3)> {
    let script = block_group_script(world, group)?;
    let point = script
        .points
        .iter()
        .find(|point| point.config_id == config)?;

    Some((point.pos, point.rot))
}

fn jump_to(world: &mut World, uid: Uid, player: Entity, pos: Vec3, rot: Vec3) {
    let dest = TransferDest::Pos { scene_id: MAIN_WORLD_SCENE, pos, rot: Some(rot) };
    if let Err(retcode) = begin_transfer(world, player, dest, TransferReason::MpPlay) {
        warn!("{uid} not jumped to the mp play's born point: {retcode:?}");
    }
}

fn owner(world: &World) -> Option<Entity> {
    let uid = world.resource::<WorldOwner>().uid;
    world.resource::<PlayerIndex>().get(uid)
}

fn live_record(world: &World, player: Entity, play_id: u32) -> Option<&PlayRecord> {
    live_or_closed(world, player, play_id).filter(|record| !record.closed)
}

fn live_or_closed(world: &World, player: Entity, play_id: u32) -> Option<&PlayRecord> {
    world.get::<PlayRecords>(player)?.mp_plays.get(&play_id)
}

fn with_record<T>(
    world: &mut World,
    player: Entity,
    play_id: u32,
    change: impl FnOnce(&mut PlayRecord) -> T,
) -> Option<T> {
    let mut records = world.get_mut::<PlayRecords>(player)?;
    records.mp_plays.get_mut(&play_id).map(change)
}

fn now_s(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now().as_secs();
    u32::try_from(now).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::Packet;
    use open_shen_proto::game::{scene_entity_info, scene_gadget_info};
    use open_shen_world_group::api::find_group;
    use open_shen_world_group::event::GroupEventHooks;
    use open_shen_world_scene::aoi::{PlayerView, SceneSight, ViewState};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, HOST};
    use crate::preset::vision_table;
    use crate::seam::play::mp;
    use crate::seam::play::mp::tests::{GROUP, PLAY};

    /// The fixture's plain gadget.
    const PLAIN_GADGET: GadgetId = GadgetId(70_220_001);

    #[test]
    fn the_crucible_events_run_top_score_then_balls_then_most_balls() {
        use open_shen_types::ElementType;
        use open_shen_world_gadget::play::SubmittedBalls;

        let guest = Uid(HOST.0 + 1);
        let ball = |uid, element, num| SubmittedBalls { uid, element, num };
        let info = BattleInfo {
            max_score: Some((guest, 90)),
            balls: vec![
                ball(HOST, ElementType::Fire, 2),
                ball(guest, ElementType::Rock, 5),
            ],
            max_ball: Some((guest, 5)),
            ..BattleInfo::default()
        };

        let events = crucible_events(&info);

        let submitted =
            |element_type, num| WatcherEvent::CrucibleBallSubmitted { element_type, num };
        let expected = [
            (guest, WatcherEvent::CrucibleMaxScore),
            (HOST, submitted(1, 2)),
            (guest, submitted(8, 5)),
            (guest, WatcherEvent::CrucibleMaxBall),
        ];
        assert_eq!(events, expected);
        assert!(crucible_events(&BattleInfo::default()).is_empty());
    }

    #[test]
    fn a_settle_event_carries_the_players_own_score_and_the_teams() {
        let guest = Uid(HOST.0 + 1);
        let end = MpPlayBattleEnd {
            mp_play_id: 1,
            is_win: true,
            cost_time: 240,
            team_score: 660,
            uid_scores: BTreeMap::from([(HOST, 1_200)]),
        };

        let settled = |score| WatcherEvent::MpPlayBattleSettled {
            play_type: 1,
            is_win: true,
            score,
            team_score: 660,
            battle_world_level: 8,
        };

        assert_eq!(settle_event(&end, 1, 8, HOST), settled(1_200));
        assert_eq!(settle_event(&end, 1, 8, guest), settled(0));
    }

    #[test]
    fn only_the_top_score_and_most_balls_watchers_show_a_value() {
        let row = |trigger| MpPlayWatcherRow {
            trigger_config: open_shen_resources::TriggerConfig {
                trigger: TypeName::Known(trigger),
                ..Default::default()
            },
            ..MpPlayWatcherRow::default()
        };

        let max_score = title_trigger(&row(WatcherTriggerType::CrucibleMaxScore));
        let max_ball = title_trigger(&row(WatcherTriggerType::CrucibleMaxBall));
        let submit = title_trigger(&row(WatcherTriggerType::CrucibleSubmitBall));

        assert_eq!(max_score, TitleTrigger::MaxScore);
        assert_eq!(max_ball, TitleTrigger::MaxBall);
        assert_eq!(submit, TitleTrigger::Other);
    }

    #[derive(Resource, Default)]
    struct Prepared(Vec<GroupId>);

    fn hear_prepare(world: &mut World, group: GroupId, event: &GroupEvent) {
        if event.kind == EventType::MpPlayPrepare {
            world.resource_mut::<Prepared>().0.push(group);
        }
    }

    #[test]
    fn a_notify_loads_a_registered_group_but_not_an_unregistered_dynamic_one() {
        let (mut world, host, _) = mp::tests::world();
        world.init_resource::<Prepared>();
        world.resource_mut::<GroupEventHooks>().0.push(hear_prepare);
        let scene = get_or_spawn_scene(&mut world, MAIN_WORLD_SCENE).unwrap();
        mp::open(&mut world, host, PLAY).unwrap();
        let loaded_before = find_group(&world, scene, GROUP).is_some();
        let row = entry(&world, 1).unwrap();

        raise_on_notify_groups(&mut world, &row, EventType::MpPlayPrepare, PLAY);

        assert!(!loaded_before);
        assert_eq!(world.resource::<Prepared>().0, [GROUP]);
    }

    fn appeared_gadgets(sent: Vec<(Recipient, Packet)>) -> Vec<Option<scene_gadget_info::Content>> {
        sent.into_iter()
            .filter_map(|(_, packet)| match packet {
                Packet::SceneEntityAppearNotify(notify) => Some(notify.entity_list),
                _ => None,
            })
            .flatten()
            .filter_map(|info| match info.entity {
                Some(scene_entity_info::Entity::Gadget(gadget)) => Some(gadget.content),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_reward_gadgets_first_appear_carries_its_reward() {
        let registry = Arc::new(crate::GameBuilder::stock().assemble().unwrap().registry);
        let mut world = testing::world(&registry, HOST);
        world.insert_resource(vision_table(None).unwrap());
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let scene = world.get::<ScenePresence>(player).unwrap().scene;
        let eye = world
            .get::<SceneSight>(scene)
            .unwrap()
            .eye(player, Vec3::default());
        let view = PlayerView {
            scene: Some(scene),
            state: ViewState::Active,
            eye: Some(eye),
            ..PlayerView::default()
        };

        world.entity_mut(player).insert(view);
        let info = MpPlayRewardInfo {
            resin: 20,
            qualify_uid_list: vec![HOST.0],
            remain_uid_list: vec![HOST.0],
            ..MpPlayRewardInfo::default()
        };

        let reward = MpPlayRewardPoint { mp_play_id: 1, info: info.clone() };
        testing::sent(&mut world);

        let at = (Vec3::default(), Vec3::default());
        spawn_reward_gadget(&mut world, scene, PLAIN_GADGET, at, reward).unwrap();

        let expected = Some(scene_gadget_info::Content::MpPlayReward(info));
        assert_eq!(appeared_gadgets(testing::sent(&mut world)), [expected]);
    }
}
