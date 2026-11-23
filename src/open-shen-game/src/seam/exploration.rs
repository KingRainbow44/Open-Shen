//! Exploration glue: explore points from chests and gathering, where the handbook's enemies are.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::blossom::BlossomReads;
use open_shen_feature_exploration::events::{
    AranaraStateChanged, CityActionRequested, CityLevelChanged, DropBundleReward,
    NotifyOfferingGroup,
};
use open_shen_feature_exploration::group_link::{self, GroupLinkReads};
use open_shen_feature_exploration::groups::GroupRequest;
use open_shen_feature_exploration::investigation::{self, MonsterListing};
use open_shen_feature_exploration::{CityId, aranara, city, explore, request};
use open_shen_lua::{GroupScript, ScriptEvent};
use open_shen_player_core::item::{ActionReason, flush_item_notifies, grant_with_stack_limit};
use open_shen_player_core::scene_progress::is_area_unlocked;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_quest::intent::SetAranaraCollection;
use open_shen_player_quest::{QuestTrigger, WorldReads, trigger};
use open_shen_proto::game::{
    ActionReasonType, GadgetBornType, GetInvestigationMonsterReq, GetInvestigationMonsterRsp,
    InvestigationMonster, InvestigationMonsterBasicInfo, InvestigationMonsterInfo, Vector,
};
use open_shen_resources::InvestigationMonsterRow;
use open_shen_types::{ConfigId, EntityId, GadgetId, GroupId, MonsterId, SceneId, Uid, Vec3};
use open_shen_world_combat::props::init::adjust_monster_level;
use open_shen_world_gadget::Gadget;
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_gadget::trifle::{
    DropOrigin, Landed, bag_items, drop_origin, landing, spawn_world_drops,
};
use open_shen_world_group::api::{
    can_register_groups, find_group, is_group_dead, notify_lua, remove_by_config, spawn_by_config,
};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::dynamic::{Unload, register_dynamic_group, unregister_dynamic_group};
use open_shen_world_group::event::GroupTarget;
use open_shen_world_group::group::{Group, GroupIndex, GroupMembers, MemberKind};
use open_shen_world_group::load;
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::spawn::RemoveMode;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::location::PlayerLocation;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::team::current_avatar;
use tracing::{debug, warn};

use crate::coop::PlayerJoinedWorld;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(chest_opened);
    r.on_event(gathered);
    r.on_request(on_get_investigation_monster);
    r.on_intent(notify_offering_group);
    r.on_intent(city_action_requested);
    r.on_intent(group_request);
    r.on_intent(bundle_reward_drop);
    r.on_event(player_joined_world);
    r.init_world(|world, _| world.insert_resource(blossom_reads()));
    r.init_world(|world, _| world.insert_resource(group_link_reads()));
    #[cfg(feature = "feature-activity")]
    if r.has(open_shen_feature_activity::PLUGIN.name) {
        r.init_world(|world, _| {
            world.resource_mut::<GroupLinkReads>().open_schedule = activity_schedule;
            world.insert_resource(group_bundle_reads());
        });
        r.on_event(activity_settled);
        r.on_intent(register_group_bundle);
        r.on_event(group_bundle_finished);
    }
}

/// The quest crossing: city levels and Aranara states, the Aranara exec and the quest's reads.
pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(city_level_changed);
    r.on_event(aranara_state_changed);
    r.on_intent(set_aranara_collection);
    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose leaf reads it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.city_level = |world, player, city_id| city::level(world, player, CityId(city_id));
    reads.reputation_request = request::is_accepted_by_request;
    reads.aranara_state = |world, player, kind, id| {
        aranara::is_valid(world, kind, id).then(|| aranara::state(world, player, kind, id))
    };
    world.insert_resource(reads);
}

/// Official `CityLevelupEvent` names the level before the step; ours steps one level at a time.
fn city_level_trigger(event: &CityLevelChanged) -> QuestTrigger {
    QuestTrigger::CityLevelUp {
        city_id: event.city_id.0,
        last_level: event.level.saturating_sub(1),
        level: event.level,
    }
}

fn city_level_changed(world: &mut World, event: &CityLevelChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, city_level_trigger(event));
}

fn aranara_state_changed(world: &mut World, event: &AranaraStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::AranaraState);
}

/// Official `execAction` only logs a refused `modifyCollectionState`.
fn set_aranara_collection(world: &mut World, intent: SetAranaraCollection) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let SetAranaraCollection {
        collection_type,
        id,
        state,
        ..
    } = intent;
    if !aranara::set_state(world, player, collection_type, id, state) {
        debug!("{intent:?} refused: no such collection, or a bad state");
    }
}

fn blossom_reads() -> BlossomReads {
    BlossomReads {
        group_place,
        can_register,
        show_level,
    }
}

fn group_link_reads() -> GroupLinkReads {
    GroupLinkReads {
        group_place,
        ..GroupLinkReads::default()
    }
}

