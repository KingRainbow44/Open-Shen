//! Quest exec intents run against world-scene and world-group in the player's world.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_player_core::avatar::change_element;
use open_shen_player_quest::intent::{
    AreaState, ChangeAvatarElement, ChangeCurrentAvatar, ChangeLevelTag, CreatePatternGroup,
    FillCurAvatarEnergy, FlowGroupLoad, GroupUnload, InitSuite, LockGameTime, LockWeather,
    NotifyGroupLua, QuestLock, QuestLuaEvent, RefreshGroupMonster, RefreshGroupSuite,
    RefreshWorldQuestFlowSuite, RegisterDailyTaskGroups, RegisterDynamicGroup, ReloadTerrain,
    RemovePatternGroup, ReviveTeam, ScenePoint, SetClimateArea, SetDungeonWeatherArea,
    SetGadgetTalkState, SetGameTime, SetSceneTag, SetWeatherArea, TagOp, TeamRefill,
    TransferToScenePoint, UnregisterDailyTaskGroups, UnregisterDynamicGroup,
};
use open_shen_proto::game::PropChangeReason;
use open_shen_types::{EntityId, GroupId, LifeState, SceneId, SceneType, Uid};
use open_shen_world_combat::props::FightProps;
use open_shen_world_combat::{
    EnergyGain, HpReason, Life, ReviveHp, ReviveRules, add_energy, revive, set_hp_ratio,
    zero_energy,
};
use open_shen_world_gadget::gadget::state::set_talk_state;
use open_shen_world_group::api::{
    find_active_group, find_or_load_group, notify_lua, refresh_all_monsters,
};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::dynamic::{
    PatternPlace, Unload, clear_unregistered_dynamic_saves, create_pattern_group,
    find_pattern_group, register_daily_task_groups, register_dynamic_group, remove_pattern_group,
    unregister_daily_task_groups, unregister_dynamic_group,
};
use open_shen_world_group::group::{FromGroup, GroupIndex};
use open_shen_world_group::suite::{
    ChestRecords, RefreshRequest, SuiteRef, refresh, refresh_world_quest_flow_suite,
};
use open_shen_world_scene::climate::modify_climate_area;
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::ids::{LevelTagId, SceneTagId, WeatherAreaId, entity_by_id};
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::scene::tags::{self, SceneTagOp};
use open_shen_world_scene::team::{current_avatar, on_field};
use open_shen_world_scene::weather::{
    WeatherLock, close_weather_area, lock_weather, open_weather_area,
};
use open_shen_world_scene::world::WorldState;
use open_shen_world_scene::world::time::{TimeLock, force_set_game_time, lock_game_time};
use tracing::{debug, warn};

use crate::login::{LoginInfo, LoginKind};
use crate::seam::avatar::team::change_on_field_avatar;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_intent(set_scene_tag);
    r.on_intent(reload_scene_terrain);
    r.on_intent(change_level_tag);
    r.on_intent(set_weather_area);
    r.on_intent(set_dungeon_weather_area);
    r.on_intent(set_climate_area);
    r.on_intent(lock_weather_by_quest);
    r.on_intent(lock_game_time_by_quest);
    r.on_intent(set_game_time);
    r.on_intent(fill_cur_avatar_energy);
    r.on_intent(change_avatar_element);
    r.on_intent(revive_team);
    r.on_intent(transfer_to_scene_point);
    r.on_intent(change_current_avatar);
}

pub(in crate::seam) fn register_groups(r: &mut Registrar) {
    r.on_intent(refresh_group_suite);
    r.on_intent(refresh_group_monster);
    r.on_intent(notify_group_lua);
    r.on_intent(register_daily_groups);
    r.on_intent(unregister_daily_groups);
    r.on_intent(register_dynamic);
    r.on_intent(unregister_dynamic);
    r.on_intent(refresh_world_quest_flow);
    r.on_intent(create_pattern);
    r.on_intent(remove_pattern);
    r.on_intent(set_gadget_talk_state);
    r.on_player(PlayerPhase::Login, queue_dynamic_save_cleanup);
    r.on_intent(clear_dynamic_saves);
}

/// Queued behind the registrations a login's quest rollbacks pushed.
#[derive(Debug)]
pub(in crate::seam) struct ClearDynamicSaves;

