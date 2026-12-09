//! Scene plays over world-play's battles: their groups, battles and GM commands.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::play::mp::{
    ScenePlayChange, ScenePlayOpened, ScenePlayReads, ToggleScenePlay,
};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::record::Activities;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::{ActivityCalendar, ActivityId, ActivityScheduleId};
use open_shen_feature_match::play::scene::EnableDirectBattle;
use open_shen_feature_match::play::{
    PlayKind, PlayPhase, PlayRecord, PlayRecords, notify_scene_plays, on_play_closed,
    on_play_opened,
};
use open_shen_lua::ScriptEvent;
use open_shen_player_core::item::{
    ActionReason, clip_to_stacks, flush_item_notifies, grant_with_stack_limit,
};
use open_shen_proto::game::{
    ActionReasonType, ScenePlayBattleInterruptNotify, ScenePlayBattleResultNotify,
    ScenePlayOutofRegionNotify,
};
use open_shen_resources::MpPlayGroupRow;
use open_shen_types::{DropId, GroupId, ItemCount, ItemLimitType, SceneId, Uid};
use open_shen_world_gadget::interact::{InteractReward, ItemLimit};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::dynamic::{
    Unload, register_dynamic_group, unregister_dynamic_group,
};
use open_shen_world_play::scene_play::{
    self, BattleEnd, BattleKind, BattleRewards, BattleState, ScenePlayBattles, ScenePlayRef,
};
use open_shen_world_play::{PlayError, ScenePlayBattleToggled};
use open_shen_world_scene::events::SceneInitFinished;
use open_shen_world_scene::scene::scene_entity;
use tracing::{debug, warn};

use crate::login::{LoginInfo, LoginKind};
use crate::seam::quest::exec::own_world;

/// Every scene play loads and battles in the main world scene.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);
/// Refusals here are full sentences, since the GM commands reply with them as they are.
pub(super) const NOT_A_PLAYER: &str = "The target is not a player.";

/// The GM `SCENEPLAY BATTLE` operations 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GmBattle {
    Direct,
    Lose,
    Win,
    Progress(u32),
}

/// Whether an open told its activate groups now or waits for the main world scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenEvent {
    Raised,
    Deferred,
}

/// Opens whose `EVENT_SCENE_MP_PLAY_OPEN` waits for the main world scene to come up.
#[derive(Component, Default)]
struct DeferredOpens(BTreeSet<u32>);

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let rewards = BattleRewards { grant: grant_direct_reward };
        world.insert_resource(rewards);
    });

    r.on_intent(enable_direct);
    r.on_notify(out_of_region);
    r.on_event(battle_toggled);
    r.on_event(raise_deferred_opens);
    r.on_player(PlayerPhase::Login, reload_groups);
    r.on_player(PlayerPhase::Leaving, interrupt_owned);
}

#[cfg(feature = "feature-activity")]
pub(in crate::seam) fn register_activity(r: &mut Registrar) {
    r.on_intent(toggle_by_activity);
    r.init_world(|world, _| world.insert_resource(ScenePlayReads { activated: is_activated }));
}

/// Whether the player's own records hold the play activated, in any world.
#[cfg(feature = "feature-activity")]
fn is_activated(world: &World, player: Entity, play_id: u32) -> bool {
    activated_play(world, player, play_id).is_some()
}

/// Handles a player leaving a play's region.
///
/// The owner's open mp play comes first, else its scene play.
fn out_of_region(world: &mut World, ctx: &HandlerCtx, notify: ScenePlayOutofRegionNotify) {
    let play_id = notify.play_id;
    let owner = world.resource::<WorldOwner>().uid;
    let Some(owner) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    let mp_play_open = world
        .get::<PlayRecords>(owner)
        .and_then(|records| records.mp_plays.get(&play_id))
        .is_some_and(|record| !record.closed);
    if mp_play_open {
        debug!("mp play {play_id}: the out of region pull back is not built");
        return;
    }

    let scene = scene_entity(world, MAIN_WORLD_SCENE);
    let running = scene
        .and_then(|scene| scene_play::battle(world, scene, play_id))
        .is_some_and(|held| held.state.is_running());
    if !running {
        end_stale_battle(world, ctx.uid, play_id);
        return;
    }

    if open_play(world, owner, play_id).is_none() {
        return;
    }

    let Some(scene) = scene else {
        return;
    };

    if let Err(error) = scene_play::force_back_to_born(world, scene, play_id, ctx.player) {
        debug!("scene play {play_id}: {} not pulled back: {error}", ctx.uid);
    }
}

