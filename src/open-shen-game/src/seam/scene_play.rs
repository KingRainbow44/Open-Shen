//! Official `PlayerScenePlayComp` over world-play's battles: its groups, battles and GM commands.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::play::{
    PlayKind, PlayPhase, PlayRecord, PlayRecords, notify_scene_plays, on_play_closed,
    on_play_opened,
};
use open_shen_feature_match::scene_play::EnableDirectBattle;
use open_shen_lua::ScriptEvent;
use open_shen_resources::MpPlayGroupRow;
use open_shen_types::{GroupId, SceneId, Uid};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::dynamic::{Unload, register_dynamic_group, unregister_dynamic_group};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::find_or_load_group;
use open_shen_world_play::ScenePlayBattleToggled;
use open_shen_world_play::scene_play::{
    self, BattleEnd, BattleKind, BattleState, ScenePlayBattles, ScenePlayRef,
};
use open_shen_world_scene::scene::scene_entity;
use tracing::warn;

use super::quest_exec::own_world;
use crate::login::{LoginInfo, LoginKind};

/// Official `getMainWorldScene`: every scene play loads and battles there.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

/// Official GM `SCENEPLAY BATTLE`'s operations 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GmBattle {
    Direct,
    Lose,
    Win,
    Progress(u32),
}

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(enable_direct);
    r.on_event(battle_toggled);
    r.on_player(PlayerPhase::Login, reload_groups);
    r.on_player(PlayerPhase::Leaving, interrupt_owned);
}

/// The owner and play of every enabled battle, for `MatchFacts`; only main world scenes hold any.
pub(super) fn enabled_battles(world: &World) -> Vec<(Uid, u32)> {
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

/// Official `onMatchSucc`: an open play of the host with no battle yet gets its match battle.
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

/// Official `onInviteFlowEnd` of a skipped match; `enableBattle` needs the play open.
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
    super::refresh_facts(world);
}

/// Official `BaseScenePlay::onLogin`, which skips a relogin and a disabled play.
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

/// Official `BaseScenePlay::onLogout`; the settle drains after the extract, missing the leaver.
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

/// Official GM `SCENEPLAY CREATE`, `ACTIVATE` and `OPEN` in one; the list is resent for the GM.
pub(crate) fn open_by_gm(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = own_player(world, player)?;
    let play_type = world
        .resource::<GameData>()
        .0
        .dungeon()
        .mp_play_matches
        .get(play_id)
        .map(|row| row.play_type)
        .ok_or_else(|| format!("no mp play match row for scene play {play_id}"))?;
    let entry = entry_of(world, play_id).ok_or_else(|| format!("no entry for {play_id}"))?;
    if live_play(world, player, play_id).is_some() {
        return Err(format!("scene play {play_id} is already activated"));
    }
    let scene = scene_entity(world, MAIN_WORLD_SCENE).ok_or("no main world scene")?;

    let record = PlayRecord {
        entry_id: entry.entry_id,
        play_type,
        phase: PlayPhase::Open.code(),
        ..PlayRecord::default()
    };
    on_play_opened(world, player, PlayKind::ScenePlay, play_id, record);
    load(world, uid, &entry.activate_group_list, entry.revise_id);
    load(world, uid, &entry.group_list, entry.revise_id);

    let evt = ScriptEvent {
        param1: play_type.into(),
        param2: play_id.into(),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    for &group_id in &entry.activate_group_list {
        if let Some(group) = find_or_load_group(world, scene, group_id) {
            let event = GroupEvent::new(
                EventType::SceneMpPlayOpen,
                GroupTarget::Group(group),
                evt.clone(),
            );
            raise_now(world, event);
        }
    }

    notify_scene_plays(world, player);
    Ok(())
}

/// Official GM `SCENEPLAY CLOSE`: the battle interrupted, then its groups unloaded.
pub(crate) fn close_by_gm(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = own_player(world, player)?;
    let Some(play) = live_play(world, player, play_id) else {
        return Err(format!("scene play {play_id} is not activated"));
    };
    let entry_id = play.entry_id;
    let entry = entry(world, entry_id).ok_or_else(|| format!("no entry {entry_id}"))?;
    let open = open_play(world, player, play_id).is_some();

    if let Some(scene) = scene_entity(world, MAIN_WORLD_SCENE) {
        let _ = scene_play::interrupt(world, scene, play.play_id);
    }
    unload(world, uid, &entry.activate_group_list);
    if open {
        unload(world, uid, &entry.group_list);
    }
    on_play_closed(world, player, PlayKind::ScenePlay, play_id);

    notify_scene_plays(world, player);
    Ok(())
}

/// Official GM `SCENEPLAY BATTLE`: past the play being live, only the direct enable needs it open.
pub(crate) fn battle_by_gm(
    world: &mut World,
    player: Entity,
    play_id: u32,
    op: GmBattle,
) -> Result<(), String> {
    own_player(world, player)?;
    let play = live_play(world, player, play_id)
        .ok_or_else(|| format!("scene play {play_id} is not activated"))?;
    if op == GmBattle::Direct && open_play(world, player, play_id).is_none() {
        return Err(format!("scene play {play_id} is not open"));
    }
    let scene = scene_entity(world, MAIN_WORLD_SCENE).ok_or("no main world scene")?;

    let done = match op {
        GmBattle::Direct => scene_play::enable(world, scene, play, BattleKind::Direct),
        GmBattle::Lose => scene_play::stop(world, scene, play_id, BattleEnd::Lose),
        GmBattle::Win => scene_play::stop(world, scene, play_id, BattleEnd::Win),
        GmBattle::Progress(add) => scene_play::add_progress(world, scene, play_id, add),
    };
    done.map_err(|error| error.to_string())
}

/// Official `isScenePlayOpen`.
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
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    if !own_world(world, uid) {
        return Err("only in your own world".to_owned());
    }

    Ok(uid)
}

/// Official `findMpPlayGroupExcelConfig` on the record's `entry_id`.
pub(super) fn entry(world: &World, entry_id: u32) -> Option<MpPlayGroupRow> {
    let data = &world.resource::<GameData>().0;

    data.dungeon().mp_play_groups.get(entry_id).cloned()
}

/// Official `randomOneMpConfigId`: each 7.2 play has a single entry, so the first.
pub(super) fn entry_of(world: &World, play_id: u32) -> Option<MpPlayGroupRow> {
    let data = &world.resource::<GameData>().0;

    data.dungeon().mp_play_entry(play_id).cloned()
}

/// Official `loadDynamicGroups` on the main world scene.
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
