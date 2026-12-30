//! World events into quest triggers and daily progress, and the quest's world reads and intents.

mod avatar_switch;
pub(super) mod entity;
pub(super) mod exec;
pub(super) mod rand_task;
pub(super) mod transmit;
pub(super) mod vehicle;

use open_shen_ecs::prelude::*;
#[cfg(feature = "feature-gcg")]
use open_shen_feature_gcg::progress::{self, GcgExpOverflowed};
use open_shen_player_core::avatar::AvatarDepots;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_quest::daily::{self, DailyEvent, PointSource};
use open_shen_player_quest::intent::{self, RegisterQuestSceneRange, UnregisterQuestSceneRange};
use open_shen_player_quest::{
    Entered, PendingRewindMove, QuestTrigger, WorldReads, end_place_loan, take_rewind_move, trigger,
};
use open_shen_proto::game::EnterType;
use open_shen_resources::{AvatarTables, SceneTables};
use open_shen_types::{
    ConfigId, DungeonId, EntityId, GadgetId, GroupId, LifeState, MainQuestId, SceneId, SceneType,
    SkillId, Uid, Vec3,
};
use open_shen_world_ability::{AvatarSkillStarted, PlayerTrainCalled};
use open_shen_world_combat::{Life, SkillSucceeded};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonScene, DungeonSettled, DungeonStatueClaimed, dungeon_of,
};
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::gadget::state::{GadgetStateChanged, gadget_state};
use open_shen_world_gadget::interact::{GadgetInteracted, InteractKind};
use open_shen_world_gadget::monster::death::MonsterDied;
use open_shen_world_gadget::vehicle::{VehicleEntered, VehicleExitHooks, VehicleExited, riding};
use open_shen_world_gadget::{Gadget, GadgetDied};
use open_shen_world_group::api::{find_active_group, find_group, member};
use open_shen_world_group::challenge::{ChallengeFinished, ChallengeResult};
use open_shen_world_group::event::{
    GroupMonstersCleared, GroupTriggerFired, PlayerEnteredRegion, RegionMove,
};
use open_shen_world_group::group::{
    FromGroup, Group, GroupKey, GroupOrigin, MemberKind, PatternGroupIndex,
};
use open_shen_world_group::region::RegionMembers;
use open_shen_world_group::scripts::SceneScripts;
#[cfg(feature = "world-play")]
use open_shen_world_play::SealBattleEnded;
use open_shen_world_scene::enter::{ScenePresence, is_entering, set_return_location};
use open_shen_world_scene::events::{
    CrossedShooterPlace, EnteredScene, GameHourPassed, GameTimeChanged, LeftQuestSceneRange,
    LeftScene, LevelTagChanged, ReachedQuestPlace, TransferFinished,
};
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::location::{
    PlayerLocation, QuestSceneRange, RangeEdge, SavedPresence, register_quest_scene_range,
    unregister_quest_scene_range,
};
use open_shen_world_scene::scene::{dummy_point, scene_entity};
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::time::game_minutes;
use open_shen_world_scene::world::{SceneLocation, WorldState, owned_world, owned_world_mut};
use tracing::debug;

/// Pattern groups live only in the main world scene.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| world.insert_resource(world_reads()));

    r.on_player(PlayerPhase::Login, resume_at_rewind_move);

    r.on_event(entered_scene);
    r.on_event(transfer_finished);
    r.on_event(left_quest_scene_range);
    r.on_event(reached_quest_place);
    r.on_event(crossed_shooter_place);
    r.on_event(left_scene);
    r.on_event(gadget_state_changed);
    r.on_event(group_trigger_fired);
    r.on_event(group_monsters_cleared);
    r.on_event(monster_died);
    r.on_event(gadget_died);
    r.on_event(gadget_interacted);
    r.on_event(vehicle_entered);
    r.on_event(player_train_called);
    r.on_event(chest_opened);
    r.on_event(challenge_finished);
    r.on_event(level_tag_changed);
    r.on_event(player_entered_region);
    r.on_event(game_hour_passed);
    r.on_event(game_time_changed);
    r.on_event(skill_succeeded);
    r.on_event(avatar_skill_started);
    r.on_event(dungeon_settled);
    r.on_event(dungeon_statue_claimed);

    r.on_intent(register_scene_range);
    r.on_intent(unregister_scene_range);
    if r.has(open_shen_world_ability::PLUGIN.name) {
        avatar_switch::register(r);
    }
}

#[cfg(feature = "world-play")]
pub(super) fn register_play(r: &mut Registrar) {
    r.on_event(seal_battle_ended);
}

pub(super) fn register_gadget(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<VehicleExitHooks>();
        hooks.0.push(vehicle_left);
    });
}