/// Ends a battle the server lost, which a 7.2 client keeps after a restart or relog.
fn end_stale_battle(world: &mut World, uid: Uid, play_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(play_type) = data
        .dungeon()
        .mp_play_matches
        .get(play_id)
        .map(|row| row.play_type)
    else {
        return;
    };

    debug!("scene play {play_id}: {uid} reports leaving a battle not running, ending it");

    let interrupt = ScenePlayBattleInterruptNotify {
        play_id,
        play_type,
        interrupt_state: BattleState::Start.code(),
        ..ScenePlayBattleInterruptNotify::default()
    };

    send(world, Recipient::Player(uid), interrupt);
    let result = ScenePlayBattleResultNotify {
        play_id,
        play_type,
        ..ScenePlayBattleResultNotify::default()
    };

    send(world, Recipient::Player(uid), result);
}

/// Rolls the reward and grants it under the stack limit, listing the lines it cut.
fn grant_direct_reward(
    world: &mut World,
    uid: Uid,
    play_id: u32,
    drop: DropId,
) -> Option<Vec<ItemCount>> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let reason = ActionReason::limited(
        ActionReasonType::MP_PLAY_TAKE_REWARD,
        reward_limit(world, play_id),
    );
    let roll = InteractReward::Drop {
        drop,
        count: 1,
        owner_items: ItemLimit::MpPlay(reason.item_limit),
    };

    let items = crate::seam::interact::reward_items(world, player, &roll).ok()?;
    let (clipped, _) = clip_to_stacks(world, player, &items);

    // A good roll is always granted, so every roll names its player.
    grant_with_stack_limit(world, player, &items, reason);
    flush_item_notifies(world, player);

    Some(clipped)
}

/// The drop limit of the source schedule's activity.
#[cfg(feature = "feature-activity")]
fn reward_limit(world: &World, play_id: u32) -> ItemLimitType {
    let owner = world.resource::<WorldOwner>().uid;
    let schedule = world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|player| world.get::<PlayRecords>(player))
        .and_then(|records| records.scene_plays.get(&play_id))
        .map_or(0, |record| record.source_schedule);
    let activity = world
        .get_resource::<ActivityCalendar>()
        .and_then(|calendar| calendar.schedule(ActivityScheduleId(schedule)))
        .map(|entry| entry.activity_id.0);
    let Some(tables) = world.resource::<GameData>().0.try_activity() else {
        return ItemLimitType::NONE;
    };

    activity
        .and_then(|activity| tables.activities.get(activity))
        .map_or(ItemLimitType::NONE, |row| {
            tables.item_limits.drop_limit(&row.activity_type)
        })
}

/// Without activities no play has a source schedule.
#[cfg(not(feature = "feature-activity"))]
fn reward_limit(_: &World, _: u32) -> ItemLimitType {
    ItemLimitType::NONE
}

/// Applies an activity exec's scene mp play change, only logging a refusal.
#[cfg(feature = "feature-activity")]
fn toggle_by_activity(world: &mut World, intent: ToggleScenePlay) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let done = match intent.change {
        ScenePlayChange::Activate => activate(world, player, intent.play_id),
        ScenePlayChange::Open => open(world, player, intent.play_id),
        ScenePlayChange::Close => close(world, player, intent.play_id),
    };

    if let Err(error) = done {
        warn!("{intent:?} refused: {error}");
        return;
    }

    if intent.change == ScenePlayChange::Activate {
        record_source(world, player, intent.play_id, intent.activity_id);
    }

    if intent.change == ScenePlayChange::Open {
        let opened = ScenePlayOpened {
            uid: intent.uid,
            activity_id: intent.activity_id,
            play_id: intent.play_id,
        };
        emit(world, opened);
    }
}

/// Sets the play's source to the activity's schedule.
#[cfg(feature = "feature-activity")]
fn record_source(world: &mut World, player: Entity, play_id: u32, activity_id: u32) {
    let schedule = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(ActivityId(activity_id)))
        .map_or(0, |record| record.schedule_id.0);

    if let Some(mut records) = world.get_mut::<PlayRecords>(player)
        && let Some(record) = records.scene_plays.get_mut(&play_id)
    {
        record.source_schedule = schedule;
    }
}

/// Creates the scene play and activates it.
///
/// A play not closed refuses it.
pub(crate) fn activate(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = world.get::<PlayerUid>(player).ok_or(NOT_A_PLAYER)?.0;
    if live_play(world, player, play_id).is_some() {
        return Err(format!("Scene play {play_id} is already activated."));
    }

    let play_type = world
        .resource::<GameData>()
        .0
        .dungeon()
        .mp_play_matches
        .get(play_id)
        .map(|row| row.play_type)
        .ok_or_else(|| format!("No scene play has the id {play_id}."))?;
    let entry = entry_of(world, play_id)
        .ok_or_else(|| format!("Scene play {play_id} has no group list in the pack."))?;

    let record = PlayRecord {
        entry_id: entry.entry_id,
        play_type,
        phase: PlayPhase::Activated.code(),
        ..PlayRecord::default()
    };

    on_play_opened(world, player, PlayKind::ScenePlay, play_id, record);
    if own_world(world, uid) {
        load(world, uid, &entry.activate_group_list, entry.revise_id);
    }

    notify_scene_plays(world, player);

    Ok(())
}

