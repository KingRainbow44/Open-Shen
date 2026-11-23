//! Official `MechanicusMultistagePlay`: building points and the monster pool; no stages of its own.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{GroupId, Uid};
use open_shen_world_dungeon::{DungeonScene, PassInput, apply_input};
use open_shen_world_scene::scene::players_in_scene;

use crate::error::PlayError;

/// Official `data::MultistageStageType` codes the kind runs itself.
pub const BUILD: u32 = 0;
pub const KILL: u32 = 1;
pub const FLIP_CARD: u32 = 2;

#[derive(Component, Clone, Debug, Default)]
pub struct MechanicusPlay {
    pub rounds: u32,
    pub init_building_points: u32,
    /// Official `PlayerInfo::building_points_`; a uid missing is "not in battle".
    pub building_points: BTreeMap<Uid, u32>,
    pub monster_pool: Vec<u32>,
}

/// Official `initByParamTable`.
pub(super) fn new(
    world: &World,
    scene: Entity,
    players: &BTreeSet<Uid>,
    params: &BTreeMap<String, u32>,
) -> Result<MechanicusPlay, PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    if world.get::<DungeonScene>(scene).is_none() {
        return refused("mechanicus needs a dungeon scene");
    }
    let (Some(rounds), Some(points)) = (params.get("rounds"), params.get("init_building_points"))
    else {
        return refused("mechanicus needs rounds and init_building_points");
    };
    let present = players_in_scene(world, scene);
    if !players.iter().all(|uid| present.contains(uid)) {
        return refused("a mechanicus uid is not in the scene");
    }

    Ok(MechanicusPlay {
        rounds: *rounds,
        init_building_points: *points,
        building_points: players.iter().map(|uid| (*uid, *points)).collect(),
        monster_pool: Vec::new(),
    })
}

/// Official `initStage`: the kind's own stages are refused, the rest run on the base.
pub(super) fn init_stage(stage_type: u32) -> Result<(), PlayError> {
    match stage_type {
        BUILD | KILL | FLIP_CARD => Err(PlayError::MultistageRefused(
            "mechanicus build, kill and card stages are not built",
        )),
        _ => Ok(()),
    }
}

/// Official `onEnd`: the scene's dungeon hears the end, its `END_MULTISTAGE_PLAY` condition.
pub(super) fn on_end(
    world: &mut World,
    scene: Entity,
    group: GroupId,
    play_index: u32,
    success: bool,
) {
    let input = PassInput::MultistageEnded {
        group,
        play_index,
        success,
    };
    apply_input(world, scene, &input);
}

/// 0 for a uid not in the play.
pub fn building_points(world: &World, play: Entity, uid: Uid) -> u32 {
    world
        .get::<MechanicusPlay>(play)
        .and_then(|held| held.building_points.get(&uid).copied())
        .unwrap_or(0)
}

/// Official `addBuildingPoints`, or `subBuildingPoints` of the magnitude below 0.
pub fn add_building_points(
    world: &mut World,
    play: Entity,
    uid: Uid,
    delta: i32,
) -> Result<(), PlayError> {
    let refused = |why| PlayError::MultistageRefused(why);
    let mut held = world
        .get_mut::<MechanicusPlay>(play)
        .ok_or(refused("not a mechanicus play"))?;
    let points = held
        .building_points
        .get_mut(&uid)
        .ok_or(refused("uid not in battle"))?;
    let changed = if delta < 0 {
        points.checked_sub(delta.unsigned_abs())
    } else {
        points.checked_add(delta.unsigned_abs())
    };
    // Official sends `InBattleMechanicusBuildingPointsNotify` here; 7.2 has no command for it.
    *points = changed.ok_or(refused("building points out of range"))?;
    Ok(())
}

pub fn set_monster_pool(world: &mut World, play: Entity, pool: Vec<u32>) -> bool {
    let Some(mut held) = world.get_mut::<MechanicusPlay>(play) else {
        return false;
    };
    held.monster_pool = pool;
    true
}

pub fn monster_pool(world: &World, play: Entity) -> Option<Vec<u32>> {
    world
        .get::<MechanicusPlay>(play)
        .map(|held| held.monster_pool.clone())
}

#[cfg(test)]
mod tests {
    use open_shen_world_dungeon::{
        DungeonDef, DungeonOutcome, DungeonPhase, PassCond, PassLogic, PassRule, PassTracker,
    };

    use super::*;
    use crate::multistage::{self, find, start_stage};
    use crate::testing::*;

    const MECHANICUS: u32 = 1;

    fn params(rounds: Option<u32>, points: Option<u32>) -> BTreeMap<String, u32> {
        let mut params = BTreeMap::new();
        if let Some(rounds) = rounds {
            params.insert("rounds".to_owned(), rounds);
        }
        if let Some(points) = points {
            params.insert("init_building_points".to_owned(), points);
        }
        params
    }

    fn make_dungeon(harness: &mut Harness) {
        let scene = harness.scene();
        let def = DungeonDef::resolve(harness.world.resource::<GameData>(), DUNGEON).unwrap();
        harness
            .world
            .entity_mut(scene)
            .insert(DungeonScene::new(def, OWNER, None));
    }