/// The card game's exp overflow accepts and the level read their cond takes.
#[cfg(feature = "feature-gcg")]
pub(super) fn register_gcg(r: &mut Registrar) {
    r.on_event(gcg_exp_overflowed);
    r.init_world(|world, _| {
        let mut reads = WorldReads::of(world);
        reads.gcg_exp_overflow = progress::exp_overflow;
        world.insert_resource(reads);
    });
}

fn world_reads() -> WorldReads {
    WorldReads {
        location,
        cur_scene,
        level_tags,
        gadget_state: group_gadget_state,
        game_minutes: |world| Some(game_minutes(world)),
        group_scene,
        group_pos,
        cur_avatar_on_scene: super::avatar::equip::cur_avatar_on_scene,
        cur_avatar_dead,
        reaches_group: exec::reaches_group,
        cur_dungeon,
        dummy_point: dummy_point_pos,
        own_world: exec::own_world,
        cur_vehicle,
        in_group_region,
        talk_gadget,
        // The exploration, activity and craft seams and `register_gcg` add leaf reads after this.
        ..WorldReads::default()
    }
}

/// A gadget of the player's scene.
///
/// One off any group reads 0 and 0.
fn talk_gadget(world: &World, player: Entity, entity_id: EntityId) -> Option<(GroupId, ConfigId)> {
    let presence = world.get::<ScenePresence>(player)?;
    let entity = entity_by_id(world, presence.scene, entity_id)?;
    world.get::<Gadget>(entity)?;

    let from = world.get::<FromGroup>(entity);

    Some(from.map_or((GroupId(0), ConfigId(0)), |from| {
        (from.group_id, from.config_id)
    }))
}

/// A rollback quest defers its move while the current avatar is not alive.
fn cur_avatar_dead(world: &World, player: Entity) -> bool {
    let life = current_avatar(world, player).and_then(|avatar| world.get::<Life>(avatar));
    life.is_some_and(|life| life.state != LifeState::Alive)
}

/// Logs in at a pending rollback move, when it is in the player's own world.
fn resume_at_rewind_move(world: &mut World, player: Entity) {
    let Some(rewind) = take_rewind_move(world, player) else {
        return;
    };

    let owner = world.resource::<WorldState>().owner;
    let own = world
        .get::<PlayerUid>(player)
        .is_some_and(|uid| uid.0 == owner);
    let data = world.resource::<GameData>().0.clone();
    let scene_type = data
        .scene()
        .scenes
        .get(rewind.scene_id)
        .map(|row| row.scene_type);

    match scene_type {
        Some(SceneType::World) if own => {
            set_return_location(world, player, rewind.scene_id, rewind.pos, rewind.rot);
        }
        Some(SceneType::Room) if own => log_in_at_room(world, player, rewind),
        _ => {
            let scene_id = rewind.scene_id;
            debug!("{player} logs in without the rewind move to scene {scene_id}: not its own");
        }
    }
}

/// Not a return location: one naming a room outlives the stay, so later logins land there again.
fn log_in_at_room(world: &mut World, player: Entity, rewind: PendingRewindMove) {
    let mut saved = world
        .get::<SavedPresence>(player)
        .copied()
        .unwrap_or_default();
    saved.cur_scene = Some(rewind.scene_id);
    saved.resume_at_prev = false;
    world.entity_mut(player).insert(saved);

    let location = SceneLocation {
        pos: rewind.pos,
        rot: rewind.rot,
        last_valid_pos: rewind.pos,
        last_valid_rot: rewind.rot,
    };

    let Some(mut owned) = owned_world_mut(world) else {
        return;
    };
    let room = owned.scenes.entry(rewind.scene_id).or_default();
    room.owner_location = Some(location);
}

fn cur_vehicle(world: &World, player: Entity) -> Option<GadgetId> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let (vehicle, _) = riding(world, uid)?;

    world.get::<Gadget>(vehicle).map(|gadget| gadget.gadget_id)
}

fn cur_dungeon(world: &World, player: Entity) -> Option<DungeonId> {
    let scene = dungeon_of(world, player)?;
    world
        .get::<DungeonScene>(scene)
        .map(|dungeon| dungeon.def.id)
}

fn dummy_point_pos(world: &World, scene_id: SceneId, name: &str) -> Option<Vec3> {
    dummy_point(world, scene_id, name).map(|point| point.pos)
}

/// Every scene's scripts are loaded at startup, so this answers for unloaded groups too.
pub(super) fn group_scene(world: &World, group_id: GroupId) -> Option<SceneId> {
    let scripts = world.get_resource::<SceneScripts>()?;
    let mut scenes = scripts.0.iter();
    let (&scene_id, _) = scenes.find(|(_, groups)| groups.entries.contains_key(&group_id))?;

    Some(scene_id)
}