/// Opens an activated play, telling its activate groups.
///
/// No other play opens.
pub(crate) fn open(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = world.get::<PlayerUid>(player).ok_or(NOT_A_PLAYER)?.0;
    let play = activated_play(world, player, play_id)
        .ok_or_else(|| format!("Scene play {play_id} is not activated."))?;
    let entry_id = play.entry_id;
    let entry = entry(world, entry_id)
        .ok_or_else(|| format!("Scene play entry {entry_id} is not in the pack."))?;

    if let Some(mut records) = world.get_mut::<PlayRecords>(player)
        && let Some(record) = records.scene_plays.get_mut(&play_id)
    {
        record.phase = PlayPhase::Open.code();
    }

    if own_world(world, uid) {
        load(world, uid, &entry.group_list, entry.revise_id);
        match scene_entity(world, MAIN_WORLD_SCENE) {
            Some(scene) => raise_open(world, scene, uid, play, &entry.activate_group_list),
            None => defer_open(world, player, play_id),
        }
    }

    notify_scene_plays(world, player);

    Ok(())
}

/// Interrupts the play's battle, then unloads the groups of its phase.
pub(crate) fn close(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = world.get::<PlayerUid>(player).ok_or(NOT_A_PLAYER)?.0;
    let Some(play) = live_play(world, player, play_id) else {
        return Err(format!("Scene play {play_id} is not activated."));
    };

    let entry_id = play.entry_id;
    let entry = entry(world, entry_id)
        .ok_or_else(|| format!("Scene play entry {entry_id} is not in the pack."))?;
    let open = open_play(world, player, play_id).is_some();

    if own_world(world, uid) {
        if let Some(scene) = scene_entity(world, MAIN_WORLD_SCENE) {
            let _ = scene_play::interrupt(world, scene, play_id);
        }

        unload(world, uid, &entry.activate_group_list);
        if open {
            unload(world, uid, &entry.group_list);
        }
    }

    on_play_closed(world, player, PlayKind::ScenePlay, play_id);

    notify_scene_plays(world, player);

    Ok(())
}

/// Tells the open event to the activate groups on the main world scene.
fn raise_open(
    world: &mut World,
    scene: Entity,
    uid: Uid,
    play: ScenePlayRef,
    activate_groups: &[GroupId],
) {
    let evt = ScriptEvent {
        param1: play.play_type.into(),
        param2: play.play_id.into(),
        uid: Some(uid),
        ..ScriptEvent::default()
    };

    for &group_id in activate_groups {
        if let Some(group) = find_or_load_group(world, scene, group_id) {
            let event = GroupEvent::new(
                EventType::SceneMpPlayOpen,
                GroupTarget::Group(group),
                evt.clone(),
            );
            raise_now(world, event);
        }
    }
}

fn defer_open(world: &mut World, player: Entity, play_id: u32) {
    let mut player = world.entity_mut(player);
    if let Some(mut deferred) = player.get_mut::<DeferredOpens>() {
        deferred.0.insert(play_id);
    } else {
        player.insert(DeferredOpens(BTreeSet::from([play_id])));
    }
}