impl Intent for ClearDynamicSaves {}

/// Queues the cleanup of unregistered dynamic saves after a fresh login.
///
/// A relogin skips it. Runs after player-quest's login hook.
fn queue_dynamic_save_cleanup(world: &mut World, player: Entity) {
    let relogin = world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.kind == LoginKind::Relogin);
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    if relogin || !own_world(world, uid) {
        return;
    }

    request(world, ClearDynamicSaves);
}

fn clear_dynamic_saves(world: &mut World, _: ClearDynamicSaves) {
    clear_unregistered_dynamic_saves(world);
}

/// Registers a dynamic group and refreshes its next suite, in the player's own world only.
///
/// With `InitSuite::Keep` it only registers.
fn register_dynamic(world: &mut World, intent: RegisterDynamicGroup) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let registered = register_dynamic_group(
        world,
        intent.uid,
        intent.scene_id,
        intent.group_id,
        intent.revise_level,
    );
    if let Err(error) = registered {
        warn!("{intent:?} refused: {error}");
        return;
    }

    if intent.suite == InitSuite::Keep {
        return;
    }

    let group = scene_entity(world, intent.scene_id)
        .and_then(|scene| find_or_load_group(world, scene, intent.group_id));
    let Some(group) = group else {
        debug!("{intent:?}: no group to refresh");
        return;
    };

    let request = RefreshRequest {
        suite: SuiteRef::Next,
        exclude_current: false,
        chest_records: ChestRecords::Clear,
    };

    if let Err(error) = refresh(world, group, request) {
        warn!("{intent:?}: refresh refused: {error}");
    }
}

fn unregister_dynamic(world: &mut World, intent: UnregisterDynamicGroup) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let unload = match intent.unload {
        GroupUnload::Now => Unload::Now,
        GroupUnload::WhenOutOfRange => Unload::WhenOutOfRange,
    };

    for group in intent.groups {
        unregister_dynamic_group(world, intent.uid, intent.scene_id, group, unload);
    }
}

/// Refreshes a world quest flow group's suite, in the player's own world only.
fn refresh_world_quest_flow(world: &mut World, intent: RefreshWorldQuestFlowSuite) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let group = scene_entity(world, intent.scene_id).and_then(|scene| match intent.load {
        FlowGroupLoad::IfMissing => find_or_load_group(world, scene, intent.group_id),
        FlowGroupLoad::ActiveOnly => find_active_group(world, scene, intent.group_id),
    });

    let Some(group) = group else {
        debug!("{intent:?} names no group, ignored");
        return;
    };

    let refreshed = refresh_world_quest_flow_suite(world, group, intent.suite, intent.force);
    if let Err(error) = refreshed {
        warn!("{intent:?} refused: {error}");
    }
}

/// Creates a pattern group in the main world scene, which only the owner's world holds.
fn create_pattern(world: &mut World, intent: CreatePatternGroup) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let Some(scene) = scene_entity(world, intent.scene_id) else {
        debug!("{intent:?} with its scene not loaded, ignored");
        return;
    };

    let revise_level = intent
        .revise_level
        .unwrap_or_else(|| super::rand_task::last_zone_level(world, scene));
    let place = PatternPlace { pos: intent.pos, revise_level };
    let created = create_pattern_group(
        world,
        scene,
        intent.pattern_id,
        intent.parent_quest.0,
        place,
    );
    if let Err(error) = created {
        warn!("{intent:?} refused: {error}");
    }
}

/// Removes the parent quest's group of that pattern, if it has one.
fn remove_pattern(world: &mut World, intent: RemovePatternGroup) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let Some(scene) = scene_entity(world, intent.scene_id) else {
        debug!("{intent:?} with its scene not loaded, ignored");
        return;
    };

    let parent_quest = intent.parent_quest.0;
    let Some(group) = find_pattern_group(world, scene, intent.pattern_id, parent_quest) else {
        debug!("{intent:?}: the parent quest has no such pattern group");
        return;
    };

    remove_pattern_group(world, scene, group);
}

fn register_daily_groups(world: &mut World, intent: RegisterDailyTaskGroups) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let registered = register_daily_task_groups(
        world,
        intent.uid,
        intent.scene_id,
        &intent.groups,
        intent.revise_level,
    );
    if let Err(error) = registered {
        warn!(
            "daily task {}: groups not registered: {error}",
            intent.task_id
        );
    }
}

