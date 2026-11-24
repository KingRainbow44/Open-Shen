//! Routes from quest and world events into player-watcher's `feed` and `add_raw`.

use open_shen_ecs::prelude::{Entity, GameData, PlayerIndex, Registrar, World, WorldOwner};
use open_shen_player_core::dungeon_records::RunMode;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_quest::event::{
    DailyTaskFinished, ParentQuestStateChanged, QuestStateChanged,
};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_watcher::{ChallengeSuccess, SceneClass, WatcherEvent, add_raw, feed};
use open_shen_types::{DungeonId, MonsterId, SceneId, Uid};
use open_shen_world_combat::AvatarDied;
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::vehicle::{VehicleEntered, VehicleExitHooks, VehicleExited};
use open_shen_world_gadget::{
    BossKilledByHate, Gadget, Monster, MonsterDied, WatcherProgressAdded,
};
use open_shen_world_group::api::find_group;
use open_shen_world_group::challenge::{ChallengeFinished, ChallengeResult};
use open_shen_world_group::event::PlayerActionMarked;
use open_shen_world_group::group::Group;
#[cfg(feature = "world-play")]
use open_shen_world_play::{GalleryId, GallerySettled, StopReason};
#[cfg(feature = "world-play")]
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::trace;

/// Official `findTopOwner` gives up after ten owners.
const OWNER_HOPS: usize = 10;

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(quest_state_changed);
    r.on_event(parent_quest_state_changed);
    r.on_event(daily_task_finished);
}

pub(super) fn register_world(r: &mut Registrar) {
    r.on_event(monster_died);
    r.on_event(boss_killed_by_hate);
    r.on_event(entered_scene);
    r.on_event(avatar_died);
    r.on_event(challenge_finished);
    r.on_event(chest_opened);
    r.on_event(vehicle_entered);
    r.on_event(watcher_progress_added);
    r.on_event(player_action_marked);

    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<VehicleExitHooks>();
        hooks.0.push(vehicle_exited);
    });
}

#[cfg(feature = "world-play")]
pub(super) fn register_play(r: &mut Registrar) {
    r.on_event(gallery_settled);
}

fn quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if event.state == QuestState::Finished {
        let input = WatcherEvent::QuestFinished {
            quest_id: event.quest_id,
        };
        feed_uid(world, event.uid, &input);
    }
}

fn parent_quest_state_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state == ParentQuestState::Finished {
        let input = WatcherEvent::ParentQuestFinished {
            main_id: event.main_id,
        };
        feed_uid(world, event.uid, &input);
    }
}

/// Official `KillMonsterEvent` reaches the killer alone.
fn monster_died(world: &mut World, event: &MonsterDied) {
    let Some(killer) = event.killer else {
        return;
    };
    let input = WatcherEvent::MonsterKilled {
        group_id: event.group_id,
        config_id: event.config_id,
    };
    feed_uid(world, killer, &input);
}

/// Official `Monster::onDie`: each hater's events, then the round death for the drop players.
fn boss_killed_by_hate(world: &mut World, event: &BossKilledByHate) {
    let data = &world.resource::<GameData>().0;
    let describe_id = data
        .monster()
        .creature_describe_id(event.monster_id)
        .unwrap_or(0);
    let per_hater = hater_events(event.monster_id, event.uids.len(), describe_id);
    for &uid in &event.uids {
        for input in &per_hater {
            feed_uid(world, uid, input);
        }
    }

    // The haters stand in for official `getDropSurroundPlayers`, as world-gadget's drops do.
    let died = WatcherEvent::MonsterDied {
        monster_id: event.monster_id,
        mode: run_mode(world),
    };
    for &uid in &event.uids {
        feed_uid(world, uid, &died);
    }
}

/// Official `triggerMpKillMonsterNum` comes only when more than one player fought the monster.
pub(crate) fn hater_events(
    monster_id: MonsterId,
    haters: usize,
    describe_id: u32,
) -> Vec<WatcherEvent> {
    let mut events = vec![WatcherEvent::BossKilledByHate { monster_id }];
    if haters > 1 {
        events.push(WatcherEvent::MpMonsterKilled {
            describe_id,
            monster_id,
        });
    }
    events
}

/// Official `PlayerMpComp::isInMpMode`.
fn run_mode(world: &World) -> RunMode {
    match world.resource::<WorldState>().mode {
        WorldMode::Multi => RunMode::Multi,
        WorldMode::Single => RunMode::Single,
    }
}

fn player_action_marked(world: &mut World, event: &PlayerActionMarked) {
    let input = WatcherEvent::GroupActionMarked {
        area_id: event.area_id,
        params: event.params,
    };
    feed_uid(world, event.uid, &input);
}

fn daily_task_finished(world: &mut World, event: &DailyTaskFinished) {
    feed_uid(world, event.uid, &WatcherEvent::DailyTaskFinished);
}

fn watcher_progress_added(world: &mut World, event: &WatcherProgressAdded) {
    let WatcherProgressAdded { uid, watcher_id } = *event;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        trace!("watcher {watcher_id} step for {uid}, who is not in this world, skipped");
        return;
    };

    add_raw(world, player, watcher_id, 1);
}

