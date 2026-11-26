//! Official `notifyDungeonData`, `notifyReviseLevel` and `relaxTimeRestriction`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{DungeonDataNotify, DungeonDataType, DungeonReviseLevelNotify};
use open_shen_types::{Retcode, Uid};
use open_shen_world_combat::adjust_monster_level;
use open_shen_world_gadget::{DungeonWorldLevel, SceneReviseLevel};
use open_shen_world_scene::events::SceneInitFinished;
use open_shen_world_scene::scene::scene_entity;

use crate::def::PlayType;
use crate::error::DungeonError;
use crate::instance::{DungeonPhase, DungeonScene, dungeon_of, scene_ms, schedule_time_limit};
use crate::points::notify_way_points;

/// A base `DungeonDataType` as a map key; 7.2 has no such enum, so its 3.4 numbers are assumed.
pub(crate) const fn data_key(kind: DungeonDataType) -> u32 {
    kind.0 as u32
}

fn data_notify(kind: DungeonDataType, value: u32) -> DungeonDataNotify {
    DungeonDataNotify {
        dungeon_data_map: [(data_key(kind), value)].into(),
        ..DungeonDataNotify::default()
    }
}

/// Official `notifySceneAndHostData` ends with the dungeon's data, before `EnterSceneDoneRsp`.
pub(crate) fn on_scene_init_finished(world: &mut World, finished: &SceneInitFinished) {
    let Some(scene) = scene_entity(world, finished.scene_id) else {
        return;
    };
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let end = end_time(instance);
    let data = dungeon_data(instance);

    let me = Recipient::Player(finished.uid);
    if let Some(end) = end {
        send(world, me.clone(), end);
    }
    notify_way_points(world, scene, finished.uid);
    send(world, me, data);
}

/// Official `DungeonCondInTime::notifyDungeonData`, in scene ms: the 7.2 countdown reads level time.
fn end_time(instance: &DungeonScene) -> Option<DungeonDataNotify> {
    let started_ms = instance.started_ms?;
    let limit_ms = instance.pass.time_limit()?.saturating_mul(1000);
    let end = u32::try_from(started_ms)
        .unwrap_or(u32::MAX)
        .saturating_add(limit_ms);

    Some(data_notify(DungeonDataType::DUNGEON_DATA_END_TIME, end))
}

/// Official sends it even when empty; only a foggy maze counts kills, only a tower level has ids.
fn dungeon_data(instance: &DungeonScene) -> DungeonDataNotify {
    let mut notify = DungeonDataNotify {
        dungeon_data_map: instance.level_config_ids.clone(),
        ..DungeonDataNotify::default()
    };
    if instance.def.play == PlayType::FoggyMaze {
        let key = data_key(DungeonDataType::DUNGEON_DATA_MONSTER_DIE_COUNT);
        notify.dungeon_data_map.insert(key, instance.kills);
    }

    notify
}

/// Official `notifyEndTime` to every player in the scene; nothing before the run starts.
pub(crate) fn notify_end_time(world: &mut World, scene: Entity) {
    let Some(end) = world.get::<DungeonScene>(scene).and_then(end_time) else {
        return;
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        end,
    );
}

/// Official `onMonsterDie`'s count for a foggy maze, to every player in the scene.
pub(crate) fn notify_kills(world: &mut World, scene: Entity) {
    let Some(kills) = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.kills)
    else {
        return;
    };
    let notify = data_notify(DungeonDataType::DUNGEON_DATA_MONSTER_DIE_COUNT, kills);
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
}