fn unregister_daily_groups(world: &mut World, intent: UnregisterDailyTaskGroups) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }
    unregister_daily_task_groups(world, intent.uid, intent.scene_id, &intent.groups);
}

/// A player's scenes, tags and clock live in their own world only.
pub(in crate::seam) fn own_world(world: &World, uid: Uid) -> bool {
    world.resource::<WorldState>().owner == uid
}

/// Whether an exec of the player's quest may change the scene.
fn reaches_scene(world: &World, uid: Uid, scene_id: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(scene) = data.scene().scenes.get(scene_id) else {
        return false;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return false;
    };
    let current = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);

    scene_allowed(scene.scene_type, own_world(world, uid), current, scene_id)
}

/// A dungeon the player is in, else their own world or room.
fn scene_allowed(kind: SceneType, own: bool, current: Option<SceneId>, scene_id: SceneId) -> bool {
    match kind {
        SceneType::Dungeon => current == Some(scene_id),
        SceneType::World | SceneType::Room => own,
        _ => false,
    }
}

/// The `EVENT_QUEST_*` type and its `param2`, which is 1 only for a finished quest.
fn lua_event(event: QuestLuaEvent) -> (EventType, i64) {
    match event {
        QuestLuaEvent::Started => (EventType::QuestStart, 0),
        QuestLuaEvent::Finished => (EventType::QuestFinish, 1),
        QuestLuaEvent::Failed => (EventType::QuestFinish, 0),
    }
}

/// The group in a scene the player may reach, loaded now if it is missing.
fn group_of(world: &mut World, uid: Uid, scene_id: SceneId, group_id: GroupId) -> Option<Entity> {
    if !reaches_scene(world, uid, scene_id) {
        return None;
    }

    let scene = scene_entity(world, scene_id)?;

    find_or_load_group(world, scene, group_id)
}

/// For the talk `NOTIFY_GROUP_LUA`, which fails the talk where this file ignores the intent.
pub(super) fn reaches_group(
    world: &mut World,
    uid: Uid,
    scene_id: SceneId,
    group_id: GroupId,
) -> bool {
    // Installed even without the world-group plugin, whose index `find_or_load_group` reads.
    world.contains_resource::<GroupIndex>() && group_of(world, uid, scene_id, group_id).is_some()
}

fn refresh_group_suite(world: &mut World, intent: RefreshGroupSuite) {
    let Some(group) = group_of(world, intent.uid, intent.scene_id, intent.group_id) else {
        debug!("{intent:?} names no group the player reaches, ignored");
        return;
    };

    let suite = match intent.suite {
        0 => SuiteRef::Next,
        suite => SuiteRef::Index(suite),
    };

    let request = RefreshRequest {
        suite,
        exclude_current: false,
        chest_records: ChestRecords::Clear,
    };

    if let Err(error) = refresh(world, group, request) {
        warn!("{intent:?} refused: {error}");
    }
}

/// Refreshes the group's monsters in the player's current scene, whoever owns it.
fn refresh_group_monster(world: &mut World, intent: RefreshGroupMonster) {
    let scene = world
        .resource::<PlayerIndex>()
        .get(intent.uid)
        .and_then(|player| world.get::<ScenePresence>(player))
        .and_then(|presence| scene_entity(world, presence.scene_id));
    let Some(scene) = scene else {
        debug!("{intent:?} with the player in no scene, ignored");
        return;
    };

    let Some(group) = find_or_load_group(world, scene, intent.group_id) else {
        warn!("{intent:?} names no group of the player's scene, ignored");
        return;
    };

    if let Err(error) = refresh_all_monsters(world, group) {
        warn!("{intent:?} refused: {error}");
    }
}

fn notify_group_lua(world: &mut World, intent: NotifyGroupLua) {
    let Some(group) = group_of(world, intent.uid, intent.scene_id, intent.group_id) else {
        debug!("{intent:?} names no group the player reaches, ignored");
        return;
    };

    let (event_type, param2) = lua_event(intent.event);
    let event = ScriptEvent {
        event_type: i64::from(event_type.code()),
        param1: i64::from(intent.quest.0),
        param2,
        uid: Some(intent.uid),
        source_name: intent.quest.0.to_string(),
        ..Default::default()
    };

    notify_lua(world, GroupTarget::Group(group), event);
}