/// The owner's deferred opens told once the main world scene is up, a play closed since skipped.
fn raise_deferred_opens(world: &mut World, event: &SceneInitFinished) {
    if event.scene_id != MAIN_WORLD_SCENE || !own_world(world, event.uid) {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let Some(scene) = scene_entity(world, MAIN_WORLD_SCENE) else {
        return;
    };

    let Some(deferred) = world.entity_mut(player).take::<DeferredOpens>() else {
        return;
    };

    for play_id in deferred.0 {
        let Some(play) = open_play(world, player, play_id) else {
            continue;
        };
        if let Some(entry) = entry(world, play.entry_id) {
            raise_open(world, scene, event.uid, play, &entry.activate_group_list);
        }
    }
}

/// The owner and play of every enabled battle, for `MatchFacts`.
///
/// Only main world scenes hold any.
pub(in crate::seam) fn enabled_battles(world: &World) -> Vec<(Uid, u32)> {
    let Some(mut scenes) = world.try_query::<&ScenePlayBattles>() else {
        return Vec::new();
    };
    let enabled = scenes
        .iter(world)
        .flat_map(|battles| battles.0.iter())
        .filter(|(_, battle)| battle.state != BattleState::None);

    enabled
        .map(|(&play_id, battle)| (battle.owner, play_id))
        .collect()
}

/// Gives an open play of the host with no battle yet its match battle.
pub(super) fn on_match_succ(world: &mut World, host: Uid, play_id: u32) {
    let Some(player) = world.resource::<PlayerIndex>().get(host) else {
        return;
    };

    if !own_world(world, host) {
        warn!("scene play {play_id}: {host} is not in its own world, no match battle");
        return;
    }

    let Some(play) = open_play(world, player, play_id) else {
        warn!("scene play {play_id} of {host} is not open, no match battle");
        return;
    };

    if is_enabled(world, host, play_id) {
        return;
    }

    enable(world, play, BattleKind::Match);
}

/// Enables a direct battle for a skipped match.
///
/// The play has to be open.
fn enable_direct(world: &mut World, intent: EnableDirectBattle) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.owner) else {
        return;
    };

    if !own_world(world, intent.owner) {
        warn!("{intent:?}: the owner is not in its own world");
        return;
    }

    let Some(play) = open_play(world, player, intent.play_id) else {
        warn!("{intent:?}: the owner holds no such open scene play");
        return;
    };

    enable(world, play, BattleKind::Direct);
}

fn enable(world: &mut World, play: ScenePlayRef, kind: BattleKind) {
    let Some(scene) = scene_entity(world, MAIN_WORLD_SCENE) else {
        warn!(
            "scene play {}: no main world scene to battle in",
            play.play_id
        );
        return;
    };

    if let Err(error) = scene_play::enable(world, scene, play, kind) {
        warn!(
            "scene play {}: {kind:?} battle refused: {error}",
            play.play_id
        );
    }
}

fn battle_toggled(world: &mut World, _: &ScenePlayBattleToggled) {
    crate::seam::refresh_facts(world);
}

/// Reloads the groups of live plays on login.
///
/// A relogin and a disabled play are skipped.
fn reload_groups(world: &mut World, player: Entity) {
    let relogin = world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.kind == LoginKind::Relogin);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    if relogin || !own_world(world, uid) {
        return;
    }

    let live: Vec<(u32, u32)> = world
        .get::<PlayRecords>(player)
        .into_iter()
        .flat_map(|records| records.scene_plays.values())
        .filter(|record| !record.closed)
        .map(|record| (record.entry_id, record.phase))
        .collect();
    for (entry_id, phase) in live {
        let Some(entry) = entry(world, entry_id).filter(|entry| !entry.is_disabled) else {
            continue;
        };

        if phase == PlayPhase::Activated.code() || phase == PlayPhase::Open.code() {
            load(world, uid, &entry.activate_group_list, entry.revise_id);
        }

        if phase == PlayPhase::Open.code() {
            load(world, uid, &entry.group_list, entry.revise_id);
        }
    }
}

/// Interrupts the leaver's battles on logout.
///
/// The settle drains after the extract, so it would miss the leaver.
fn interrupt_owned(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let Some(scene) = scene_entity(world, MAIN_WORLD_SCENE) else {
        return;
    };

    let owned: Vec<u32> = enabled_battles(world)
        .into_iter()
        .filter(|&(owner, _)| owner == uid)
        .map(|(_, play_id)| play_id)
        .collect();

    for play_id in owned {
        let _ = scene_play::interrupt(world, scene, play_id);
    }
}

/// GM `SCENEPLAY CREATE`, `ACTIVATE` and `OPEN` in one.
pub(crate) fn open_by_gm(
    world: &mut World,
    player: Entity,
    play_id: u32,
) -> Result<OpenEvent, String> {
    own_player(world, player)?;
    activate(world, player, play_id)?;
    open(world, player, play_id)?;

    match scene_entity(world, MAIN_WORLD_SCENE) {
        Some(_) => Ok(OpenEvent::Raised),
        None => Ok(OpenEvent::Deferred),
    }
}

/// GM `SCENEPLAY CLOSE`.
pub(crate) fn close_by_gm(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    own_player(world, player)?;

    close(world, player, play_id)
}