fn entered_scene(world: &mut World, event: &EnteredScene) {
    feed_uid(world, event.uid, &scene_entered(event.kind));
}

pub(crate) fn scene_entered(kind: SceneKind) -> WatcherEvent {
    let scene = if kind == SceneKind::Dungeon {
        SceneClass::Dungeon
    } else {
        SceneClass::Other
    };
    WatcherEvent::SceneEntered { scene }
}

/// Official `triggerKilledByCertainMonster` names the killer's describe id, monsters only.
fn avatar_died(world: &mut World, event: &AvatarDied) {
    let Some(input) = killed_by(world, event.killer) else {
        return;
    };
    feed_uid(world, event.uid, &input);
}

/// Official `Avatar::onDie` reads the killer's top owner, so a gadget a monster owns counts too.
fn killed_by(world: &World, killer: Option<Entity>) -> Option<WatcherEvent> {
    let top = top_owner_or_self(world, killer?);
    let monster_id = world.get::<Monster>(top)?.monster_id;
    let data = &world.resource::<GameData>().0;
    let describe_id = data.monster().creature_describe_id(monster_id)?;
    Some(WatcherEvent::AvatarKilled { describe_id })
}

/// Official `findTopOwnerOrSelf` over gadget owners, the only ones kept; past ten hops, self.
fn top_owner_or_self(world: &World, entity: Entity) -> Entity {
    let owner = |of| world.get::<Gadget>(of).and_then(|gadget| gadget.owner);
    let mut top = entity;
    for _ in 0..OWNER_HOPS {
        let Some(next) = owner(top) else {
            return top;
        };
        top = next;
    }

    if owner(top).is_none() { top } else { entity }
}

/// Official `onGalleryTimer` tells the gallery's players standing in its scene, no one else.
#[cfg(feature = "world-play")]
fn gallery_settled(world: &mut World, event: &GallerySettled) {
    let Some(input) = gallery_time_up(event.result.reason, event.gallery_id) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let in_scene = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == event.scene);

    if in_scene {
        feed(world, player, &input);
    }
}

/// Official `GalleryTimeUpEvent` comes from the timer alone, not from any other stop.
#[cfg(feature = "world-play")]
fn gallery_time_up(reason: StopReason, gallery_id: GalleryId) -> Option<WatcherEvent> {
    let input = WatcherEvent::GalleryTimeUp {
        gallery_id: gallery_id.0,
    };
    (reason == StopReason::TimeUp).then_some(input)
}

/// Official `ChallengeFinishEvent` and `DungeonChallengeSuccessEvent` reach the group's owner.
fn challenge_finished(world: &mut World, event: &ChallengeFinished) {
    let dungeon_id = scene_entity(world, event.scene_id)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .map(|dungeon| dungeon.def.id);
    let Some(input) = challenge_success(event, dungeon_id) else {
        return;
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);
}

pub(crate) fn challenge_success(
    event: &ChallengeFinished,
    dungeon_id: Option<DungeonId>,
) -> Option<WatcherEvent> {
    if event.result != ChallengeResult::Success {
        return None;
    }
    let success = ChallengeSuccess {
        dungeon_id,
        scene_id: event.scene_id,
        group_id: event.group_id,
        challenge_id: event.challenge_id.0,
        index: event.index.0,
        duration_s: event.time_cost_s,
        left_time_s: event.left_time_s,
    };
    Some(WatcherEvent::ChallengeSucceeded(success))
}

/// Official `ChestOpenEvent` reaches the scene's own player with the chest's script area.
fn chest_opened(world: &mut World, event: &ChestOpened) {
    let Some(opener) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let scene_id = WorldFacts::of(world, opener).scene_id;
    let input = WatcherEvent::ChestOpened {
        scene_id,
        gadget_id: event.gadget_id,
        area_id: chest_area(world, scene_id, event).unwrap_or(0),
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);
}

/// Official `Gadget::getAreaId`: its group script entry's area, none outside a group.
fn chest_area(world: &World, scene_id: SceneId, event: &ChestOpened) -> Option<u32> {
    let scene = scene_entity(world, scene_id)?;
    let group = world.get::<Group>(find_group(world, scene, event.group_id)?)?;
    let mut gadgets = group.script.gadgets.iter();
    gadgets
        .find(|gadget| gadget.config_id == event.config_id)?
        .area_id
}

/// A vehicle type whose 7.2 code is unrecovered moves no watcher.
fn vehicle_entered(world: &mut World, event: &VehicleEntered) {
    let Some(vehicle_type) = event.vehicle_type.code() else {
        return;
    };
    feed_uid(
        world,
        event.uid,
        &WatcherEvent::VehicleEntered { vehicle_type },
    );
}

/// World-gadget's exit hook, run inline so a rider leaving the world steps before its save.
fn vehicle_exited(world: &mut World, event: &VehicleExited) {
    let Some(vehicle_type) = event.vehicle_type.code() else {
        return;
    };
    let input = WatcherEvent::VehicleExited {
        vehicle_type,
        seated_s: event.seated_s,
    };
    feed_uid(world, event.uid, &input);
}