fn group_pos(world: &World, group_id: GroupId) -> Option<Vec3> {
    let scripts = world.get_resource::<SceneScripts>()?;
    let mut scenes = scripts.0.values();
    let (_, entry) = scenes.find_map(|groups| groups.entries.get(&group_id))?;

    Some(entry.pos)
}

/// For seam code outside this file.
///
/// A world without the quest plugin has no `WorldReads`.
pub(super) fn raise(world: &mut World, player: Entity, quest_trigger: QuestTrigger) {
    if world.contains_resource::<WorldReads>() {
        trigger(world, player, quest_trigger);
    }
}

fn to_player(world: &mut World, uid: Uid, quest_trigger: QuestTrigger) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    trigger(world, player, quest_trigger);
}

/// The world owner hears the scene's group and gadget events.
fn to_owner(world: &mut World, quest_trigger: QuestTrigger) {
    let owner = world.resource::<WorldOwner>().uid;
    to_player(world, owner, quest_trigger);
}

/// Only the owner's own big world, room or home is theirs.
fn enter_trigger(event: &EnteredScene) -> QuestTrigger {
    let own = event.owner_uid == event.uid;
    let kind = match event.kind {
        SceneKind::BigWorld if own => Entered::MyWorld,
        SceneKind::Room if own => Entered::MyRoom,
        SceneKind::HomeWorld if own => Entered::MyHomeWorld,
        _ => Entered::Other,
    };

    QuestTrigger::EnterScene { scene_id: event.scene_id, kind }
}

fn entered_scene(world: &mut World, event: &EnteredScene) {
    to_player(world, event.uid, enter_trigger(event));

    if !enters_dungeon(event) {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    if let Some(dungeon_id) = cur_dungeon(world, player) {
        trigger(world, player, QuestTrigger::EnterDungeon { dungeon_id });
    }
}

/// Same-scene entries raise no `EnteredScene`, so this is all the quest hears of one.
fn transfer_finished(world: &mut World, event: &TransferFinished) {
    let scene_id = event.scene_id;
    to_player(
        world,
        event.uid,
        QuestTrigger::TransferFinished { scene_id },
    );
}

/// Only an entry of type `ENTER_DUNGEON` into a dungeon scene counts.
fn enters_dungeon(event: &EnteredScene) -> bool {
    event.kind == SceneKind::Dungeon && event.enter_type == EnterType::ENTER_DUNGEON
}

/// Success finishes the dungeon for each player, anything else fails it.
fn dungeon_settled(world: &mut World, event: &DungeonSettled) {
    let dungeon_id = event.dungeon_id;
    let settled = match event.result.outcome {
        DungeonOutcome::Success => QuestTrigger::FinishDungeon { dungeon_id },
        DungeonOutcome::Fail(_) | DungeonOutcome::Cancel => {
            QuestTrigger::FailDungeon { dungeon_id }
        }
    };

    for player in &event.players {
        to_player(world, player.uid, settled);
    }
}

/// To the player whose claim went through.
fn dungeon_statue_claimed(world: &mut World, event: &DungeonStatueClaimed) {
    let dungeon_id = event.dungeon_id;
    to_player(
        world,
        event.uid,
        QuestTrigger::DungeonOpenStatue { dungeon_id },
    );
}

/// Any skill but the normal attack counts.
fn skill_succeeded(world: &mut World, event: &SkillSucceeded) {
    let data = world.resource::<GameData>().0.clone();
    let depots = world.get::<AvatarDepots>(event.caster);
    if first_skill(data.avatar(), depots) == Some(event.skill_id) {
        return;
    }

    let skill_id = event.skill_id;
    to_player(world, event.uid, QuestTrigger::Skill { skill_id });
}

/// The current depot's first skill.
fn first_skill(tables: &AvatarTables, depots: Option<&AvatarDepots>) -> Option<SkillId> {
    let depot = tables.skill_depots.get(depots?.current)?;
    depot.skills.first().copied()
}

/// To the avatar's owner.
fn avatar_skill_started(world: &mut World, event: &AvatarSkillStarted) {
    let Some((player, _)) = owner_of(world, event.avatar) else {
        return;
    };
    let skill_id = event.skill_id;
    trigger(world, player, QuestTrigger::Skill { skill_id });
}

/// To the battle's starter only.
#[cfg(feature = "world-play")]
fn seal_battle_ended(world: &mut World, event: &SealBattleEnded) {
    let ended = QuestTrigger::SealBattle {
        scene_id: event.scene_id,
        group_id: event.group_id,
        config_id: event.config_id,
        win: event.win,
    };
    to_player(world, event.uid, ended);
}

#[cfg(feature = "feature-gcg")]
fn gcg_exp_overflowed(world: &mut World, event: &GcgExpOverflowed) {
    to_player(world, event.uid, QuestTrigger::GcgExpOverflow);
}

fn left_quest_scene_range(world: &mut World, event: &LeftQuestSceneRange) {
    let left = QuestTrigger::LeaveQuestSceneRange { quest: event.quest };
    to_player(world, event.uid, left);
}

fn reached_quest_place(world: &mut World, event: &ReachedQuestPlace) {
    let reached = QuestTrigger::ReachQuestPlace { quest: event.quest };
    to_player(world, event.uid, reached);
}

fn crossed_shooter_place(world: &mut World, event: &CrossedShooterPlace) {
    let crossed = QuestTrigger::CrossShooterPlace { quest: event.quest };
    to_player(world, event.uid, crossed);
}

fn left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        end_place_loan(world, player);
    }
}

