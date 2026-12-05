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
use open_shen_world_gadget::state::set_talk_state;
use open_shen_world_group::api::{
    find_active_group, find_or_load_group, notify_lua, refresh_all_monsters,
};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::dynamic::{
    PatternPlace, Unload, clear_unregistered_dynamic_saves, create_pattern_group,
    find_pattern_group, register_daily_task_groups, register_dynamic_group, remove_pattern_group,
    unregister_daily_task_groups, unregister_dynamic_group,
};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::{FromGroup, GroupIndex};
use open_shen_world_group::suite::{
    ChestRecords, RefreshRequest, SuiteRef, refresh, refresh_world_quest_flow_suite,
};
use open_shen_world_scene::climate::modify_climate_area;
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::ids::{LevelTagId, SceneTagId, WeatherAreaId, entity_by_id};
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::tags::{self, SceneTagOp};
use open_shen_world_scene::team::{current_avatar, on_field};
use open_shen_world_scene::time::{TimeLock, force_set_game_time, lock_game_time};
use open_shen_world_scene::weather::{
    WeatherLock, close_weather_area, lock_weather, open_weather_area,
};
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use super::team::change_on_field_avatar;
use crate::login::{LoginInfo, LoginKind};

pub(super) fn register(r: &mut Registrar) {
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

pub(super) fn register_groups(r: &mut Registrar) {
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

/// Queued behind the registrations a login's quest rollbacks pushed, which official runs inline.
#[derive(Debug)]
pub(super) struct ClearDynamicSaves;

impl Intent for ClearDynamicSaves {}

/// Official `afterPlayerLogin`, which a relogin skips; the seam's hook runs after player-quest's.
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

/// Official `execRefreshDynamicGroupsAndSetInitSuite` and the `_ONLY` exec, own world only.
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

/// Official `execRefreshWorldQuestFlowGroupSuite` and its builtin twin, own world only.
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

/// Official `execCreatePatternGroup` on the main world scene, which only the owner's world holds.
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
    let place = PatternPlace {
        pos: intent.pos,
        revise_level,
    };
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

/// Official `execRemovePatternGroup`: the parent quest's group of that pattern, if it has one.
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

/// Official `getPersonalScene`: a player's scenes, tags and clock live in their own world only.
pub(super) fn own_world(world: &World, uid: Uid) -> bool {
    world.resource::<WorldState>().owner == uid
}

/// Official `execRefreshGroupSuite`: a dungeon the player is in, else their own world or room.
fn group_scene_allowed(
    kind: SceneType,
    own: bool,
    current: Option<SceneId>,
    scene_id: SceneId,
) -> bool {
    match kind {
        SceneType::Dungeon => current == Some(scene_id),
        SceneType::World | SceneType::Room => own,
        _ => false,
    }
}

/// The `EVENT_QUEST_*` type and its `param2`, which official sets only for a finished quest.
fn lua_event(event: QuestLuaEvent) -> (EventType, i64) {
    match event {
        QuestLuaEvent::Started => (EventType::QuestStart, 0),
        QuestLuaEvent::Finished => (EventType::QuestFinish, 1),
        QuestLuaEvent::Failed => (EventType::QuestFinish, 0),
    }
}

/// Official `Scene::findGroup` once the scene check passes: a missing group is loaded now.
fn group_of(world: &mut World, uid: Uid, scene_id: SceneId, group_id: GroupId) -> Option<Entity> {
    let data = &world.resource::<GameData>().0;
    let kind = data.scene().scenes.get(scene_id)?.scene_type;
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let current = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    if !group_scene_allowed(kind, own_world(world, uid), current, scene_id) {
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

/// Official `execRefreshGroupMonster`: the player's current scene, whoever owns it.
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

/// Official talk exec: `setGadgetTalkState`, then a non-zero state's `Group::handleEvent`.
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
    // Official puts the avatar id here, not the avatar's entity id.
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
    let op = SceneTagOp {
        tag: SceneTagId(intent.tag),
        op,
    };

    if let Err(error) = tags::set_scene_tag(world, intent.scene_id, op) {
        warn!("{intent:?} refused: {error}");
    }
}

/// Official `execAction` finds the scene in the player's own world; one not loaded is skipped.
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

/// Official `getPersonalScene` of the row's scene, which only a world or room scene has.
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
    let kind = data.scenes.get(row.scene_id).map(|scene| scene.scene_type);
    if !matches!(kind, Some(SceneType::World | SceneType::Room)) {
        warn!(
            "{intent:?} names a weather area of scene {}, not a world or room",
            row.scene_id
        );
        return;
    }

    let scene = row.scene_id;
    if let Err(error) = change_weather_area(world, scene, intent.area_id, intent.state) {
        debug!("{intent:?} refused: {error}");
    }
}

/// Assumed: an area of the dungeon scene the player is in, as `SetWeatherAreaState` reaches one.
fn set_dungeon_weather_area(world: &mut World, intent: SetDungeonWeatherArea) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let here = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    let data = world.resource::<GameData>().0.scene();
    let Some(row) = data.weathers.get(intent.area_id) else {
        warn!("{intent:?} names no weather row, ignored");
        return;
    };
    let kind = data.scenes.get(row.scene_id).map(|scene| scene.scene_type);
    if kind != Some(SceneType::Dungeon) || here != Some(row.scene_id) {
        warn!(
            "{intent:?} names a weather area of scene {}, not the dungeon the player is in",
            row.scene_id
        );
        return;
    }

    let scene = row.scene_id;
    if let Err(error) = change_weather_area(world, scene, intent.area_id, intent.state) {
        debug!("{intent:?} refused: {error}");
    }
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

/// Official `findScene` reaches only the player's own scenes; no meter is carried over.
fn set_climate_area(world: &mut World, intent: SetClimateArea) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }
    let SetClimateArea {
        scene_id,
        area_id,
        climate_type,
        ..
    } = intent;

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

/// Official refuses a player standing in another player's world.
fn set_game_time(world: &mut World, intent: SetGameTime) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

    force_set_game_time(world, intent.minute_of_day, 0);
}