/// Official `notifyWorldAndOwnerData`: whoever enters gets the owner's bundles.
fn player_joined_world(world: &mut World, event: &PlayerJoinedWorld) {
    let Some(host) = world.resource::<PlayerIndex>().get(event.host) else {
        return;
    };

    let notify = group_link::world_notify(world, host);
    send(world, Recipient::Player(event.uid), notify);
}

/// Official `isActivityOpen` is `isOpening`: a record past its end but not yet settled is shut.
#[cfg(feature = "feature-activity")]
fn activity_schedule(world: &World, player: Entity, activity_id: u32) -> Option<u32> {
    use open_shen_feature_activity::{ActivityId, record::Activities};
    let record = world
        .get::<Activities>(player)?
        .get(ActivityId(activity_id))?;
    let now = world.resource::<WallClock>().now();

    record.is_opening(now).then_some(record.schedule_id.0)
}

#[cfg(feature = "feature-activity")]
fn activity_settled(world: &mut World, event: &open_shen_feature_activity::ActivitySettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let (activity_id, schedule_id) = (event.activity_id.0, event.schedule_id.0);
    group_link::on_activity_settled(world, player, activity_id, schedule_id);
}

#[cfg(feature = "feature-activity")]
fn group_bundle_reads() -> open_shen_feature_activity::group_bundle::GroupBundleReads {
    open_shen_feature_activity::group_bundle::GroupBundleReads {
        is_registered: group_link::is_registered,
        is_finished: group_link::is_finished,
    }
}

/// Official kinds log a refused `registerGroupBundle` and carry on.
#[cfg(feature = "feature-activity")]
fn register_group_bundle(
    world: &mut World,
    intent: open_shen_feature_activity::group_bundle::RegisterGroupBundle,
) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    if !group_link::register(world, player, intent.bundle_id, intent.activity_id) {
        debug!("{intent:?} refused");
    }
}

#[cfg(feature = "feature-activity")]
fn group_bundle_finished(
    world: &mut World,
    event: &open_shen_feature_exploration::events::GroupBundleFinished,
) {
    open_shen_feature_activity::lifecycle::on_group_bundle_finished(
        world,
        event.uid,
        event.bundle_id,
    );
}

/// Official `Scene::dropItems`: a direct-add line goes in up to its stack room, the rest drop.
fn bundle_reward_drop(world: &mut World, intent: DropBundleReward) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let Some(origin) = bundle_reward_origin(world, player, &intent) else {
        warn!("{intent:?} lost: no current avatar and no loaded scene for the hint group");
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let landed: Vec<Landed> = intent
        .items
        .iter()
        .map(|&item| Landed {
            item,
            landing: landing(&data, item.item),
        })
        .collect();
    let reason = ActionReason::new(ActionReasonType::GROUP_LINK_BUNDLE_FINISH);
    grant_with_stack_limit(world, player, &bag_items(&landed), reason);
    flush_item_notifies(world, player);
    spawn_world_drops(world, &origin, &landed);
}

/// Official `onGroupBundleReward`: at the current avatar, else at the hint group's place.
fn bundle_reward_origin(
    world: &World,
    player: Entity,
    intent: &DropBundleReward,
) -> Option<DropOrigin> {
    let reason = ActionReasonType::GROUP_LINK_BUNDLE_FINISH;
    let avatar = current_avatar(world, player);
    let at_avatar = avatar.and_then(|avatar| drop_origin(world, avatar, intent.uid, reason));
    if at_avatar.is_some() {
        return at_avatar;
    }

    let (scene_id, pos) = group_place(world, intent.hint_group)?;
    Some(DropOrigin {
        scene: scene_entity(world, scene_id)?,
        pos,
        rot: Vec3::ZERO,
        source: EntityId::from_raw(0),
        born: GadgetBornType::NONE,
        owner: intent.uid,
        reason,
        room: 0,
    })
}

/// Official `findGroupInfoConfig`'s `pos`, from the scene's block list.
fn group_place(world: &World, group_id: GroupId) -> Option<(SceneId, Vec3)> {
    let scene_id = super::quest::group_scene(world, group_id)?;
    let scripts = world.get_resource::<SceneScripts>()?;
    let (_, entry) = scripts.0.get(&scene_id)?.entries.get(&group_id)?;
    Some((scene_id, entry.pos))
}

/// Official `checkGroupsCanRegister`: asked of each scene holding the groups; one not up passes.
fn can_register(world: &World, _: Uid, groups: &[GroupId]) -> bool {
    let mut by_scene: BTreeMap<SceneId, Vec<GroupId>> = BTreeMap::new();
    for group in groups {
        if let Some(scene_id) = super::quest::group_scene(world, *group) {
            by_scene.entry(scene_id).or_default().push(*group);
        }
    }

    by_scene.iter().all(|(scene_id, groups)| {
        scene_entity(world, *scene_id).is_none_or(|scene| can_register_groups(world, scene, groups))
    })
}