    fn init(
        harness: &mut Harness,
        uids: &[Uid],
        params: &BTreeMap<String, u32>,
    ) -> Result<Entity, PlayError> {
        let scene = harness.scene();
        let players = uids.iter().copied().collect();
        multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            MECHANICUS,
            players,
            params,
        )
    }

    fn play(harness: &mut Harness) -> Entity {
        harness.load_control_group();
        make_dungeon(harness);
        init(harness, &[OWNER], &params(Some(3), Some(400))).unwrap()
    }

    /// The dungeon runs, waiting only on the end of play 1 of the control group.
    fn run_dungeon(harness: &mut Harness, force_success: bool) {
        let scene = harness.scene();
        let cond = PassCond::EndMultistagePlay {
            group: CONTROL_GROUP,
            play_index: 1,
            force_success,
        };
        let rule = PassRule {
            logic: PassLogic::And,
            conds: vec![cond],
        };

        let mut instance = harness.world.get_mut::<DungeonScene>(scene).unwrap();
        instance.phase = DungeonPhase::Running;
        instance.pass = PassTracker::new(rule);
    }

    fn phase(harness: &Harness) -> DungeonPhase {
        let scene = harness.scene();
        harness.world.get::<DungeonScene>(scene).unwrap().phase
    }

    #[test]
    fn init_needs_a_dungeon_both_params_and_every_uid_in_the_scene() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let both = params(Some(3), Some(400));

        let open_world = init(&mut harness, &[OWNER], &both);
        make_dungeon(&mut harness);
        let no_rounds = init(&mut harness, &[OWNER], &params(None, Some(400)));
        let no_points = init(&mut harness, &[OWNER], &params(Some(3), None));
        let stranger = init(&mut harness, &[OWNER, Uid(77)], &both);
        let scene = harness.scene();
        let keyed_after_refusals = find(&harness.world, scene, CONTROL_GROUP, 1);
        let made = init(&mut harness, &[OWNER], &both).unwrap();

        assert!(matches!(open_world, Err(PlayError::MultistageRefused(_))));
        assert!(matches!(no_rounds, Err(PlayError::MultistageRefused(_))));
        assert!(matches!(no_points, Err(PlayError::MultistageRefused(_))));
        assert!(matches!(stranger, Err(PlayError::MultistageRefused(_))));
        assert_eq!(keyed_after_refusals, None);
        let held = harness.world.get::<MechanicusPlay>(made).unwrap();
        assert_eq!((held.rounds, held.init_building_points), (3, 400));
        assert_eq!(held.building_points, BTreeMap::from([(OWNER, 400)]));
    }

    #[test]
    fn building_points_add_and_subtract_with_officials_refusals() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;

        add_building_points(world, play, OWNER, 100).unwrap();
        add_building_points(world, play, OWNER, -450).unwrap();
        let too_few = add_building_points(world, play, OWNER, -51);
        let stranger = add_building_points(world, play, Uid(77), 1);
        add_building_points(world, play, OWNER, 0).unwrap();
        let after_refusals = building_points(world, play, OWNER);
        add_building_points(world, play, OWNER, i32::MAX).unwrap();
        let rest = u32::MAX - 1 - building_points(world, play, OWNER);
        add_building_points(world, play, OWNER, i32::try_from(rest).unwrap()).unwrap();
        let overflow = add_building_points(world, play, OWNER, 2);

        assert_eq!(after_refusals, 50);
        assert!(too_few.is_err() && stranger.is_err() && overflow.is_err());
        assert_eq!(building_points(world, play, OWNER), u32::MAX - 1);
        assert_eq!(building_points(world, play, Uid(77)), 0);
    }

    #[test]
    fn the_monster_pool_is_replaced_and_read_whole() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;

        let empty = monster_pool(world, play);
        assert!(set_monster_pool(world, play, vec![3, 1, 2]));
        assert!(set_monster_pool(world, play, vec![5, 4]));

        assert_eq!(empty, Some(Vec::new()));
        assert_eq!(monster_pool(world, play), Some(vec![5, 4]));
    }

    #[test]
    fn mechanicus_own_stage_types_are_refused() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let none = BTreeMap::new();

        let build = start_stage(world, play, 60, BUILD, "BuildStage_1", &none);
        let kill = start_stage(world, play, 60, KILL, "KillStage_1", &none);
        let flip = start_stage(world, play, 60, FLIP_CARD, "FlipStage_1", &none);
        let idle = start_stage(world, play, 0, 3, "IdleStage_1", &none);

        assert!(build.is_err() && kill.is_err() && flip.is_err());
        assert!(idle.is_ok());
    }

    #[test]
    fn ending_the_play_passes_the_dungeons_end_multistage_condition() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        run_dungeon(&mut harness, false);

        multistage::end(&mut harness.world, play, true);

        let passed = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(phase(&harness), passed);
    }

    #[test]
    fn a_failed_end_fails_the_dungeon_unless_the_condition_forces_success() {
        let mut plain = Harness::new();
        let plain_play = play(&mut plain);
        run_dungeon(&mut plain, false);
        let mut forced = Harness::new();
        let forced_play = play(&mut forced);
        run_dungeon(&mut forced, true);

        multistage::end(&mut plain.world, plain_play, false);
        multistage::end(&mut forced.world, forced_play, false);

        let failed = matches!(
            phase(&plain),
            DungeonPhase::Settled(DungeonOutcome::Fail(_))
        );
        assert!(failed);
        let passed = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(phase(&forced), passed);
    }
}