/// Official `onPlayerPostEnterScene`; only `dungeon_id` reaches the 7.2 client.
pub(crate) fn notify_revise_level(world: &mut World, scene: Entity, uid: Uid) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let revise_level = world
        .get::<SceneReviseLevel>(scene)
        .map_or(0, |revise| revise.0);
    let notify = DungeonReviseLevelNotify {
        dungeon_id: instance.def.id.0,
        revise_level,
        scene_level: scene_level(world, scene, revise_level),
        ..DungeonReviseLevelNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Official `AbilityComp::getDungeonReviseLevel`: one past the revise, lifted if dynamic level.
fn scene_level(world: &World, scene: Entity, revise_level: u32) -> u32 {
    let level = revise_level.saturating_add(1);
    let Some(created) = world.get::<DungeonWorldLevel>(scene) else {
        return level;
    };
    adjust_monster_level(&world.resource::<GameData>().0, created.0, level)
}

/// Official `useItemAddDungeonCondTime`: `play_type` 0 takes any run, 0 seconds changes nothing.
pub fn relax_time(
    world: &mut World,
    player: Entity,
    play_type: u32,
    seconds: u32,
) -> Result<(), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let now_ms = scene_ms(world, scene);
    let mut instance = world
        .get_mut::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let id = instance.def.id;
    if play_type != 0 && play_type != instance.def.play.code() {
        return Err(DungeonError::Refused(id, Retcode::FAIL));
    }
    if seconds == 0 || !instance.pass.relax(seconds) {
        return Ok(());
    }

    if instance.phase == DungeonPhase::Running
        && let (Some(limit), Some(started_ms)) = (instance.pass.time_limit(), instance.started_ms)
    {
        if let Some(timer) = instance.timers.time_limit.take() {
            cancel(world, timer);
        }
        schedule_time_limit(world, scene, limit, now_ms.saturating_sub(started_ms));
    }
    notify_end_time(world, scene);

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use open_shen_proto::Command;
    use open_shen_proto::game::DungeonWayPointNotify;
    use open_shen_types::{ConfigId, DungeonId};
    use open_shen_world_gadget::kill_monster;
    use open_shen_world_group::group::{GroupMembers, MemberKind};
    use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer};

    use super::*;
    use crate::enter::{RestartReason, restart};
    use crate::settle::{DungeonOutcome, FailReason};
    use crate::testing::*;

    const END_TIME: u32 = 1;
    const MONSTER_DIE_COUNT: u32 = 2;

    fn maps(harness: &mut Harness) -> Vec<(Recipient, BTreeMap<u32, u32>)> {
        let sent = harness.sent::<DungeonDataNotify>();
        sent.into_iter()
            .map(|(to, notify)| (to, notify.dungeon_data_map))
            .collect()
    }

    fn end_times(harness: &mut Harness) -> Vec<u32> {
        let maps = maps(harness).into_iter();
        maps.filter_map(|(_, map)| map.get(&END_TIME).copied())
            .collect()
    }

    fn started_ms(harness: &Harness) -> u32 {
        let started_ms = harness.instance().started_ms.unwrap();
        u32::try_from(started_ms).unwrap()
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Init {
        Data(BTreeMap<u32, u32>),
        WayPoints,
    }

    /// The dungeon packets of `uid`'s scene init, in send order; earlier packets are dropped.
    fn init_packets(harness: &mut Harness, uid: Uid) -> Vec<Init> {
        harness.world.resource_mut::<Outbox>().take();
        harness.init_scene(uid);

        let sent = harness.world.resource_mut::<Outbox>().take();
        sent.into_iter()
            .filter_map(|entry| match entry.packet.kind() {
                DungeonWayPointNotify::KIND => Some(Init::WayPoints),
                DungeonDataNotify::KIND => DungeonDataNotify::try_from(entry.packet)
                    .ok()
                    .map(|notify| Init::Data(notify.dungeon_data_map)),
                _ => None,
            })
            .collect()
    }

    fn enter_alone(harness: &mut Harness, dungeon_id: DungeonId) {
        let plan = crate::EnterPlan {
            dungeon_id,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
            arrival: None,
            players: vec![harness.player(OWNER)],
        };
        crate::enter(&mut harness.world, plan).unwrap();
        harness.settle();
    }

    #[test]
    fn an_arrival_gets_the_dungeon_data_before_its_enter_scene_done() {
        let mut harness = Harness::new();
        enter_alone(&mut harness, FIGHT);

        let token = harness.init_scene(OWNER);

        let sent = maps(&mut harness);
        assert_eq!(sent, [(Recipient::Player(OWNER), BTreeMap::new())]);
        harness.finish_scene(OWNER, token);
    }

    #[test]
    fn a_timed_first_arrival_gets_the_end_time_the_way_points_then_the_data_at_its_init() {
        let mut harness = Harness::new();
        enter_alone(&mut harness, PLOT);
        let created = started_ms(&harness);
        harness.advance(Duration::from_secs(8));

        let sent = init_packets(&mut harness, OWNER);

        let end = BTreeMap::from([(END_TIME, created + 60_000)]);
        let data = Init::Data(BTreeMap::new());
        assert_eq!(sent, [Init::Data(end), Init::WayPoints, data]);
    }

    #[test]
    fn a_restart_s_arrival_gets_the_end_time_from_the_reset() {
        let mut harness = Harness::new();
        harness.enter(OWNER, PLOT);
        harness.advance(Duration::from_secs(5));
        let player = harness.player(OWNER);

        restart(&mut harness.world, player, RestartReason::Reenter).unwrap();
        harness.settle();
        let reset = started_ms(&harness);
        harness.advance(Duration::from_secs(2));
        maps(&mut harness);
        harness.init_scene(OWNER);

        assert_eq!(end_times(&mut harness), [reset + 60_000]);
    }

    #[test]
    fn a_later_arrival_gets_the_end_time_at_its_init() {
        let mut harness = Harness::new();
        harness.enter(OWNER, PLOT);
        harness.advance(Duration::from_secs(5));
        maps(&mut harness);
        let player = harness.player(OWNER);
        let dest = TransferDest::Born {
            scene_id: DUNGEON_SCENE,
        };

        begin_transfer(&mut harness.world, player, dest, TransferReason::Gm).unwrap();
        harness.settle();
        harness.init_scene(OWNER);

        assert_eq!(end_times(&mut harness), [started_ms(&harness) + 60_000]);
    }

    #[test]
    fn a_run_without_a_time_limit_sends_no_end_time() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        assert!(end_times(&mut harness).is_empty());
    }

    #[test]
    fn a_foggy_maze_kill_tells_the_scene_its_count() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FOGGY);
        let group = harness.group(scene, MONSTER_GROUP_ID);
        let members = harness.world.get::<GroupMembers>(group).unwrap();
        let slime = members.get(MemberKind::Monster, ConfigId(1)).unwrap();
        maps(&mut harness);

        kill_monster(&mut harness.world, slime, Some(OWNER));
        harness.settle();

        let to = Recipient::Scene {
            scene,
            except: None,
        };
        let count = BTreeMap::from([(MONSTER_DIE_COUNT, 1)]);
        assert_eq!(maps(&mut harness), [(to, count)]);
    }

    #[test]
    fn a_kill_outside_a_foggy_maze_sends_no_count() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, REVISED);
        let group = harness.group(scene, MONSTER_GROUP_ID);
        let members = harness.world.get::<GroupMembers>(group).unwrap();
        let slime = members.get(MemberKind::Monster, ConfigId(1)).unwrap();
        maps(&mut harness);

        kill_monster(&mut harness.world, slime, Some(OWNER));
        harness.settle();

        assert!(maps(&mut harness).is_empty());
    }

    #[test]
    fn an_arrival_is_told_the_dungeon_and_its_level_revise() {
        let mut harness = Harness::new();
        harness.enter(OWNER, REVISED);

        let sent = harness.sent::<DungeonReviseLevelNotify>();
        let notify = DungeonReviseLevelNotify {
            dungeon_id: REVISED.0,
            revise_level: 46,
            scene_level: 47,
            ..DungeonReviseLevelNotify::default()
        };
        assert_eq!(sent, [(Recipient::Player(OWNER), notify)]);
    }

    #[test]
    fn a_relax_moves_a_running_run_s_end_and_tells_the_scene() {
        let mut harness = Harness::new();
        harness.enter(OWNER, PLOT);
        let started = started_ms(&harness);
        maps(&mut harness);
        let player = harness.player(OWNER);

        relax_time(&mut harness.world, player, 0, 20).unwrap();
        harness.settle();

        assert_eq!(end_times(&mut harness), [started + 80_000]);
        harness.advance(Duration::from_secs(70));
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        harness.advance(Duration::from_secs(12));
        let failed = DungeonPhase::Settled(DungeonOutcome::Fail(FailReason::TimeOut));
        assert_eq!(harness.instance().phase, failed);
    }

    #[test]
    fn a_relax_for_another_play_type_changes_nothing() {
        let mut harness = Harness::new();
        harness.enter(OWNER, PLOT);
        maps(&mut harness);
        let player = harness.player(OWNER);

        let relaxed = relax_time(&mut harness.world, player, 1, 20);

        assert!(relaxed.is_err());
        assert!(end_times(&mut harness).is_empty());
        harness.advance(Duration::from_secs(62));
        assert!(matches!(harness.instance().phase, DungeonPhase::Settled(_)));
    }

    #[test]
    fn a_relax_outside_a_dungeon_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        let relaxed = relax_time(&mut harness.world, player, 0, 20);

        assert!(matches!(relaxed, Err(DungeonError::NotInDungeon)));
    }
}