/// Official `getMonsterShowLevel` with no scene offset: adjusted, capped by the monster curve.
fn show_level(world: &World, base_level: u32, world_level: u32) -> u32 {
    let data = &world.resource::<GameData>().0;
    let level = adjust_monster_level(data, world_level, base_level);
    let top = data.monster().curves.iter().map(|row| row.level).max();
    top.map_or(level, |top| level.min(top))
}

/// Official `getGroupSceneMap`: each group in the owner's own scene that holds it.
fn group_request(world: &mut World, intent: GroupRequest) {
    let (uid, groups) = match &intent {
        GroupRequest::Register { uid, groups, .. }
        | GroupRequest::Unregister { uid, groups, .. } => (*uid, groups.clone()),
    };
    if uid != world.resource::<WorldOwner>().uid {
        debug!("{intent:?} outside the owner's world, ignored");
        return;
    }

    for group in groups {
        let Some(scene) = super::quest::group_scene(world, group) else {
            debug!("group {} has no scene script, not requested", group.0);
            continue;
        };
        match intent {
            GroupRequest::Register { revise_level, .. } => {
                if let Err(error) = register_dynamic_group(world, uid, scene, group, revise_level) {
                    debug!("group {} not registered: {error}", group.0);
                }
            }
            GroupRequest::Unregister { force, .. } => {
                let unload = if force {
                    Unload::Now
                } else {
                    Unload::WhenOutOfRange
                };
                unregister_dynamic_group(world, uid, scene, group, unload);
            }
        }
    }
}

fn chest_opened(world: &mut World, event: &ChestOpened) {
    let source = ExploreSource::Chest;
    add_explore_points(world, event.uid, event.group_id, event.config_id, source);
}