/// Group gadgets only, since the trigger names a group and a config.
fn gadget_state_changed(world: &mut World, event: &GadgetStateChanged) {
    if event.group_id == GroupId(0) {
        return;
    }
    let changed = QuestTrigger::GadgetState {
        group_id: event.group_id,
        config_id: event.config_id,
        state: event.new,
    };
    to_owner(world, changed);
}

/// To the player of the avatar that set the trigger off.
fn group_trigger_fired(world: &mut World, event: &GroupTriggerFired) {
    let Some(uid) = event.uid else {
        return;
    };

    let Some(fired) = fired_trigger(world.resource::<GameData>().0.scene(), event) else {
        return;
    };
    to_player(world, uid, fired);
}

/// The trigger's contents name the excel id.
///
/// A trigger without one raises nothing.
fn fired_trigger(scene: &SceneTables, event: &GroupTriggerFired) -> Option<QuestTrigger> {
    let trigger_id = scene.trigger_id(event.scene_id, event.group_id, &event.trigger_name)?;
    Some(QuestTrigger::GroupTrigger { trigger_id })
}

/// Raises the group's id, then the main world's pattern group holding it.
fn group_monsters_cleared(world: &mut World, event: &GroupMonstersCleared) {
    let cleared = QuestTrigger::GroupCleared { group_id: event.group_id };
    to_owner(world, cleared);

    let Some(GroupOrigin::Pattern { pattern_id, parent_quest }) =
        main_world_pattern(world, event.group_id)
    else {
        return;
    };
    let parent_quest = MainQuestId(parent_quest);
    to_owner(
        world,
        QuestTrigger::PatternGroupCleared { pattern_id, parent_quest },
    );
}

/// The main world scene's pattern group, whichever scene cleared the id.
fn main_world_pattern(world: &World, group: GroupId) -> Option<GroupOrigin> {
    let scene = scene_entity(world, MAIN_WORLD_SCENE)?;
    let key = GroupKey { scene, group };
    let found = world.resource::<PatternGroupIndex>().get(key)?;

    Some(world.get::<Group>(found)?.origin)
}

/// `KillMonster` to the killer's player, `MonsterDie` to the owner.
fn monster_died(world: &mut World, event: &MonsterDied) {
    let monster_id = event.monster_id;
    if let Some(killer) = event.killer {
        to_player(world, killer, QuestTrigger::KillMonster { monster_id });
    }

    to_owner(world, QuestTrigger::MonsterDie { monster_id });

    let daily = DailyEvent::Monster {
        monster_id,
        config_id: event.config_id,
        group_id: event.group_id,
    };

    daily_to_owner(world, daily);
}

/// The scene owner hears every gadget's death by its gadget id.
fn gadget_died(world: &mut World, event: &GadgetDied) {
    let gadget_id = event.gadget_id;
    to_owner(world, QuestTrigger::GadgetDestroyed { gadget_id });
    let daily = DailyEvent::Gadget {
        gadget_id,
        config_id: event.config_id,
        group_id: event.group_id,
    };

    daily_to_owner(world, daily);
}

/// Only a quest gadget raises it, to its user.
fn gadget_interacted(world: &mut World, event: &GadgetInteracted) {
    if event.kind != InteractKind::QuestGadget {
        return;
    }
    let gadget_id = event.gadget_id;
    to_player(world, event.uid, QuestTrigger::InteractGadget { gadget_id });
}

fn player_train_called(world: &mut World, event: &PlayerTrainCalled) {
    to_player(world, event.uid, QuestTrigger::PlayerTrainCalled);
}

fn vehicle_entered(world: &mut World, event: &VehicleEntered) {
    let gadget_id = event.gadget_id;
    to_player(world, event.uid, QuestTrigger::EnterVehicle { gadget_id });
}

/// World-gadget's exit hook.
///
/// It runs inside `exit`, before a leaving rider's save.
fn vehicle_left(world: &mut World, event: &VehicleExited) {
    let gadget_id = event.gadget_id;
    to_player(world, event.uid, QuestTrigger::LeaveVehicle { gadget_id });
}

/// The scene owner's commissions count.
fn daily_to_owner(world: &mut World, event: DailyEvent) {
    let owner = world.resource::<WorldOwner>().uid;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    daily::on_event(world, player, event);
}