/// Sets the gadget's talk state, then raises `GadgettalkDone` for a non-zero state.
fn set_gadget_talk_state(world: &mut World, intent: SetGadgetTalkState) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return;
    };

    let Some(gadget) = entity_by_id(world, scene, intent.entity_id) else {
        debug!("{intent:?}: the gadget left the scene, ignored");
        return;
    };

    if let Err(error) = set_talk_state(world, gadget, intent.state) {
        warn!("{intent:?} refused: {error}");
        return;
    }

    let Some(&from) = world.get::<FromGroup>(gadget) else {
        return;
    };

    if intent.state == 0 {
        return;
    }

    raise_talk_done(world, player, &intent, from);
}

fn raise_talk_done(
    world: &mut World,
    player: Entity,
    intent: &SetGadgetTalkState,
    from: FromGroup,
) {
    // The target is the avatar id, not the avatar's entity id.
    let avatar_id = current_avatar(world, player)
        .and_then(|avatar| world.get::<Avatar>(avatar))
        .map(|avatar| EntityId::from_raw(avatar.avatar_id.0));
    let event = ScriptEvent {
        param1: i64::from(from.config_id.0),
        param2: i64::from(intent.state),
        source_eid: Some(intent.entity_id),
        target_eid: avatar_id,
        uid: Some(intent.uid),
        source_name: intent.talk.0.to_string(),
        ..Default::default()
    };
    let target = GroupTarget::Group(from.group);
    raise_now(
        world,
        GroupEvent::new(EventType::GadgettalkDone, target, event),
    );
}

fn set_scene_tag(world: &mut World, intent: SetSceneTag) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let op = match intent.op {
        TagOp::Add => tags::TagOp::Add,
        TagOp::Del => tags::TagOp::Remove,
    };

    let op = SceneTagOp { tag: SceneTagId(intent.tag), op };

    if let Err(error) = tags::set_scene_tag(world, intent.scene_id, op) {
        warn!("{intent:?} refused: {error}");
    }
}

/// Reloads the terrain of a scene in the player's own world, skipping one not loaded.
fn reload_scene_terrain(world: &mut World, intent: ReloadTerrain) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let Some(scene) = scene_entity(world, intent.scene_id) else {
        debug!("{intent:?} with its scene not loaded, ignored");
        return;
    };

    tags::reload_terrain(world, scene, None);
}

fn change_level_tag(world: &mut World, intent: ChangeLevelTag) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.scene().level_tags.get(intent.level_tag) else {
        warn!("{intent:?} names no level tag row, ignored");
        return;
    };

    let tag = LevelTagId(intent.level_tag);
    if let Err(error) = tags::change_level_tag(world, row.scene_id, tag) {
        warn!("{intent:?} refused: {error}");
    }
}

/// Changes a weather area of the player's own world, or of the dungeon they are in there.
fn set_weather_area(world: &mut World, intent: SetWeatherArea) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let data = world.resource::<GameData>().0.scene();
    let Some(row) = data.weathers.get(intent.area_id) else {
        warn!("{intent:?} names no weather row, ignored");
        return;
    };

    let scene = row.scene_id;
    if !reaches_scene(world, intent.uid, scene) {
        debug!("{intent:?} names a weather area of scene {scene}, out of the player's reach");
        return;
    }

    if let Err(error) = change_weather_area(world, scene, intent.area_id, intent.state) {
        debug!("{intent:?} refused: {error}");
    }
}

/// Assumed to reach only an area of the dungeon scene the player is in.
fn set_dungeon_weather_area(world: &mut World, intent: SetDungeonWeatherArea) {
    let data = world.resource::<GameData>().0.scene();
    let kind = data
        .weathers
        .get(intent.area_id)
        .and_then(|row| data.scenes.get(row.scene_id))
        .map(|scene| scene.scene_type);
    if kind != Some(SceneType::Dungeon) {
        warn!("{intent:?} names no weather area of a dungeon, ignored");
        return;
    }

    let SetDungeonWeatherArea { uid, area_id, state } = intent;
    set_weather_area(world, SetWeatherArea { uid, area_id, state });
}