/// GM `SCENEPLAY BATTLE`: past the play being live, only the direct enable needs it open.
pub(crate) fn battle_by_gm(
    world: &mut World,
    player: Entity,
    play_id: u32,
    op: GmBattle,
) -> Result<(), String> {
    own_player(world, player)?;
    let play = live_play(world, player, play_id)
        .ok_or_else(|| format!("Scene play {play_id} is not activated."))?;
    if op == GmBattle::Direct && open_play(world, player, play_id).is_none() {
        return Err(format!("Scene play {play_id} is not open."));
    }

    let scene =
        scene_entity(world, MAIN_WORLD_SCENE).ok_or("The main world scene is not loaded.")?;
    let running =
        scene_play::battle(world, scene, play_id).is_some_and(|held| held.state.is_running());
    if matches!(op, GmBattle::Lose | GmBattle::Win) && !running {
        return Err(format!("Scene play {play_id} has no running battle."));
    }

    let done = match op {
        GmBattle::Direct => scene_play::enable(world, scene, play, BattleKind::Direct),
        GmBattle::Lose => scene_play::stop(world, scene, play_id, BattleEnd::Lose),
        GmBattle::Win => scene_play::stop(world, scene, play_id, BattleEnd::Win),
        GmBattle::Progress(add) => scene_play::add_progress(world, scene, play_id, add),
    };

    done.map_err(|error| battle_refused(&error))
}

fn battle_refused(error: &PlayError) -> String {
    match error {
        PlayError::NoScenePlayBattle(play_id) => format!("Scene play {play_id} has no battle."),
        PlayError::ScenePlayBattleState(play_id) => {
            format!("The battle of scene play {play_id} cannot take that step now.")
        }
        PlayError::UnknownScenePlayEntry(entry) => {
            format!("Scene play entry {entry} is not in the pack.")
        }
        other => other.to_string(),
    }
}

/// A play created, not closed, and open.
fn open_play(world: &World, player: Entity, play_id: u32) -> Option<ScenePlayRef> {
    let record = world
        .get::<PlayRecords>(player)?
        .scene_plays
        .get(&play_id)?;
    let open = !record.closed && record.phase == PlayPhase::Open.code();

    open.then(|| play_ref(play_id, record))
}

/// A play created and not closed, whatever its phase.
fn live_play(world: &World, player: Entity, play_id: u32) -> Option<ScenePlayRef> {
    let record = world
        .get::<PlayRecords>(player)?
        .scene_plays
        .get(&play_id)?;

    (!record.closed).then(|| play_ref(play_id, record))
}

/// A play created and not closed, still waiting to open.
fn activated_play(world: &World, player: Entity, play_id: u32) -> Option<ScenePlayRef> {
    let record = world
        .get::<PlayRecords>(player)?
        .scene_plays
        .get(&play_id)?;
    let activated = !record.closed && record.phase == PlayPhase::Activated.code();

    activated.then(|| play_ref(play_id, record))
}

fn play_ref(play_id: u32, record: &PlayRecord) -> ScenePlayRef {
    ScenePlayRef {
        play_id,
        play_type: record.play_type,
        entry_id: record.entry_id,
    }
}

fn is_enabled(world: &World, owner: Uid, play_id: u32) -> bool {
    enabled_battles(world).contains(&(owner, play_id))
}

/// The GM's uid, refused outside its own world: every play and battle lives on the own world.
fn own_player(world: &World, player: Entity) -> Result<Uid, String> {
    let uid = world.get::<PlayerUid>(player).ok_or(NOT_A_PLAYER)?.0;
    if !own_world(world, uid) {
        return Err(format!(
            "Player {uid} is not in their own world, where every scene play runs."
        ));
    }

    Ok(uid)
}

/// The group row of a record's `entry_id`.
pub(super) fn entry(world: &World, entry_id: u32) -> Option<MpPlayGroupRow> {
    let data = &world.resource::<GameData>().0;

    data.dungeon().mp_play_groups.get(entry_id).cloned()
}

/// The play's entry, always the first: each 7.2 play has a single one.
pub(super) fn entry_of(world: &World, play_id: u32) -> Option<MpPlayGroupRow> {
    let data = &world.resource::<GameData>().0;

    data.dungeon().mp_play_entry(play_id).cloned()
}

/// Loads the dynamic groups on the main world scene.
pub(super) fn load(world: &mut World, uid: Uid, groups: &[GroupId], revise_id: u32) {
    for &group in groups {
        if let Err(error) = register_dynamic_group(world, uid, MAIN_WORLD_SCENE, group, revise_id) {
            warn!("scene play group {group} not loaded: {error}");
        }
    }
}