/// The owner's commissions and quests count the chest.
///
/// The opener earns its encounter points.
fn chest_opened(world: &mut World, event: &ChestOpened) {
    let daily = DailyEvent::Chest {
        config_id: event.config_id,
        group_id: event.group_id,
    };

    daily_to_owner(world, daily);

    let Some(opener) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    daily::earn_attendance(world, opener, PointSource::Chest(event.gadget_id));

    let scene_id = WorldFacts::of(world, opener).scene_id;
    let opened = QuestTrigger::ChestOpened {
        scene_id,
        gadget_id: event.gadget_id,
        area_id: group_area(world, scene_id, event.group_id).unwrap_or(0),
    };
    to_owner(world, opened);
}

/// The group's block entry area, not the gadget's own.
fn group_area(world: &World, scene_id: SceneId, group_id: GroupId) -> Option<u32> {
    let scene = scene_entity(world, scene_id)?;
    world
        .get::<Group>(find_group(world, scene, group_id)?)?
        .entry
        .area
}

fn challenge_finished(world: &mut World, event: &ChallengeFinished) {
    if event.result != ChallengeResult::Success {
        return;
    }
    let daily = DailyEvent::Challenge {
        challenge_id: event.challenge_id.0,
        group_id: event.group_id,
    };
    daily_to_owner(world, daily);
}

/// Leaving a region accepts nothing.
fn player_entered_region(world: &mut World, event: &PlayerEnteredRegion) {
    if event.movement != RegionMove::Enter {
        return;
    }
    let entered = QuestTrigger::EnterRegion {
        group_id: event.group_id,
        region_config_id: event.region_config_id,
    };
    to_player(world, event.uid, entered);
}

/// The current avatar stands in the region of the group active in the player's scene.
fn in_group_region(world: &World, player: Entity, group_id: GroupId, config_id: ConfigId) -> bool {
    let Some(presence) = world.get::<ScenePresence>(player) else {
        return false;
    };

    let Some(group) = find_active_group(world, presence.scene, group_id) else {
        return false;
    };

    let (Some(region), Some(avatar)) = (
        member(world, group, MemberKind::Region, config_id),
        current_avatar(world, player),
    ) else {
        return false;
    };

    world
        .get::<RegionMembers>(region)
        .is_some_and(|members| members.iter().any(|inside| inside == avatar))
}

fn level_tag_changed(world: &mut World, event: &LevelTagChanged) {
    let level_tag = event.added.0;
    to_owner(world, QuestTrigger::LevelTag { level_tag });
}

/// Reads the game minutes, since the event's hour alone has no day.
fn game_hour_passed(world: &mut World, event: &GameHourPassed) {
    let minutes = game_minutes(world);
    to_player(world, event.owner, QuestTrigger::GameTime { minutes });
}

/// Raises the new time when it is set.
fn game_time_changed(world: &mut World, event: &GameTimeChanged) {
    let minutes = event.minutes;
    to_player(world, event.owner, QuestTrigger::GameTime { minutes });
}

/// No scene and a running transfer both read as nowhere.
fn location(world: &World, player: Entity) -> Option<(SceneId, Vec3)> {
    let presence = world.get::<ScenePresence>(player)?;
    if is_entering(world, player) {
        return None;
    }
    let pos = world.get::<PlayerLocation>(player)?.pos;

    Some((presence.scene_id, pos))
}

/// An unanswered entry keeps the presence, and a goto keeps it throughout.
fn cur_scene(world: &World, player: Entity) -> Option<SceneId> {
    world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id)
}

/// The owner's level tags that belong to the player's scene.
fn level_tags(world: &World, player: Entity) -> Vec<u32> {
    let (Some(presence), Some(owned)) = (world.get::<ScenePresence>(player), owned_world(world))
    else {
        return Vec::new();
    };

    let data = &world.resource::<GameData>().0;
    let rows = &data.scene().level_tags;

    owned
        .level_tags
        .iter()
        .filter(|tag| {
            rows.get(tag.0)
                .is_some_and(|row| row.scene_id == presence.scene_id)
        })
        .map(|tag| tag.0)
        .collect()
}

/// Reads the active group in the scene the group's script belongs to.
fn group_gadget_state(world: &World, group_id: GroupId, config_id: ConfigId) -> Option<u32> {
    let scene = scene_entity(world, group_scene(world, group_id)?)?;
    let group = find_active_group(world, scene, group_id)?;
    let gadget = member(world, group, MemberKind::Gadget, config_id)?;

    gadget_state(world, gadget)
}