fn feed_uid(world: &mut World, uid: Uid, input: &WatcherEvent) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        trace!("watcher route for {uid}, who is not in this world, skipped");
        return;
    };
    feed(world, player, input);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::{GadgetBornType, MonsterBornType};
    use open_shen_resources::{MonsterDescribeRow, MonsterTables, ResourcePack, Table};
    use open_shen_types::{GadgetId, GroupId, MonsterId, SceneId};
    use open_shen_world_gadget::{Gadget, GadgetType, MonsterKind};
    use open_shen_world_group::challenge::{ChallengeId, ChallengeIndex};

    use super::*;

    const HILICHURL: MonsterId = MonsterId(21010101);

    fn world_with_hilichurl() -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let describe = MonsterDescribeRow {
            id: 10101,
            ..MonsterDescribeRow::default()
        };
        pack.set_monster(MonsterTables {
            describes: Table::from_rows("describes", vec![describe]).unwrap(),
            ..MonsterTables::default()
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        let monster = world
            .spawn(Monster {
                monster_id: HILICHURL,
                kind: MonsterKind::Ordinary,
                born: MonsterBornType::default(),
                level: 1,
                pose_id: 0,
                init_pose_id: 0,
                affixes: Vec::new(),
                is_elite: false,
                title_id: 0,
                special_name_id: 0,
                drop: None,
                weapons: Vec::new(),
                ai_config_id: 0,
                drop_tag: None,
            })
            .id();
        (world, monster)
    }

    fn spawn_gadget(world: &mut World, owner: Option<Entity>) -> Entity {
        let gadget = Gadget {
            gadget_id: GadgetId(42001001),
            kind: GadgetType::Unknown,
            born: GadgetBornType::default(),
            owner,
            mark_flag: 0,
            interact_id: None,
        };
        world.spawn(gadget).id()
    }

    #[test]
    fn a_death_to_a_monster_s_gadget_counts_as_the_monster() {
        let (mut world, monster) = world_with_hilichurl();
        let bullet = spawn_gadget(&mut world, Some(monster));
        let shard = spawn_gadget(&mut world, Some(bullet));
        let stray = spawn_gadget(&mut world, None);
        let hilichurl = Some(WatcherEvent::AvatarKilled { describe_id: 10101 });

        assert_eq!(killed_by(&world, Some(monster)), hilichurl);
        assert_eq!(killed_by(&world, Some(shard)), hilichurl);
        assert_eq!(killed_by(&world, Some(stray)), None);
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn only_a_gallery_s_time_up_reaches_its_watchers() {
        let gallery = GalleryId(7006);

        assert_eq!(
            gallery_time_up(StopReason::TimeUp, gallery),
            Some(WatcherEvent::GalleryTimeUp { gallery_id: 7006 })
        );
        assert_eq!(gallery_time_up(StopReason::LuaSuccess, gallery), None);
        assert_eq!(gallery_time_up(StopReason::ClientInterrupt, gallery), None);
    }

    #[test]
    fn a_co_op_kill_follows_the_hate_kill_only_when_several_fought() {
        let hated = WatcherEvent::BossKilledByHate {
            monster_id: HILICHURL,
        };
        let co_op = WatcherEvent::MpMonsterKilled {
            describe_id: 10101,
            monster_id: HILICHURL,
        };

        assert_eq!(
            hater_events(HILICHURL, 1, 10101),
            std::slice::from_ref(&hated)
        );
        assert_eq!(hater_events(HILICHURL, 2, 10101), [hated, co_op]);
    }

    #[test]
    fn only_a_successful_challenge_reaches_the_watchers() {
        let finished = |result| ChallengeFinished {
            scene_id: SceneId(3),
            group_id: GroupId(133_220_053),
            index: ChallengeIndex(101),
            challenge_id: ChallengeId(111_167),
            trans_no: String::new(),
            result,
            time_cost_s: 100,
            left_time_s: 60,
            uids: Vec::new(),
        };
        let success = ChallengeSuccess {
            dungeon_id: Some(DungeonId(6131)),
            scene_id: SceneId(3),
            group_id: GroupId(133_220_053),
            challenge_id: 111_167,
            index: 101,
            duration_s: 100,
            left_time_s: 60,
        };
        let dungeon = Some(DungeonId(6131));

        assert_eq!(
            challenge_success(&finished(ChallengeResult::Success), dungeon),
            Some(WatcherEvent::ChallengeSucceeded(success))
        );
        assert_eq!(
            challenge_success(&finished(ChallengeResult::Fail), dungeon),
            None
        );
    }

    #[test]
    fn only_a_dungeon_entry_counts_as_a_dungeon() {
        assert_eq!(
            scene_entered(SceneKind::Dungeon),
            WatcherEvent::SceneEntered {
                scene: SceneClass::Dungeon
            }
        );
        assert_eq!(
            scene_entered(SceneKind::Room),
            WatcherEvent::SceneEntered {
                scene: SceneClass::Other
            }
        );
    }
}