fn change_weather_area(
    world: &mut World,
    scene: SceneId,
    area_id: u32,
    state: AreaState,
) -> Result<(), SceneError> {
    let area = WeatherAreaId(area_id);
    match state {
        AreaState::Open => open_weather_area(world, scene, area),
        AreaState::Closed => close_weather_area(world, scene, area),
    }
}

/// Changes a climate area in the player's own world, with no meter carried over.
fn set_climate_area(world: &mut World, intent: SetClimateArea) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let SetClimateArea { scene_id, area_id, climate_type, .. } = intent;

    if let Err(error) = modify_climate_area(world, scene_id, area_id, climate_type, 0.0) {
        warn!("{intent:?} refused: {error}");
    }
}

fn lock_weather_by_quest(world: &mut World, intent: LockWeather) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let lock = match intent.lock {
        QuestLock::Free => WeatherLock::Free,
        QuestLock::Locked => WeatherLock::Locked,
    };

    lock_weather(world, lock);
}

fn lock_game_time_by_quest(world: &mut World, intent: LockGameTime) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let lock = match intent.lock {
        QuestLock::Free => TimeLock::Running,
        QuestLock::Locked => TimeLock::Locked,
    };

    lock_game_time(world, lock);
}

/// Refused for a player standing in another player's world.
fn set_game_time(world: &mut World, intent: SetGameTime) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    force_set_game_time(world, intent.minute_of_day, 0);
}

/// Fills the current avatar's energy.
///
/// With none on the field nothing changes.
fn fill_cur_avatar_energy(world: &mut World, intent: FillCurAvatarEnergy) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let Some(avatar) = current_avatar(world, player) else {
        debug!("{intent:?} with no current avatar, ignored");
        return;
    };

    fill_energy(world, avatar);
}

pub(in crate::seam) fn fill_energy(world: &mut World, avatar: Entity) {
    let Some((_, _, max)) = world.get::<FightProps>(avatar).and_then(FightProps::energy) else {
        return;
    };

    add_energy(
        world,
        avatar,
        EnergyGain::Flat(max),
        PropChangeReason::NONE,
        &[],
    );
}

/// Revives the dead field avatars, then refills what the quest asks for.
fn revive_team(world: &mut World, intent: ReviveTeam) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let revive_ratio = world.resource::<ReviveRules>().hurt_revive_hp_percent / 100.0;
    let (hp, energy) = match intent.refill {
        TeamRefill::Nothing => (false, false),
        TeamRefill::Hp => (true, false),
        TeamRefill::Energy => (false, true),
        TeamRefill::HpAndEnergy => (true, true),
    };

    for avatar in on_field(world, player) {
        let dead = world
            .get::<Life>(avatar)
            .is_some_and(|life| life.state == LifeState::Dead);
        if dead {
            let hurt = ReviveHp::Ratio(revive_ratio);
            if let Err(error) = revive(world, avatar, hurt, HpReason::AddRevive) {
                warn!("{intent:?}: {avatar} not revived: {error}");
            }
        }

        // Sends no HP change reason, unlike a heal.
        if hp {
            set_hp_ratio(world, avatar, 1.0);
        }

        if energy {
            fill_energy(world, avatar);
        }
    }
}

/// Transfers to a point of a scene in the player's own world.
fn transfer_to_scene_point(world: &mut World, intent: TransferToScenePoint) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let scene_id = intent.scene_id;
    let dest = match &intent.point {
        ScenePoint::Named(name) => TransferDest::DummyPoint { scene_id, name: name.clone() },
        ScenePoint::Placed { pos, rot } => TransferDest::Pos { scene_id, pos: *pos, rot: *rot },
    };

    if let Err(retcode) = begin_transfer(world, player, dest, TransferReason::TalkExec) {
        warn!("{intent:?} refused: {retcode:?}");
    }
}

/// Zeroes the old element's energy before the swap.
fn change_avatar_element(world: &mut World, intent: ChangeAvatarElement) {
    zero_energy(world, intent.plan.avatar());
    change_element(world, intent.plan);
}