fn gathered(world: &mut World, event: &Gathered) {
    let source = ExploreSource::Gather;
    add_explore_points(world, event.uid, event.group_id, event.config_id, source);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExploreSource {
    /// Official `ChestComp` skips pattern groups; `GatherComp` does not.
    Chest,
    Gather,
}

/// Official `Scene::tryAddExplorePointOnChestOpen` and `onGather`: the owner's own big world only.
fn add_explore_points(
    world: &mut World,
    uid: Uid,
    group_id: GroupId,
    config_id: ConfigId,
    source: ExploreSource,
) {
    if uid != world.resource::<WorldOwner>().uid {
        return;
    }
    let Some(owner) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let scene_id = WorldFacts::of(world, owner).scene_id;
    let Some(group) = scene_entity(world, scene_id)
        .and_then(|scene| find_group(world, scene, group_id))
        .and_then(|group| world.get::<Group>(group))
    else {
        return;
    };
    if group.scene_kind != SceneKind::BigWorld {
        return;
    }
    if source == ExploreSource::Chest && group.origin.is_pattern() {
        return;
    }

    let Some(gadget) = group
        .script
        .gadgets
        .iter()
        .find(|gadget| gadget.config_id == config_id)
    else {
        return;
    };
    let (Some(explore), Some(area_id)) = (&gadget.explore, gadget.area_id) else {
        return;
    };
    let points = explore.exp;

    explore::add_points(world, owner, area_id, points);
}

/// Official `execAction`'s `NOTIFY_GROUP`: the group must be loaded in its own scene.
fn notify_offering_group(world: &mut World, intent: NotifyOfferingGroup) {
    let Some(group) = super::quest::group_scene(world, intent.group_id)
        .and_then(|scene_id| scene_entity(world, scene_id))
        .and_then(|scene| find_group(world, scene, intent.group_id))
    else {
        debug!("{intent:?} names no loaded group, ignored");
        return;
    };
    let event = ScriptEvent {
        event_type: i64::from(EventType::OfferingLevelup.code()),
        param1: i64::from(intent.offering_id),
        param2: i64::from(intent.level),
        ..ScriptEvent::default()
    };

    notify_lua(world, GroupTarget::Group(group), event);
}

/// Official `replaceAmberWindWithNewGadgetId`: every match goes, then each is made from its config.
fn city_action_requested(world: &mut World, intent: CityActionRequested) {
    if intent.uid != world.resource::<WorldOwner>().uid {
        debug!("{intent:?} outside the owner's world, ignored");
        return;
    }
    let Some(scene) = scene_entity(world, intent.scene_id) else {
        debug!("{intent:?} names no live scene, nothing loaded to swap");
        return;
    };

    let old_gadget_id = GadgetId(intent.old_gadget_id);
    let found = city_gadgets(world, scene, intent.city_id, old_gadget_id);
    debug!("{intent:?}: {} gadgets of the old id", found.len());

    for &(group, config) in &found {
        remove_by_config(world, group, MemberKind::Gadget, config, RemoveMode::Silent);
    }
    for &(group, config) in &found {
        if let Err(error) = spawn_by_config(world, group, MemberKind::Gadget, config) {
            warn!("{intent:?} left a gadget unmade: {error}");
        }
    }
}

/// The old gadgets of loaded block groups whose `area` lies in the city (`findAreaCityId`).
fn city_gadgets(
    world: &World,
    scene: Entity,
    city_id: CityId,
    gadget_id: GadgetId,
) -> Vec<(Entity, ConfigId)> {
    let data = &world.resource::<GameData>().0;
    let is_old = |gadget: Entity| {
        world
            .get::<Gadget>(gadget)
            .is_some_and(|held| held.gadget_id == gadget_id)
    };

    let mut found = Vec::new();
    for (_, group) in world.resource::<GroupIndex>().of_scene(scene) {
        let area = world.get::<Group>(group).and_then(|held| held.entry.area);
        if area.and_then(|area| city::city_of_area(data, area)) != Some(city_id) {
            continue;
        }
        let Some(members) = world.get::<GroupMembers>(group) else {
            continue;
        };
        let matches = members
            .of_kind(MemberKind::Gadget)
            .filter(|&(_, gadget)| is_old(gadget));
        found.extend(matches.map(|(config, _)| (group, config)));
    }

    found
}

/// One place an enemy of the handbook stands.
#[derive(Clone, Debug, PartialEq)]
struct Candidate {
    scene_id: SceneId,
    group_id: GroupId,
    monster_id: MonsterId,
    pos: Vec3,
    level: u32,
    is_alive: bool,
    is_area_locked: bool,
}

/// Official `getStatusByInvestigationMonsterConfig`: alive, then unlocked, then here, then nearest.
fn best_first(candidates: &mut [Candidate], scene_id: SceneId, pos: Vec3) {
    candidates.sort_by(|a, b| {
        let key = |candidate: &Candidate| {
            (
                Reverse(candidate.is_alive),
                candidate.is_area_locked,
                candidate.scene_id != scene_id,
            )
        };
        let distance = |candidate: &Candidate| candidate.pos.distance_squared(pos);
        key(a)
            .cmp(&key(b))
            .then(distance(a).total_cmp(&distance(b)))
    });
}

fn vector(at: Vec3) -> Vector {
    Vector {
        x: at.x,
        y: at.y,
        z: at.z,
        ..Vector::default()
    }
}

fn group_script(
    world: &mut World,
    scene_id: SceneId,
    group_id: GroupId,
) -> Option<Arc<GroupScript>> {
    let loaded = scene_entity(world, scene_id)
        .and_then(|scene| find_group(world, scene, group_id))
        .and_then(|group| world.get::<Group>(group))
        .map(|group| group.script.clone());
    if loaded.is_some() {
        return loaded;
    }

    load::group_script(world, scene_id, group_id).ok()
}

/// Official `isGroupMonsterAlive`, plus one-off kills (agent: they never respawn here).
fn is_alive(world: &World, scene_id: SceneId, group_id: GroupId, config: ConfigId) -> bool {
    let Some(scene) = scene_entity(world, scene_id) else {
        return true;
    };
    let Some(group) = find_group(world, scene, group_id) else {
        return !is_group_dead(world, scene, group_id);
    };

    let key = (MemberKind::Monster, config);
    world.get::<GroupRecords>(group).is_none_or(|records| {
        !records.dead.contains(&key) && !records.oneoff_dead.contains_key(&key)
    })
}

fn candidates(world: &mut World, player: Entity, row: &InvestigationMonsterRow) -> Vec<Candidate> {
    let scripts = world.resource::<SceneScripts>().0.clone();
    let mut found = Vec::new();
    for &group_id in &row.group_id_list {
        let Some((&scene_id, groups)) = scripts
            .iter()
            .find(|(_, groups)| groups.entries.contains_key(&group_id))
        else {
            continue;
        };
        let Some(script) = group_script(world, scene_id, group_id) else {
            continue;
        };
        let entry_area = groups.entries[&group_id].1.area;
        let monsters = script
            .monsters
            .iter()
            .filter(|monster| row.monster_id_list.contains(&monster.monster_id));
        for monster in monsters {
            let area = monster.area_id.or(entry_area);
            let is_area_locked =
                area.is_some_and(|area| !is_area_unlocked(world, player, scene_id, area));
            found.push(Candidate {
                scene_id,
                group_id,
                monster_id: monster.monster_id,
                pos: monster.pos,
                level: monster.level,
                is_alive: is_alive(world, scene_id, group_id, monster.config_id),
                is_area_locked,
            });
        }
    }

    found
}

fn info(candidate: &Candidate) -> InvestigationMonsterInfo {
    InvestigationMonsterInfo {
        is_alive: candidate.is_alive,
        level: candidate.level,
        pos: Some(vector(candidate.pos)),
        is_area_locked: candidate.is_area_locked,
        monster_basic_info: Some(InvestigationMonsterBasicInfo {
            group_id: candidate.group_id.0,
            scene_id: candidate.scene_id.0,
            monster_id: candidate.monster_id.0,
            ..InvestigationMonsterBasicInfo::default()
        }),
        ..InvestigationMonsterInfo::default()
    }
}

/// The 7.2 client reads only `investigation_monster_list`, so every candidate goes in, best first.
fn monster(
    world: &World,
    player: Entity,
    row: &InvestigationMonsterRow,
    mut found: Vec<Candidate>,
) -> InvestigationMonster {
    let scene_id = WorldFacts::of(world, player).scene_id;
    let pos = world
        .get::<PlayerLocation>(player)
        .map_or(Vec3::default(), |location| location.pos);
    best_first(&mut found, scene_id, pos);

    let mut monster = InvestigationMonster {
        id: row.id,
        city_id: row.city_id,
        investigation_monster_list: found.iter().map(info).collect(),
        ..InvestigationMonster::default()
    };
    if let Some(best) = found.first() {
        monster.level = best.level;
        monster.is_alive = best.is_alive;
        monster.pos = Some(vector(best.pos));
        monster.is_area_locked = best.is_area_locked;
        monster.scene_id = best.scene_id.0;
        monster.group_id = best.group_id.0;
        monster.monster_id = best.monster_id.0;
    }
    monster
}

/// Official `onGetInvestigationMonsterReq`.
fn on_get_investigation_monster(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetInvestigationMonsterReq,
) -> GetInvestigationMonsterRsp {
    let data = world.resource::<GameData>().0.clone();
    let rows = data
        .exploration()
        .investigation_monsters
        .iter()
        .filter(|row| req.city_id_list.contains(&row.city_id));

    let mut monster_list = Vec::new();
    for row in rows {
        match investigation::monster_listing(world, ctx.player, row, req.is_for_mark) {
            MonsterListing::Hidden => {}
            MonsterListing::Locked(lock_state) => monster_list.push(InvestigationMonster {
                id: row.id,
                city_id: row.city_id,
                lock_state,
                ..InvestigationMonster::default()
            }),
            MonsterListing::Open => {
                let found = candidates(world, ctx.player, row);
                if found.is_empty() {
                    debug!(
                        "enemy {} has no monster in its group scripts; left out",
                        row.id
                    );
                    continue;
                }
                monster_list.push(monster(world, ctx.player, row, found));
            }
        }
    }

    GetInvestigationMonsterRsp {
        monster_list,
        is_for_mark: req.is_for_mark,
        ..GetInvestigationMonsterRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use open_shen_ecs::persist::WorldRole;
    use open_shen_ecs::world::WorldInit;
    use open_shen_feature_exploration::group_link::{GroupLinks, LinkedBundle};
    use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
    use open_shen_proto::game::GroupLinkAllNotify;
    use open_shen_resources::{
        AbilityTables, AvatarTables, CityRow, DropTables, ExplorationTables, GadgetRow,
        GadgetTables, GroupLinksBundleRow, ItemTables, MonsterRow, MonsterTables, ResourcePack,
        SceneRow, SceneTables, Table, WeaponTables,
    };
    use open_shen_types::{SceneType, UnixMillis, Vec2};
    use open_shen_world_gadget::kill_monster;
    use open_shen_world_group::api::member;
    use open_shen_world_group::group::GroupOrigin;
    use open_shen_world_group::load::{GroupLoadConfig, UnloadReason, load_group, unload_group};
    use open_shen_world_group::scripts::{MemberLevels, RowLevel, load_scene_scripts};
    use open_shen_world_group::vm::ScriptInputs;
    use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
    use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, get_or_spawn_scene_of_kind};

    use super::*;

    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const BIG_WORLD: SceneId = SceneId(3);
    const CAMP: GroupId = GroupId(7);
    /// In no block, so no script names it.
    const UNSCRIPTED: GroupId = GroupId(8);
    const CHEST: GadgetId = GadgetId(70210101);
    const CHEST_CONFIG: ConfigId = ConfigId(3);
    /// 7.2's one `ACTIVATE_ITEM` old id, Mondstadt level 2's inactive wind current.
    const INACTIVE_WIND: GadgetId = GadgetId(70220012);
    const WIND_CONFIG: ConfigId = ConfigId(4);
    /// Holds the camp's block `area`.
    const CAMP_CITY: CityId = CityId(1);
    const HILI: MonsterId = MonsterId(21010101);
    /// In the camp's second suite, which the first load leaves unspawned.
    const LATE_HILI: ConfigId = ConfigId(2);
    const AREA: u32 = 1;
    const CHEST_EXP: u32 = 5;
    const ENEMY_IN_CAMP: u32 = 1;
    const ENEMY_NOWHERE: u32 = 2;
    const CAMP_BUNDLE: u32 = 20160112;

    const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

    const BLOCK_1: &str = "groups = { { id = 7, area = 1, pos = { x = 150, y = 0, z = 150 } } }";

    const CAMP_SCRIPT: &str = r#"
monsters = {
    { config_id = 1, monster_id = 21010101, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 21010101, pos = { x = 160, y = 0, z = 150 }, level = 1 },
}
gadgets = {
    { config_id = 3, gadget_id = 70210101, pos = { x = 151, y = 0, z = 152 }, level = 1,
      explore = { name = "chest", exp = 5 }, area_id = 1 },
    { config_id = 4, gadget_id = 70220012, pos = { x = 155, y = 0, z = 152 }, level = 1 },
}
init_config = { suite = 1 }
suites = {
    { monsters = { 1 }, gadgets = { 3, 4 }, rand_weight = 100 },
    { monsters = { 2 }, rand_weight = 100 },
}
"#;

    fn vision_table() -> VisionTable {
        let spec = |grid_width_m, range_m| VisionSpec {
            grid_width_m,
            range_m,
        };
        VisionTable::from_rows(&[
            (VisionLevel::Normal, spec(100, 250)),
            (VisionLevel::LittleRemote, spec(250, 500)),
            (VisionLevel::Remote, spec(500, 1000)),
            (VisionLevel::Super, spec(1000, 4000)),
            (VisionLevel::Nearby, spec(20, 40)),
            (VisionLevel::SuperNearby, spec(10, 20)),
        ])
        .unwrap()
    }

    fn enemy(id: u32, group_id: GroupId) -> InvestigationMonsterRow {
        InvestigationMonsterRow {
            id,
            city_id: 1,
            monster_id_list: vec![HILI],
            group_id_list: vec![group_id],
            ..InvestigationMonsterRow::default()
        }
    }

    fn pack() -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_ability(AbilityTables::default());
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables::default());
        pack.set_drops(DropTables::default());
        let scene = SceneRow {
            id: BIG_WORLD,
            scene_type: SceneType::World,
            ..SceneRow::default()
        };
        let city = CityRow {
            city_id: CAMP_CITY.0,
            area_id_vec: vec![AREA],
        };
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", vec![scene]).unwrap(),
            cities: Table::from_rows("cities", vec![city]).unwrap(),
            ..SceneTables::default()
        });
        let chest = GadgetRow {
            id: CHEST,
            gadget_type: "Chest".to_owned(),
            ..GadgetRow::default()
        };
        let wind = GadgetRow {
            id: INACTIVE_WIND,
            gadget_type: "AmberWind".to_owned(),
            ..GadgetRow::default()
        };
        pack.set_gadget(GadgetTables {
            gadgets: Table::from_rows("gadgets", vec![chest, wind]).unwrap(),
            ..GadgetTables::default()
        });
        let hili = MonsterRow {
            id: HILI,
            monster_type: "MONSTER_ORDINARY".to_owned(),
            ..MonsterRow::default()
        };
        pack.set_monster(MonsterTables {
            monsters: Table::from_rows("monsters", vec![hili]).unwrap(),
            ..MonsterTables::default()
        });
        let enemies = vec![enemy(ENEMY_IN_CAMP, CAMP), enemy(ENEMY_NOWHERE, UNSCRIPTED)];
        let bundle = GroupLinksBundleRow {
            id: CAMP_BUNDLE,
            group_list: vec![CAMP],
            hint_group: CAMP,
            ..GroupLinksBundleRow::default()
        };
        pack.set_exploration(ExplorationTables {
            investigation_monsters: Table::from_rows("enemies", enemies).unwrap(),
            group_link_bundles: Table::from_rows("bundles", vec![bundle]).unwrap(),
            ..ExplorationTables::default()
        });
        pack
    }

    fn script_cache() -> Arc<ScriptCache> {
        let files = [
            ("Scene/3/scene3.lua", SCENE_3),
            ("Scene/3/scene3_block1.lua", BLOCK_1),
            ("Scene/3/scene3_group7.lua", CAMP_SCRIPT),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ];
        ScriptCache::preload(
            files
                .into_iter()
                .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec())),
        )
    }

    fn scene_scripts(cache: &Arc<ScriptCache>) -> SceneScripts {
        let sandbox = SandboxSpec {
            constants: [
                open_shen_world_group::consts::SANDBOX_TABLES,
                open_shen_world_gadget::SANDBOX_TABLES,
            ]
            .concat(),
        };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let mut levels = MemberLevels::default();
        let normal = RowLevel::Level(VisionLevel::Normal);
        levels.gadgets.insert(CHEST, normal);
        levels.gadgets.insert(INACTIVE_WIND, normal);
        levels.monsters.insert(HILI, normal);
        let config = GroupLoadConfig::default();

        load_scene_scripts(
            &mut startup,
            &[BIG_WORLD],
            &levels,
            &vision_table(),
            &config,
        )
    }

    /// The owner's big world with a guest in it, both in scene 3, and the camp loaded.
    struct Harness {
        world: World,
        registry: Arc<Registry>,
        react: Schedule,
        owner: Entity,
        guest: Entity,
        camp: Entity,
    }

    impl Harness {
        fn new() -> Self {
            let cache = script_cache();
            let scripts = scene_scripts(&cache);
            let inputs = ScriptInputs {
                cache,
                limits: VmLimits::default(),
            };
            let layout = SceneLayout {
                begin: Vec2::new(0.0, 0.0),
                size: Vec2::new(2000.0, 2000.0),
                born_pos: Vec3::ZERO,
                born_rot: Vec3::ZERO,
                die_y: -500.0,
            };

            let mut registrar = Registrar::new();
            registrar.add(open_shen_script_world_gadget::PLUGIN);
            registrar.add(open_shen_feature_exploration::PLUGIN);
            let registry = Arc::new(registrar.finish().unwrap());
            let init = WorldInit {
                owner: OWNER,
                kind: WorldKind::Big,
                seed: 7,
                data: Arc::new(pack()),
                now: UnixMillis(1_700_000_000_000),
            };
            let parts = registry.new_world(&init, &|world| {
                world.insert_resource(vision_table());
                world.insert_resource(inputs.clone());
                world.insert_resource(scripts.clone());
                world.insert_resource(GroupLoadConfig::default());
                world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
            });

            let mut world = parts.world;
            let mut restore = |uid, role| {
                let save = SaveEnvelope::default();
                let player = registry
                    .restore_player(&mut world, uid, &save, role)
                    .unwrap();
                let facts = WorldFacts {
                    scene_id: BIG_WORLD,
                    ..WorldFacts::default()
                };
                world.entity_mut(player).insert(facts);
                player
            };
            let owner = restore(OWNER, WorldRole::Owner);
            let guest = restore(GUEST, WorldRole::Guest);
            let scene =
                get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, SceneKind::BigWorld).unwrap();
            let camp = load_group(&mut world, scene, CAMP, GroupOrigin::Block).unwrap();

            let mut harness = Self {
                world,
                registry,
                react: parts.react,
                owner,
                guest,
                camp,
            };
            harness.settle();
            harness
        }

        fn settle(&mut self) {
            settle(
                &mut self.world,
                self.registry.routes(),
                &mut self.react,
                SettleLimits::default(),
            );
        }

        fn make_camp_a_pattern_group(&mut self) {
            let mut group = self.world.get_mut::<Group>(self.camp).unwrap();
            group.origin = GroupOrigin::Pattern {
                pattern_id: 1,
                parent_quest: 0,
            };
        }

        fn open_chest(&mut self, uid: Uid) {
            let opened = ChestOpened {
                uid,
                gadget_id: CHEST,
                group_id: CAMP,
                config_id: CHEST_CONFIG,
            };
            chest_opened(&mut self.world, &opened);
        }

        fn gather(&mut self, uid: Uid) {
            let event = Gathered {
                uid,
                gadget: Entity::PLACEHOLDER,
                gadget_id: CHEST,
                group_id: CAMP,
                config_id: CHEST_CONFIG,
                item: open_shen_types::ItemId(0),
            };
            gathered(&mut self.world, &event);
        }

        fn camp_gadget(&self, config: ConfigId) -> Option<Entity> {
            member(&self.world, self.camp, MemberKind::Gadget, config)
        }

        fn swap_wind(&mut self, uid: Uid, city_id: CityId) {
            let intent = CityActionRequested {
                uid,
                city_id,
                scene_id: BIG_WORLD,
                old_gadget_id: INACTIVE_WIND.0,
            };
            city_action_requested(&mut self.world, intent);
        }

        fn owner_points(&self) -> Option<u32> {
            explore::area_points(&self.world, self.owner, AREA)
        }

        fn camp_monster_alive(&self, config: ConfigId) -> bool {
            is_alive(&self.world, BIG_WORLD, CAMP, config)
        }

        fn enemies(&mut self) -> Vec<u32> {
            let ctx = HandlerCtx {
                uid: OWNER,
                player: self.owner,
                client_seq: Default::default(),
                sent_ms: None,
            };
            let req = GetInvestigationMonsterReq {
                city_id_list: vec![1],
                ..GetInvestigationMonsterReq::default()
            };
            let rsp = on_get_investigation_monster(&mut self.world, &ctx, req);
            rsp.monster_list.iter().map(|monster| monster.id).collect()
        }
    }

    #[test]
    fn the_owner_opening_a_chest_adds_its_explore_exp_and_a_guest_adds_nothing() {
        let mut harness = Harness::new();

        harness.open_chest(GUEST);
        assert_eq!(harness.owner_points(), None);
        assert_eq!(
            explore::area_points(&harness.world, harness.guest, AREA),
            None
        );

        harness.open_chest(OWNER);
        assert_eq!(harness.owner_points(), Some(CHEST_EXP));
    }

    #[test]
    fn a_guest_joining_the_world_gets_the_owners_group_link_bundles() {
        let mut harness = Harness::new();
        harness.world.insert_resource(group_link_reads());
        let links = GroupLinks {
            bundles: [(CAMP_BUNDLE, LinkedBundle::default())].into(),
            ..GroupLinks::default()
        };
        harness.world.entity_mut(harness.owner).insert(links);
        harness.world.resource_mut::<Outbox>().take();

        let joined = PlayerJoinedWorld {
            host: OWNER,
            uid: GUEST,
        };
        player_joined_world(&mut harness.world, &joined);

        let [sent] = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .try_into()
            .unwrap();
        assert_eq!(sent.to, Recipient::Player(GUEST));
        let notify = GroupLinkAllNotify::try_from(sent.packet).unwrap();
        let bundle = &notify.bundle_list[0];
        assert_eq!(
            (bundle.bundle_id, bundle.scene_id),
            (CAMP_BUNDLE, BIG_WORLD.0)
        );
    }

    #[test]
    fn a_city_action_makes_each_old_gadget_again_and_leaves_the_others() {
        let mut harness = Harness::new();
        let wind = harness.camp_gadget(WIND_CONFIG).unwrap();
        let chest = harness.camp_gadget(CHEST_CONFIG);

        harness.swap_wind(OWNER, CAMP_CITY);

        let remade = harness.camp_gadget(WIND_CONFIG).unwrap();
        assert_ne!(remade, wind);
        assert_eq!(harness.camp_gadget(CHEST_CONFIG), chest);
    }

    #[test]
    fn a_city_action_from_a_guest_or_for_another_city_changes_nothing() {
        let mut harness = Harness::new();
        let wind = harness.camp_gadget(WIND_CONFIG);

        harness.swap_wind(GUEST, CAMP_CITY);
        harness.swap_wind(OWNER, CityId(2));

        assert_eq!(harness.camp_gadget(WIND_CONFIG), wind);
    }

    #[test]
    fn a_pattern_group_adds_points_for_a_gather_but_not_for_a_chest() {
        let mut harness = Harness::new();
        harness.make_camp_a_pattern_group();

        harness.open_chest(OWNER);
        assert_eq!(harness.owner_points(), None);

        harness.gather(OWNER);
        assert_eq!(harness.owner_points(), Some(CHEST_EXP));
    }

    #[test]
    fn a_loaded_groups_unspawned_monster_is_alive_and_a_killed_one_is_not() {
        let mut harness = Harness::new();
        assert!(member(&harness.world, harness.camp, MemberKind::Monster, LATE_HILI).is_none());

        assert!(harness.camp_monster_alive(LATE_HILI));

        let first = member(
            &harness.world,
            harness.camp,
            MemberKind::Monster,
            ConfigId(1),
        );
        kill_monster(&mut harness.world, first.unwrap(), Some(OWNER));
        harness.settle();

        assert!(!harness.camp_monster_alive(ConfigId(1)));
    }

    #[test]
    fn an_enemy_with_no_place_in_any_group_script_is_left_out() {
        let mut harness = Harness::new();

        assert_eq!(harness.enemies(), [ENEMY_IN_CAMP]);
    }

    #[test]
    fn an_enemy_in_an_unloaded_group_stays_listed_after_an_eviction() {
        let mut harness = Harness::new();
        unload_group(&mut harness.world, harness.camp, UnloadReason::OutOfRange);
        harness.settle();
        let cache = harness.world.resource::<ScriptInputs>().cache.clone();
        cache.evict_idle(Duration::ZERO, Instant::now());

        assert_eq!(harness.enemies(), [ENEMY_IN_CAMP]);
    }

    fn at(x: f32, scene: u32, is_alive: bool, is_area_locked: bool) -> Candidate {
        Candidate {
            scene_id: SceneId(scene),
            group_id: GroupId(1),
            monster_id: MonsterId(21010101),
            pos: Vec3 { x, y: 0.0, z: 0.0 },
            level: 1,
            is_alive,
            is_area_locked,
        }
    }

    fn order(mut candidates: Vec<Candidate>) -> Vec<f32> {
        best_first(&mut candidates, SceneId(3), Vec3::default());
        candidates.iter().map(|candidate| candidate.pos.x).collect()
    }

    #[test]
    fn a_live_enemy_beats_a_dead_one_wherever_it_stands() {
        let dead_here = at(1.0, 3, false, false);
        let alive_locked_away = at(900.0, 5, true, true);

        assert_eq!(order(vec![dead_here, alive_locked_away]), [900.0, 1.0]);
    }

    #[test]
    fn an_unlocked_area_then_this_scene_then_distance_break_ties() {
        let locked = at(1.0, 3, true, true);
        let elsewhere = at(2.0, 5, true, false);
        let far = at(30.0, 3, true, false);
        let near = at(20.0, 3, true, false);

        assert_eq!(
            order(vec![locked, elsewhere, far, near]),
            [20.0, 30.0, 2.0, 1.0]
        );
    }

    #[test]
    fn a_city_level_reaches_quests_as_a_step_up_from_the_level_before() {
        let changed = CityLevelChanged {
            uid: OWNER,
            city_id: CityId(1),
            level: 3,
        };

        let up = QuestTrigger::CityLevelUp {
            city_id: 1,
            last_level: 2,
            level: 3,
        };
        assert_eq!(city_level_trigger(&changed), up);
    }
}