fn register_scene_range(world: &mut World, intent: RegisterQuestSceneRange) {
    let edge = match intent.edge {
        intent::RangeEdge::Leave => RangeEdge::Leave,
        intent::RangeEdge::Reach => RangeEdge::Reach,
        intent::RangeEdge::LeaveShooterPlace => RangeEdge::LeaveShooterPlace,
        intent::RangeEdge::ReachShooterPlace => RangeEdge::ReachShooterPlace,
    };
    let range = QuestSceneRange {
        quest: intent.quest,
        edge,
        scene_id: intent.scene_id,
        center: intent.center,
        radius_m: intent.radius,
    };
    register_quest_scene_range(world, intent.uid, range);
}

fn unregister_scene_range(world: &mut World, intent: UnregisterQuestSceneRange) {
    unregister_quest_scene_range(world, intent.uid, intent.quest);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_resources::{AvatarSkillDepotRow, Table, TriggerRow};
    use open_shen_types::{QuestId, SkillDepotId};
    use open_shen_world_scene::scene::{DummyPoint, SceneDummyPoints};

    use super::*;

    #[test]
    fn the_normal_attack_is_the_current_depot_s_first_skill() {
        let wind = AvatarSkillDepotRow {
            id: SkillDepotId(504),
            skills: vec![SkillId(100543), SkillId(10067)],
            energy_skill: SkillId(10068),
            ..AvatarSkillDepotRow::default()
        };

        let empty = AvatarSkillDepotRow {
            id: SkillDepotId(501),
            ..AvatarSkillDepotRow::default()
        };

        let tables = AvatarTables {
            skill_depots: Table::from_rows("depots", vec![empty, wind]).unwrap(),
            ..AvatarTables::default()
        };

        let on = |depot| AvatarDepots {
            current: SkillDepotId(depot),
            depots: BTreeMap::new(),
        };

        assert_eq!(first_skill(&tables, Some(&on(504))), Some(SkillId(100543)));
        assert_eq!(first_skill(&tables, Some(&on(501))), None);
        assert_eq!(first_skill(&tables, None), None);
    }

    fn entered(kind: SceneKind, owner: u32) -> EnteredScene {
        EnteredScene {
            uid: Uid(10001),
            scene_id: SceneId(3),
            kind,
            owner_uid: Uid(owner),
            enter_type: EnterType::ENTER_JUMP,
        }
    }

    #[test]
    fn only_an_enter_dungeon_entry_into_a_dungeon_raises_the_dungeon_content() {
        let raises = |kind, enter_type| {
            let event = EnteredScene { enter_type, ..entered(kind, 10001) };
            enters_dungeon(&event)
        };

        assert!(raises(SceneKind::Dungeon, EnterType::ENTER_DUNGEON));
        assert!(!raises(SceneKind::Dungeon, EnterType::ENTER_SELF));
        assert!(!raises(SceneKind::Dungeon, EnterType::ENTER_GOTO));
        assert!(!raises(SceneKind::BigWorld, EnterType::ENTER_DUNGEON));
    }

    fn kind_of(event: &EnteredScene) -> Entered {
        let QuestTrigger::EnterScene { kind, .. } = enter_trigger(event) else {
            panic!("not an enter trigger");
        };
        kind
    }

    #[test]
    fn a_login_resumes_at_a_pending_big_world_rewind_point() {
        use open_shen_player_quest::PendingRewindMove;
        use open_shen_world_scene::movement::location::SavedPresence;

        use crate::coop::testing::{self, HOST};

        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let rewind = PendingRewindMove {
            scene_id: SceneId(3),
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };

        world.entity_mut(host).insert(rewind);

        resume_at_rewind_move(&mut world, host);

        let saved = world.get::<SavedPresence>(host).copied().unwrap();
        assert_eq!(saved.prev_scene, Some(SceneId(3)));
        assert_eq!((saved.prev_pos, saved.prev_rot), (rewind.pos, rewind.rot));
        assert!(saved.resume_at_prev);
        assert!(world.get::<PendingRewindMove>(host).is_none());

        let dungeon = PendingRewindMove { scene_id: SceneId(1001), ..rewind };
        world
            .entity_mut(host)
            .insert((dungeon, SavedPresence::default()));
        resume_at_rewind_move(&mut world, host);
        assert_eq!(world.get::<SavedPresence>(host).unwrap().prev_scene, None);
        assert!(world.get::<PendingRewindMove>(host).is_none());
    }

    #[test]
    fn a_login_enters_a_pending_room_rewind_point_keeping_the_return_location() {
        use open_shen_resources::SceneRow;
        use open_shen_world_scene::enter::{Resolved, TransferDest, resolve};

        use crate::coop::testing::{self, HOST};
        use crate::runtime::testing::fixture_pack;

        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let row = |id, scene_type| SceneRow { id: SceneId(id), scene_type, ..SceneRow::default() };
        let rows = vec![row(3, SceneType::World), row(1005, SceneType::Room)];
        let scenes = SceneTables {
            scenes: Table::from_rows("scenes", rows).unwrap(),
            ..SceneTables::default()
        };

        let mut pack = fixture_pack();
        pack.set_scene(scenes);
        world.resource_mut::<GameData>().0 = Arc::new(pack);

        let left_at = SavedPresence {
            cur_scene: Some(SceneId(3)),
            prev_scene: Some(SceneId(3)),
            prev_pos: Vec3::new(7.0, 8.0, 9.0),
            prev_rot: Vec3::ZERO,
            resume_at_prev: true,
        };

        let rewind = PendingRewindMove {
            scene_id: SceneId(1005),
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };

        world.entity_mut(host).insert((left_at, rewind));

        resume_at_rewind_move(&mut world, host);

        let saved = world.get::<SavedPresence>(host).copied().unwrap();
        assert_eq!(saved.cur_scene, Some(SceneId(1005)));
        assert!(!saved.resume_at_prev);
        assert_eq!(saved.prev_scene, left_at.prev_scene);
        assert_eq!(saved.prev_pos, left_at.prev_pos);
        assert!(world.get::<PendingRewindMove>(host).is_none());
        let Ok(Resolved::Here(dest)) = resolve(&world, host, &TransferDest::Resume) else {
            panic!("the login entry did not resolve in this world");
        };

        assert_eq!(
            (dest.scene_id, dest.pos, dest.rot),
            (SceneId(1005), rewind.pos, rewind.rot)
        );
    }

    /// A live rewind step whose share config holds an avatar point at `pos` in `scene_id`.
    struct Rewind {
        main: MainQuestId,
        step: QuestId,
        scene_id: SceneId,
        pos: Vec3,
    }

    const ROOM_1005_PLAYER_POS: Vec3 = Vec3::new(-4.254, -0.4, 46.142);

    fn main_375_in_room_1005() -> Rewind {
        Rewind {
            main: MainQuestId(375),
            step: QuestId(37503),
            scene_id: SceneId(1005),
            pos: ROOM_1005_PLAYER_POS,
        }
    }

    /// Logs the owner in, saved in Mondstadt with every step live, as the login entry heads.
    fn login_entry_with(rewinds: &[Rewind]) -> (SceneId, Vec3) {
        use open_shen_ecs::prelude::{Registrar, Registry, SaveEnvelope, WorldRole};
        use open_shen_player_quest::scripts::{
            AvatarScript, ParentQuestScript, Placement, QuestScript, ScriptPoint,
        };

        use open_shen_player_quest::{Gate, QuestScripts, force_accept};
        use open_shen_resources::{MainQuestRow, QuestTables, SceneRow, SubQuestRow};
        use open_shen_world_scene::enter::{
            Entering, LoginEnter, LoginEnterKind, begin_login_enter,
        };

        use crate::coop::testing::{self, HOST};
        use crate::runtime::testing::{LEVEL, fixture_pack};

        let mondstadt = Vec3::new(2010.0, 203.7, -880.0);

        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_player_quest::PLUGIN);
        registrar.add(crate::coop::plugin());
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry: Arc<Registry> = Arc::new(registrar.finish().unwrap());

        let row = |id, scene_type| SceneRow { id: SceneId(id), scene_type, ..SceneRow::default() };
        let scenes = vec![row(3, SceneType::World), row(1005, SceneType::Room)];
        let subs = rewinds.iter().map(|rewind| SubQuestRow {
            id: rewind.step,
            main: rewind.main,
            is_rewind: true,
            ..SubQuestRow::default()
        });

        let mains = rewinds
            .iter()
            .map(|rewind| MainQuestRow { id: rewind.main, ..MainQuestRow::default() });
        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            ..SceneTables::default()
        });
        pack.set_quest(QuestTables::new(
            Table::from_rows("mains", mains.collect()).unwrap(),
            Table::from_rows("subs", subs.collect()).unwrap(),
            Table::default(),
            Table::default(),
        ));

        let parents = rewinds.iter().map(|rewind| {
            let point = ScriptPoint {
                scene_id: rewind.scene_id,
                name: rewind.step.to_string().into(),
                placed: None,
            };
            let avatar = AvatarScript { point, offline_dungeon_id: DungeonId(0) };
            let script = QuestScript { avatar: Some(avatar), ..QuestScript::default() };
            let parent = ParentQuestScript {
                rewind: [(rewind.step, script)].into(),
                ..ParentQuestScript::default()
            };
            (rewind.main, parent)
        });

        let (scripts, _) = QuestScripts::resolve(parents.collect(), |scene_id, name| {
            let rewind = rewinds
                .iter()
                .find(|rewind| rewind.scene_id == scene_id && rewind.step.to_string() == name)?;
            Some(Placement { pos: rewind.pos, rot: Vec3::ZERO })
        });

        let mut world = testing::world(&registry, HOST);
        world.resource_mut::<GameData>().0 = Arc::new(pack);
        world.insert_resource(scripts);

        let envelope = SaveEnvelope::default();
        let host = registry
            .restore_player(&mut world, HOST, &envelope, WorldRole::Owner)
            .unwrap();
        for rewind in rewinds {
            force_accept(&mut world, host, rewind.step, Gate::Skip).unwrap();
        }

        let logged_out = SavedPresence {
            cur_scene: Some(SceneId(3)),
            ..SavedPresence::default()
        };

        world.entity_mut(host).insert(logged_out);
        let location = SceneLocation {
            pos: mondstadt,
            rot: Vec3::ZERO,
            last_valid_pos: mondstadt,
            last_valid_rot: Vec3::ZERO,
        };

        let mut owned = owned_world_mut(&mut world).unwrap();
        owned.scenes.entry(SceneId(3)).or_default().owner_location = Some(location);

        registry.run_player_hooks(&mut world, PlayerPhase::Login, host);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        begin_login_enter(&mut world, host, login).unwrap();

        let dest = world.get::<Entering>(host).unwrap().dest;

        (dest.scene_id, dest.pos)
    }

    #[test]
    fn the_login_rollback_enters_the_rewind_steps_room_point_not_the_saved_spot() {
        let entry = login_entry_with(&[main_375_in_room_1005()]);

        assert_eq!(entry, (SceneId(1005), ROOM_1005_PLAYER_POS));
    }

    /// The mains are walked in id order, and the first move is kept.
    #[test]
    fn a_lower_mains_rewind_point_takes_the_login_before_a_later_mains_room_point() {
        let rewind_351 = Vec3::new(2739.658, 194.6, -1711.08);
        let main_351 = Rewind {
            main: MainQuestId(351),
            step: QuestId(35100),
            scene_id: SceneId(3),
            pos: rewind_351,
        };

        let entry = login_entry_with(&[main_375_in_room_1005(), main_351]);

        assert_eq!(entry, (SceneId(3), rewind_351));
    }

    #[test]
    fn the_dummy_point_read_finds_the_scenes_named_point() {
        let mut world = World::new();
        let point = DummyPoint {
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };

        let points = [(Arc::from("Q10101BookRoute2"), point)].into();
        world.insert_resource(SceneDummyPoints(Arc::new([(SceneId(3), points)].into())));
        let read = world_reads().dummy_point;

        assert_eq!(
            read(&world, SceneId(3), "Q10101BookRoute2"),
            Some(point.pos)
        );
        assert_eq!(read(&world, SceneId(5), "Q10101BookRoute2"), None);
    }

    #[test]
    fn a_fired_trigger_raises_its_trigger_excel_id() {
        let row = TriggerRow {
            id: 1108,
            scene_id: SceneId(3),
            group_id: GroupId(133003901),
            trigger_name: "ENTER_REGION_546".to_owned(),
        };

        let scene = SceneTables {
            triggers: Table::from_rows("TriggerExcelConfigData.json", vec![row]).unwrap(),
            ..SceneTables::default()
        };

        let fired = |name: &str| GroupTriggerFired {
            owner: Uid(10001),
            uid: Some(Uid(10001)),
            scene_id: SceneId(3),
            group_id: GroupId(133003901),
            trigger_config_id: ConfigId(1000546),
            trigger_name: name.into(),
        };

        assert_eq!(
            fired_trigger(&scene, &fired("ENTER_REGION_546")),
            Some(QuestTrigger::GroupTrigger { trigger_id: 1108 })
        );
        assert_eq!(fired_trigger(&scene, &fired("ENTER_REGION_547")), None);
    }

    #[test]
    fn only_the_owners_own_big_world_or_room_is_their_world() {
        assert_eq!(
            kind_of(&entered(SceneKind::BigWorld, 10001)),
            Entered::MyWorld
        );
        assert_eq!(kind_of(&entered(SceneKind::Room, 10001)), Entered::MyRoom);
        assert_eq!(
            kind_of(&entered(SceneKind::BigWorld, 10002)),
            Entered::Other
        );
        assert_eq!(kind_of(&entered(SceneKind::Room, 10002)), Entered::Other);
        assert_eq!(kind_of(&entered(SceneKind::Dungeon, 10001)), Entered::Other);
    }

    #[test]
    fn only_the_owners_own_home_world_scene_is_their_home() {
        assert_eq!(
            kind_of(&entered(SceneKind::HomeWorld, 10001)),
            Entered::MyHomeWorld
        );
        assert_eq!(
            kind_of(&entered(SceneKind::HomeWorld, 10002)),
            Entered::Other
        );
        assert_eq!(
            kind_of(&entered(SceneKind::HomeRoom, 10001)),
            Entered::Other
        );
    }
}