/// Assumed `CHANGE_CURRENT_AVATAR`: that avatar's team member, under `ChangeAvatarReq`'s checks.
fn change_current_avatar(world: &mut World, intent: ChangeCurrentAvatar) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let member = world.get::<ActiveTeam>(player).and_then(|team| {
        team.avatars.iter().copied().find(|avatar| {
            world
                .get::<Avatar>(*avatar)
                .is_some_and(|row| row.avatar_id == intent.avatar_id)
        })
    });

    let Some(guid) = member.and_then(|avatar| world.get::<ObjectGuid>(avatar)) else {
        debug!("{intent:?} names no avatar of the team, ignored");
        return;
    };

    let guid = guid.0;
    if let Err(retcode) = change_on_field_avatar(world, player, guid) {
        warn!("{intent:?} refused: {retcode:?}");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
    use open_shen_resources::{SceneRow, SceneTables, Table, WeatherRow};
    use open_shen_types::{BlockId, UnixMillis};
    use open_shen_world_group::group::dynamic::DynamicGroups;
    use open_shen_world_group::load::GroupLoadConfig;
    use open_shen_world_group::persist::{BlockStore, insert_loaded_blocks};
    use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
    use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::get_or_spawn_scene_of_kind;
    use open_shen_world_scene::weather::scene_weather_areas;

    use super::*;
    use crate::coop::testing;
    use crate::runtime::testing::fixture_pack;

    const HOST: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const MAIN_SCENE: SceneId = SceneId(3);
    const DAILY_GROUP: GroupId = GroupId(133_003_549);
    const BLOCK: BlockId = BlockId(1);

    const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

    const BLOCK_1: &str = "groups = { { id = 133003549, dynamic_load = true, \
                           pos = { x = 150, y = 0, z = 150 } } }";

    /// `HOST`'s big world with `DAILY_GROUP` scripted `dynamic_load` and saved, nobody holding it.
    fn host_world_with_saved_group() -> World {
        let files = [
            ("Scene/3/scene3.lua", SCENE_3),
            ("Scene/3/scene3_block1.lua", BLOCK_1),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ];
        let files = files
            .into_iter()
            .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()));
        let cache = ScriptCache::preload(files);
        let sandbox = SandboxSpec {
            constants: open_shen_world_group::consts::SANDBOX_TABLES.to_vec(),
        };

        let mut vm = Vm::new(cache, &sandbox, VmLimits::default()).unwrap();
        let spec = |grid_width_m, range_m| VisionSpec { grid_width_m, range_m };
        let vision = VisionTable::from_rows(&[
            (VisionLevel::Normal, spec(100, 250)),
            (VisionLevel::LittleRemote, spec(250, 500)),
            (VisionLevel::Remote, spec(500, 1000)),
            (VisionLevel::Super, spec(1000, 4000)),
            (VisionLevel::Nearby, spec(20, 40)),
            (VisionLevel::SuperNearby, spec(10, 20)),
        ])
        .unwrap();
        let levels = MemberLevels::default();
        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(&mut vm, &[MAIN_SCENE], &levels, &vision, &config);

        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_group::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: HOST,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(fixture_pack()),
            now: UnixMillis(0),
        };

        let mut world = registry
            .new_world(&init, &|world| {
                world.insert_resource(scripts.clone());
                world.insert_resource(GroupLoadConfig::default());
            })
            .world;

        let saved = BTreeMap::from([(DAILY_GROUP, SaveEnvelope::default())]);
        insert_loaded_blocks(&mut world, vec![(BLOCK, saved)]);

        world
    }

    #[test]
    fn a_guest_never_registers_or_unregisters_daily_task_groups_in_the_host_world() {
        let mut world = host_world_with_saved_group();
        let groups = vec![DAILY_GROUP];

        let register = RegisterDailyTaskGroups {
            uid: GUEST,
            task_id: 1,
            scene_id: MAIN_SCENE,
            groups: groups.clone(),
            revise_level: 1,
        };

        register_daily_groups(&mut world, register);
        let unregister = UnregisterDailyTaskGroups {
            uid: GUEST,
            task_id: 1,
            scene_id: MAIN_SCENE,
            groups,
        };

        unregister_daily_groups(&mut world, unregister);

        let held = world
            .resource::<DynamicGroups>()
            .holds(MAIN_SCENE, DAILY_GROUP);
        let saved = world.resource::<BlockStore>().group(BLOCK, DAILY_GROUP);
        assert!(!held);
        assert!(saved.is_some());
    }

    #[test]
    fn a_group_exec_reaches_its_own_world_or_the_dungeon_the_player_is_in() {
        let three = SceneId(3);
        let dungeon = SceneId(20356);

        assert!(scene_allowed(SceneType::World, true, None, three));
        assert!(scene_allowed(
            SceneType::Room,
            true,
            Some(three),
            SceneId(2010)
        ));
        assert!(!scene_allowed(SceneType::World, false, Some(three), three));
        assert!(scene_allowed(
            SceneType::Dungeon,
            false,
            Some(dungeon),
            dungeon
        ));
        assert!(!scene_allowed(
            SceneType::Dungeon,
            true,
            Some(three),
            dungeon
        ));
        assert!(!scene_allowed(
            SceneType::HomeWorld,
            true,
            None,
            SceneId(2001)
        ));
    }

    const DUNGEON_AREA: u32 = 10472;
    const WORLD_AREA: u32 = 1;

    /// `HOST`'s world with `uid` in a `kind` scene, and a closed weather area in each scene.
    fn weather_world(uid: Uid, kind: SceneKind) -> World {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, uid, kind);

        let scene = |id, scene_type| SceneRow { id, scene_type, ..SceneRow::default() };
        let scenes = vec![
            scene(MAIN_SCENE, SceneType::World),
            scene(testing::DUNGEON_SCENE, SceneType::Dungeon),
        ];
        let area = |area_id, scene_id| WeatherRow { area_id, scene_id, ..WeatherRow::default() };
        let areas = vec![
            area(DUNGEON_AREA, testing::DUNGEON_SCENE),
            area(WORLD_AREA, MAIN_SCENE),
        ];

        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            weathers: Table::from_rows("weathers", areas).unwrap(),
            ..SceneTables::default()
        });
        world.resource_mut::<GameData>().0 = Arc::new(pack);
        get_or_spawn_scene_of_kind(&mut world, testing::DUNGEON_SCENE, SceneKind::Dungeon).unwrap();

        world
    }

    fn is_open(world: &World, scene: SceneId, area_id: u32) -> bool {
        let areas = scene_weather_areas(world, scene);

        areas.open.contains(&WeatherAreaId(area_id))
    }

    #[test]
    fn a_dungeon_weather_area_opens_only_for_the_host_standing_in_its_scene() {
        let cases = [
            (HOST, SceneKind::Dungeon, true),
            (HOST, SceneKind::BigWorld, false),
            (GUEST, SceneKind::Dungeon, false),
        ];
        for (uid, kind, opens) in cases {
            let mut world = weather_world(uid, kind);
            let (area_id, state) = (DUNGEON_AREA, AreaState::Open);
            set_weather_area(&mut world, SetWeatherArea { uid, area_id, state });
            let open = is_open(&world, testing::DUNGEON_SCENE, DUNGEON_AREA);
            assert_eq!(open, opens, "{uid} in {kind:?}");

            let mut world = weather_world(uid, kind);
            set_dungeon_weather_area(&mut world, SetDungeonWeatherArea { uid, area_id, state });
            let open = is_open(&world, testing::DUNGEON_SCENE, DUNGEON_AREA);
            assert_eq!(open, opens, "the dungeon exec, {uid} in {kind:?}");
        }
    }

    #[test]
    fn a_world_weather_area_opens_from_anywhere_but_not_by_the_dungeon_exec() {
        let (uid, area_id, state) = (HOST, WORLD_AREA, AreaState::Open);
        let mut world = weather_world(HOST, SceneKind::Dungeon);

        set_dungeon_weather_area(&mut world, SetDungeonWeatherArea { uid, area_id, state });
        assert!(!is_open(&world, MAIN_SCENE, WORLD_AREA));

        set_weather_area(&mut world, SetWeatherArea { uid, area_id, state });
        assert!(is_open(&world, MAIN_SCENE, WORLD_AREA));
    }

    #[test]
    fn a_failed_quest_notifies_its_groups_as_finished_with_param2_zero() {
        assert_eq!(
            lua_event(QuestLuaEvent::Started),
            (EventType::QuestStart, 0)
        );
        assert_eq!(
            lua_event(QuestLuaEvent::Finished),
            (EventType::QuestFinish, 1)
        );
        assert_eq!(
            lua_event(QuestLuaEvent::Failed),
            (EventType::QuestFinish, 0)
        );
    }
}