pub(super) fn unload(world: &mut World, uid: Uid, groups: &[GroupId]) {
    for &group in groups {
        unregister_dynamic_group(world, uid, MAIN_WORLD_SCENE, group, Unload::Now);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Command;
    use open_shen_types::ClientSeq;
    use open_shen_world_group::event::{GroupEvent, GroupEventHooks};
    use open_shen_world_scene::scene::get_or_spawn_scene;

    use super::*;
    use crate::seam::play::mp::tests::{
        ACTIVATE_GROUP, BARE_PLAY, GROUP, PLAY, holds, pack, world, world_with,
    };

    #[derive(Resource, Default)]
    struct OpenEvents(u32);

    fn count_open_events(world: &mut World, group: GroupId, event: &GroupEvent) {
        if group == ACTIVATE_GROUP && event.kind == EventType::SceneMpPlayOpen {
            world.resource_mut::<OpenEvents>().0 += 1;
        }
    }

    fn watch_open_events(world: &mut World) {
        world.init_resource::<OpenEvents>();
        let mut hooks = world.resource_mut::<GroupEventHooks>();
        hooks.0.push(count_open_events);
    }

    /// The phase code and the closed flag of `play_id`'s record.
    fn record(world: &World, player: Entity, play_id: u32) -> Option<(u32, bool)> {
        let record = world
            .get::<PlayRecords>(player)?
            .scene_plays
            .get(&play_id)?;

        Some((record.phase, record.closed))
    }

    fn loaded(world: &World) -> (bool, bool) {
        (holds(world, ACTIVATE_GROUP), holds(world, GROUP))
    }

    #[test]
    fn an_activate_loads_the_activate_groups_and_an_open_the_rest() {
        let (mut world, host, _) = world();

        activate(&mut world, host, PLAY).unwrap();
        let activated = (record(&world, host, PLAY), loaded(&world));
        open(&mut world, host, PLAY).unwrap();

        let activated_code = PlayPhase::Activated.code();
        assert_eq!(activated, (Some((activated_code, false)), (true, false)));
        let open_code = PlayPhase::Open.code();
        assert_eq!(record(&world, host, PLAY), Some((open_code, false)));
        assert_eq!(loaded(&world), (true, true));
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn only_a_play_still_activated_reads_as_activated() {
        let (mut world, host, guest) = world();

        let before = is_activated(&world, host, PLAY);
        activate(&mut world, host, PLAY).unwrap();
        activate(&mut world, guest, PLAY).unwrap();
        let activated = (
            is_activated(&world, host, PLAY),
            is_activated(&world, guest, PLAY),
        );
        open(&mut world, host, PLAY).unwrap();
        let opened = is_activated(&world, host, PLAY);
        close(&mut world, guest, PLAY).unwrap();

        assert_eq!((before, activated, opened), (false, (true, true), false));
        assert!(!is_activated(&world, guest, PLAY));
    }

    #[test]
    fn an_open_needs_an_activated_play_and_an_activate_no_live_one() {
        let (mut world, host, _) = world();

        let early_open = open(&mut world, host, PLAY);
        activate(&mut world, host, PLAY).unwrap();
        let second_activate = activate(&mut world, host, PLAY);
        open(&mut world, host, PLAY).unwrap();
        let second_open = open(&mut world, host, PLAY);

        assert!(early_open.is_err());
        assert!(second_activate.is_err());
        assert!(second_open.is_err());
        assert_eq!(
            record(&world, host, PLAY),
            Some((PlayPhase::Open.code(), false))
        );
    }

    #[test]
    fn a_close_unloads_the_groups_of_its_phase_and_a_second_close_is_refused() {
        let (mut world, host, _) = world();
        activate(&mut world, host, PLAY).unwrap();

        close(&mut world, host, PLAY).unwrap();
        let after_activated = loaded(&world);
        activate(&mut world, host, PLAY).unwrap();
        open(&mut world, host, PLAY).unwrap();
        close(&mut world, host, PLAY).unwrap();

        assert_eq!(after_activated, (false, false));
        assert_eq!(loaded(&world), (false, false));
        assert_eq!(
            record(&world, host, PLAY).map(|(_, closed)| closed),
            Some(true)
        );
        assert!(close(&mut world, host, PLAY).is_err());
        assert!(close(&mut world, host, BARE_PLAY).is_err());
    }

    #[test]
    fn a_guests_changes_are_recorded_but_load_no_group_into_the_host_world() {
        let (mut world, _, guest) = world();

        activate(&mut world, guest, PLAY).unwrap();
        open(&mut world, guest, PLAY).unwrap();
        let opened = loaded(&world);
        close(&mut world, guest, PLAY).unwrap();

        assert_eq!(opened, (false, false));
        assert_eq!(
            record(&world, guest, PLAY).map(|(_, closed)| closed),
            Some(true)
        );
    }

    #[test]
    fn the_gm_open_activates_and_opens_and_is_refused_for_a_guest() {
        let (mut world, host, guest) = world();

        let by_host = open_by_gm(&mut world, host, PLAY);
        let by_guest = open_by_gm(&mut world, guest, PLAY);

        assert_eq!(
            record(&world, host, PLAY),
            Some((PlayPhase::Open.code(), false))
        );
        assert_eq!(loaded(&world), (true, true));
        assert_eq!(by_host, Ok(OpenEvent::Deferred));
        assert!(by_guest.is_err());
        assert_eq!(record(&world, guest, PLAY), None);
    }

    #[test]
    fn an_open_before_the_main_world_scene_tells_its_activate_groups_once_it_is_up() {
        let (mut world, host, _) = world();
        watch_open_events(&mut world);
        activate(&mut world, host, PLAY).unwrap();

        open(&mut world, host, PLAY).unwrap();
        let before = world.resource::<OpenEvents>().0;
        get_or_spawn_scene(&mut world, MAIN_WORLD_SCENE).unwrap();
        let init = SceneInitFinished { uid: Uid(1), scene_id: MAIN_WORLD_SCENE };
        raise_deferred_opens(&mut world, &init);
        raise_deferred_opens(&mut world, &init);

        assert_eq!(before, 0);
        assert_eq!(world.resource::<OpenEvents>().0, 1);
    }

    #[test]
    fn a_deferred_open_closed_before_the_main_world_scene_tells_no_group() {
        let (mut world, host, _) = world();
        watch_open_events(&mut world);
        activate(&mut world, host, PLAY).unwrap();
        open(&mut world, host, PLAY).unwrap();

        close(&mut world, host, PLAY).unwrap();
        get_or_spawn_scene(&mut world, MAIN_WORLD_SCENE).unwrap();
        let init = SceneInitFinished { uid: Uid(1), scene_id: MAIN_WORLD_SCENE };
        raise_deferred_opens(&mut world, &init);

        assert_eq!(world.resource::<OpenEvents>().0, 0);
    }

    #[test]
    fn an_open_with_the_main_world_scene_up_tells_its_activate_groups_at_once() {
        let (mut world, host, _) = world();
        watch_open_events(&mut world);
        get_or_spawn_scene(&mut world, MAIN_WORLD_SCENE).unwrap();

        let by_gm = open_by_gm(&mut world, host, PLAY);

        assert_eq!(by_gm, Ok(OpenEvent::Raised));
        assert_eq!(world.resource::<OpenEvents>().0, 1);
    }

    #[test]
    fn a_gm_win_needs_a_running_battle_so_a_second_one_is_refused() {
        let (mut world, host, _) = world();
        get_or_spawn_scene(&mut world, MAIN_WORLD_SCENE).unwrap();
        open_by_gm(&mut world, host, PLAY).unwrap();
        battle_by_gm(&mut world, host, PLAY, GmBattle::Direct).unwrap();

        let first = battle_by_gm(&mut world, host, PLAY, GmBattle::Win);
        let second = battle_by_gm(&mut world, host, PLAY, GmBattle::Win);

        assert_eq!(first, Ok(()));
        assert!(second.is_err());
    }

    fn report_out_of_region(world: &mut World, player: Entity, play_id: u32) -> Vec<Outbound> {
        let ctx = HandlerCtx {
            uid: world.get::<PlayerUid>(player).unwrap().0,
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        world.resource_mut::<Outbox>().take();
        out_of_region(
            world,
            &ctx,
            ScenePlayOutofRegionNotify { play_id, ..Default::default() },
        );

        world.resource_mut::<Outbox>().take()
    }

    #[test]
    fn an_out_of_region_with_no_battle_running_ends_the_client_s_battle() {
        let (mut world, host, _) = world();
        get_or_spawn_scene(&mut world, MAIN_WORLD_SCENE).unwrap();
        let uid = world.get::<PlayerUid>(host).unwrap().0;

        let sent = report_out_of_region(&mut world, host, PLAY);

        let kinds: Vec<_> = sent.iter().map(|out| out.packet.kind()).collect();
        let interrupt_kind = ScenePlayBattleInterruptNotify::KIND;
        let result_kind = ScenePlayBattleResultNotify::KIND;
        assert_eq!(kinds, [interrupt_kind, result_kind]);
        assert!(sent.iter().all(|out| out.to == Recipient::Player(uid)));
        let [interrupt, result] = <[Outbound; 2]>::try_from(sent).unwrap();
        let interrupt = ScenePlayBattleInterruptNotify::try_from(interrupt.packet).unwrap();
        let start = BattleState::Start.code();
        let got = (
            interrupt.play_id,
            interrupt.play_type,
            interrupt.interrupt_state,
        );
        assert_eq!(got, (PLAY, PLAY, start));
        let result = ScenePlayBattleResultNotify::try_from(result.packet).unwrap();
        let got = (result.play_id, result.play_type, result.is_win);
        assert_eq!(got, (PLAY, PLAY, false));
    }

    #[test]
    fn an_out_of_region_during_a_running_battle_ends_nothing() {
        let (mut world, host, _) = world();
        get_or_spawn_scene(&mut world, MAIN_WORLD_SCENE).unwrap();
        open_by_gm(&mut world, host, PLAY).unwrap();
        battle_by_gm(&mut world, host, PLAY, GmBattle::Direct).unwrap();

        let sent = report_out_of_region(&mut world, host, PLAY);

        let ended = [
            ScenePlayBattleInterruptNotify::KIND,
            ScenePlayBattleResultNotify::KIND,
        ];
        assert!(sent.iter().all(|out| !ended.contains(&out.packet.kind())));
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn a_battle_reward_is_cut_to_the_stack_and_counted_under_the_source_schedule_s_limit() {
        use std::collections::HashMap;

        use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
        use open_shen_player_core::item::{ItemLimitRecords, count, grant};
        use open_shen_resources::{
            ActivityItemLimits, ActivityTables, CountRange, DropEntry, DropRow, DropTables,
            ItemLimitKey, ItemLimitRefresh, ItemLimits, ItemTables, MaterialRow, NewActivityRow,
            NewActivityType, OutputLimit, Table, TypeName,
        };

        use open_shen_types::{ItemId, ItemType, UnixMillis};

        const SOURCE: u32 = 2_015;
        const SCHEDULE: u32 = 2_015_001;
        const SOURCE_LIMIT: ItemLimitType = ItemLimitType(2_302);
        const ORE: ItemId = ItemId(101_001);
        const DROP: DropId = DropId(9_000_000);
        let activity_type = TypeName::Known(NewActivityType::Misttrial);
        let source = NewActivityRow {
            activity_id: SOURCE,
            activity_type: activity_type.clone(),
            ..NewActivityRow::default()
        };

        let ore = MaterialRow {
            id: ORE,
            item_type: ItemType::Material,
            stack_limit: 10,
            ..MaterialRow::default()
        };

        let drop = DropRow {
            id: DROP,
            entries: vec![DropEntry {
                id: ORE.0,
                count: CountRange::Fixed(5),
                weight: 10_000,
            }],
            ..DropRow::default()
        };

        let key = ItemLimitKey { item_type: ItemType::Material, index: ORE.0 };
        let capped = OutputLimit {
            refresh: ItemLimitRefresh::Persistent,
            caps: HashMap::from([(key, 100)]),
            ..OutputLimit::default()
        };

        let mut pack = pack();
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![source]).unwrap(),
            item_limits: ActivityItemLimits {
                drops: [(activity_type, SOURCE_LIMIT)].into(),
                ..ActivityItemLimits::default()
            },
            ..ActivityTables::default()
        });
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![ore]).unwrap(),
            item_limits: ItemLimits(HashMap::from([(SOURCE_LIMIT, capped)])),
            ..ItemTables::default()
        });
        pack.set_drops(DropTables {
            drops: Table::from_rows("drops", vec![drop]).unwrap(),
            ..DropTables::default()
        });

        let (mut world, host, _) = world_with(&[open_shen_feature_activity::PLUGIN], pack);
        let entry = RawActivityEntry {
            id: SCHEDULE,
            ref_id: SOURCE,
            begin: UnixMillis(0),
            end: UnixMillis(u64::MAX / 2),
            conditions: Vec::new(),
            payload: Vec::new(),
        };

        apply_calendar(&mut world, 1, [entry]);
        let uid = world.get::<PlayerUid>(host).unwrap().0;
        let by_activity = ToggleScenePlay {
            uid,
            play_id: PLAY,
            change: ScenePlayChange::Activate,
            activity_id: SOURCE,
        };

        toggle_by_activity(&mut world, by_activity);
        open_by_gm(&mut world, host, BARE_PLAY).unwrap();
        let held = [ItemCount { item: ORE, count: 8 }];
        grant(
            &mut world,
            host,
            &held,
            ActionReasonType::GADGET_INTERACT.into(),
        );

        let settled = grant_direct_reward(&mut world, uid, PLAY, DROP);

        let source = world.get::<PlayRecords>(host).unwrap().scene_plays[&PLAY].source_schedule;
        assert_eq!(source, SCHEDULE);
        assert_eq!(settled, Some(vec![ItemCount { item: ORE, count: 2 }]));
        assert_eq!(count(&world, host, ORE), 10);
        let counted = world
            .get::<ItemLimitRecords>(host)
            .and_then(|records| records.0.get(&SOURCE_LIMIT))
            .and_then(|record| record.counts.get(&key).copied());
        assert_eq!(counted, Some(2));
        assert_eq!(reward_limit(&world, BARE_PLAY), ItemLimitType::NONE);
    }
}