/// Official `changeCurEnergy(getMaxEnergy)` on the current avatar; none on the field, no change.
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

fn fill_energy(world: &mut World, avatar: Entity) {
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

/// Official `OPTIONAL_REVIVAL_TEAM` over the player's field avatars in this world.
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
        // Official `setCurHpFull` sends no HP change reason, unlike a heal.
        if hp {
            set_hp_ratio(world, avatar, 1.0);
        }
        if energy {
            fill_energy(world, avatar);
        }
    }
}

/// Official talk `jumpToScene`, whose `findScene` only looks in the player's own world.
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
        ScenePoint::Named(name) => TransferDest::DummyPoint {
            scene_id,
            name: name.clone(),
        },
        ScenePoint::Placed { pos, rot } => TransferDest::Pos {
            scene_id,
            pos: *pos,
            rot: *rot,
        },
    };
    if let Err(retcode) = begin_transfer(world, player, dest, TransferReason::TalkExec) {
        warn!("{intent:?} refused: {retcode:?}");
    }
}

/// Official `changeSkillDepotId` zeroes the old element's energy before the swap.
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
    use open_shen_types::{BlockId, UnixMillis};
    use open_shen_world_group::dynamic::DynamicGroups;
    use open_shen_world_group::load::GroupLoadConfig;
    use open_shen_world_group::persist::{BlockStore, insert_loaded_blocks};
    use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
    use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};

    use super::*;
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
        let spec = |grid_width_m, range_m| VisionSpec {
            grid_width_m,
            range_m,
        };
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

        assert!(group_scene_allowed(SceneType::World, true, None, three));
        assert!(group_scene_allowed(
            SceneType::Room,
            true,
            Some(three),
            SceneId(2010)
        ));
        assert!(!group_scene_allowed(
            SceneType::World,
            false,
            Some(three),
            three
        ));
        assert!(group_scene_allowed(
            SceneType::Dungeon,
            false,
            Some(dungeon),
            dungeon
        ));
        assert!(!group_scene_allowed(
            SceneType::Dungeon,
            true,
            Some(three),
            dungeon
        ));
        assert!(!group_scene_allowed(
            SceneType::HomeWorld,
            true,
            None,
            SceneId(2001)
        ));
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
