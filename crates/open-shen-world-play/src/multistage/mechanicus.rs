//! Official `MechanicusMultistagePlay`: building points, the monster pool, stages and values.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::multistage_play_info::Detail as InfoDetail;
use open_shen_proto::game::{
    CanUseSkillNotify, InBattleMechanicusInfo, InBattleMechanicusPlayerInfo,
    InBattleMechanicusStageType, MultistagePlayInfo,
};
use open_shen_types::{GroupId, Uid};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonScene, DungeonSettled, PassInput, apply_input,
};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::scene::{players_in_scene, scene_entity};
use tracing::warn;

use super::{MultistagePlay, SceneMultistagePlays, notify_player, take_ended};
use crate::error::PlayError;
use crate::events::MechanicusDungeonSettled;

/// Official `data::MultistageStageType` codes the kind runs itself.
pub const BUILD: u32 = 0;
pub const KILL: u32 = 1;
pub const FLIP_CARD: u32 = 2;

/// Official's flip wait when the script set none and the GM press mode is off.
const DEFAULT_CARD_FLIP_WAIT_SECONDS: u32 = 5;

/// Official `regValueSetters`' keys.
pub(super) const VALUE_KEYS: [&str; 12] = [
    "max_escapable_monsters",
    "escaped_monsters",
    "left_monsters",
    "round",
    "rounds",
    "stage_bonus_building_points",
    "card_flip_wait_seconds",
    "building_stage_seconds",
    "add_entrance_point",
    "add_exit_point",
    "clear_all_points",
    "can_use_skill",
];

#[derive(Component, Clone, Debug, Default)]
pub struct MechanicusPlay {
    pub rounds: u32,
    pub init_building_points: u32,
    /// Official `PlayerInfo::building_points_`; a uid missing is "not in battle".
    pub building_points: BTreeMap<Uid, u32>,
    pub monster_pool: Vec<u32>,
    /// Official `current_round_`, which only rises.
    pub round: u32,
    pub left_monsters: u32,
    pub escaped_monsters: u32,
    pub max_escapable_monsters: u32,
    pub round_escaped: BTreeMap<u32, u32>,
    pub stage_bonus_building_points: u32,
    pub card_flip_wait_seconds: u32,
    pub building_stage_seconds: u32,
    pub entrances: BTreeSet<u32>,
    pub exits: BTreeSet<u32>,
    pub can_use_skill: bool,
    /// The scene clock's milliseconds at the stage start.
    pub stage_begin_ms: u64,
    /// Official `kill_monsters_`: every monster that died in the scene while the play ran.
    pub kill_monsters: u32,
}

/// The ended play's state on its scene, for the dungeon settle that follows the end.
#[derive(Component, Clone, Debug)]
struct EndedMechanicus(MechanicusPlay);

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
        ..MechanicusPlay::default()
    })
}

/// Official `onStageStart`; a card stage deals no cards, so only its timer ends it.
pub(super) fn on_stage_start(world: &mut World, play: Entity) {
    let Some(held) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let is_flip_card = held.stage_type == FLIP_CARD;
    let now_ms = world
        .get::<PausableClock>(held.scene)
        .map_or(0, PausableClock::now_ms);

    let Some(mut mechanicus) = world.get_mut::<MechanicusPlay>(play) else {
        return;
    };
    mechanicus.stage_begin_ms = now_ms;
    if is_flip_card && mechanicus.card_flip_wait_seconds == 0 {
        mechanicus.card_flip_wait_seconds = DEFAULT_CARD_FLIP_WAIT_SECONDS;
    }
}

/// Official `onStageEnd`: a kill stage's end grants every player the stage bonus.
pub(super) fn on_stage_end(world: &mut World, play: Entity) {
    let is_kill = world
        .get::<MultistagePlay>(play)
        .is_some_and(|held| held.stage_type == KILL);
    let Some(mechanicus) = world.get::<MechanicusPlay>(play) else {
        return;
    };
    let bonus = mechanicus.stage_bonus_building_points;
    if !is_kill || bonus == 0 {
        return;
    }
    let uids: Vec<Uid> = mechanicus.building_points.keys().copied().collect();

    let delta = i32::try_from(bonus).unwrap_or(i32::MAX);
    for uid in uids {
        if let Err(error) = add_building_points(world, play, uid, delta) {
            warn!("mechanicus stage bonus {bonus} not added for {uid}: {error}");
        }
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

/// Official `regValueSetters`; an entrance or exit without a map point row only logs.
pub(super) fn set_value(
    world: &mut World,
    play: Entity,
    key: &str,
    value: u32,
) -> Result<(), PlayError> {
    let data = &world.resource::<GameData>().0;
    let known = data.activity().mechanicus_map_points.contains(value);

    let mut held = world
        .get_mut::<MechanicusPlay>(play)
        .ok_or(PlayError::MultistageRefused("not a mechanicus play"))?;
    match key {
        "max_escapable_monsters" => held.max_escapable_monsters = value,
        "escaped_monsters" => set_escaped_monsters(&mut held, value),
        "left_monsters" => held.left_monsters = value,
        "round" if value > held.round => held.round = value,
        "round" => warn!("mechanicus round {value} is not past {}", held.round),
        "rounds" => held.rounds = value,
        "stage_bonus_building_points" => held.stage_bonus_building_points = value,
        "card_flip_wait_seconds" => held.card_flip_wait_seconds = value,
        "building_stage_seconds" => held.building_stage_seconds = value,
        "add_entrance_point" | "add_exit_point" if !known => {
            warn!("mechanicus point {value} has no map point row");
        }
        "add_entrance_point" => {
            held.entrances.insert(value);
        }
        "add_exit_point" => {
            held.exits.insert(value);
        }
        "clear_all_points" => {
            held.entrances.clear();
            held.exits.clear();
        }
        "can_use_skill" => set_can_use_skill(world, play, value != 0),
        _ => return Err(PlayError::NoPlayValueSetter(key.to_owned())),
    }

    Ok(())
}

/// Official `setExcapedMonsters`: a rise also counts toward the current round.
fn set_escaped_monsters(held: &mut MechanicusPlay, value: u32) {
    if value > held.escaped_monsters {
        let round = held.round_escaped.entry(held.round).or_default();
        *round += value - held.escaped_monsters;
    }
    held.escaped_monsters = value;
}

/// Official `setCanUseSkill`: the scene hears only a change.
fn set_can_use_skill(world: &mut World, play: Entity, can_use_skill: bool) {
    let Some(mut held) = world.get_mut::<MechanicusPlay>(play) else {
        return;
    };
    if held.can_use_skill == can_use_skill {
        return;
    }
    held.can_use_skill = can_use_skill;
    let Some(scene) = world.get::<MultistagePlay>(play).map(|held| held.scene) else {
        return;
    };

    let notify = CanUseSkillNotify {
        is_can_use_skill: can_use_skill,
        ..CanUseSkillNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
}

/// Official `toClient`'s `mechanicus_info`, without cards, gears or the monster pool's monsters.
pub(super) fn fill(world: &World, play: Entity, info: &mut MultistagePlayInfo) {
    let (Some(held), Some(mechanicus)) = (
        world.get::<MultistagePlay>(play),
        world.get::<MechanicusPlay>(play),
    ) else {
        return;
    };
    let player = |(uid, points): (&Uid, &u32)| InBattleMechanicusPlayerInfo {
        uid: uid.0,
        building_points: *points,
        ..InBattleMechanicusPlayerInfo::default()
    };
    let mut player_list: Vec<_> = mechanicus.building_points.iter().map(player).collect();
    let team = world
        .get::<DungeonScene>(held.scene)
        .map(|dungeon| dungeon.team.clone())
        .unwrap_or_default();
    let outside = team
        .iter()
        .filter(|uid| !mechanicus.building_points.contains_key(uid));
    for uid in outside {
        player_list.push(player((uid, &mechanicus.init_building_points)));
    }

    let mut mechanicus_info = InBattleMechanicusInfo {
        stage: in_battle_stage(held.stage_type),
        begin_time_ms: mechanicus.stage_begin_ms,
        duration_ms: u64::from(held.duration_s) * 1000,
        round: mechanicus.round,
        total_round: mechanicus.rounds,
        left_monster: mechanicus.left_monsters,
        escaped_monster_num: mechanicus.escaped_monsters,
        max_escape_monster_num: mechanicus.max_escapable_monsters,
        player_list,
        building_stage_duration: mechanicus.building_stage_seconds,
        entrance_list: mechanicus.entrances.iter().copied().collect(),
        exit_list: mechanicus.exits.iter().copied().collect(),
        ..InBattleMechanicusInfo::default()
    };
    if held.stage_type == FLIP_CARD {
        mechanicus_info.wait_seconds = mechanicus.card_flip_wait_seconds;
    }

    info.detail = Some(InfoDetail::MechanicusInfo(mechanicus_info));
}

/// Official `convertToInBattleStage`.
fn in_battle_stage(stage_type: u32) -> InBattleMechanicusStageType {
    match stage_type {
        BUILD => InBattleMechanicusStageType::BUILD,
        KILL => InBattleMechanicusStageType::KILL,
        FLIP_CARD => InBattleMechanicusStageType::CARD_FLIP,
        _ => InBattleMechanicusStageType::NONE,
    }
}

/// Official `onMonsterDie`: each death counts, its `kill_score` granted to every play player.
pub(crate) fn on_monster_died(world: &mut World, died: &MonsterDied) {
    let Some(play) = scene_mechanicus_play(world, died.scene) else {
        return;
    };
    let Some(mut held) = world.get_mut::<MechanicusPlay>(play) else {
        return;
    };
    held.kill_monsters = held.kill_monsters.saturating_add(1);
    let uids: Vec<Uid> = held.building_points.keys().copied().collect();

    let gain = i32::try_from(died.kill_score).unwrap_or(i32::MAX);
    for uid in uids {
        if let Err(error) = add_building_points(world, play, uid, gain) {
            warn!("mechanicus kill points for {uid} refused: {error}");
        }
    }
}

/// Official `onPlayerEnter`: a player new to the play starts at the initial points.
pub(crate) fn on_entered_scene(world: &mut World, entered: &EnteredScene) {
    let Some(scene) = scene_entity(world, entered.scene_id) else {
        return;
    };
    let Some(play) = scene_mechanicus_play(world, scene) else {
        return;
    };

    if let Some(mut held) = world.get_mut::<MechanicusPlay>(play) {
        let points = held.init_building_points;
        held.building_points.entry(entered.uid).or_insert(points);
    }
    notify_player(world, play, entered.uid);
}

/// Kept on the scene so the settle the end leads to still finds the play.
pub(super) fn keep_for_settle(world: &mut World, play: Entity, scene: Entity) {
    if let Some(held) = world.get::<MechanicusPlay>(play).cloned() {
        world.entity_mut(scene).insert(EndedMechanicus(held));
    }
}

/// Official `onSettleDungeon`'s settle event, for each settled player in the play.
pub(crate) fn on_dungeon_settled(world: &mut World, settled: &DungeonSettled) {
    let ended = take_ended::<EndedMechanicus>(world, settled.scene);
    if settled.result.outcome == DungeonOutcome::Cancel {
        return;
    }
    let running = scene_mechanicus_play(world, settled.scene)
        .and_then(|play| world.get::<MechanicusPlay>(play))
        .cloned();
    let Some(held) = running.or(ended.map(|ended| ended.0)) else {
        return;
    };
    let success = settled.result.outcome == DungeonOutcome::Success;

    for settle in &settled.players {
        if !held.building_points.contains_key(&settle.uid) {
            continue;
        }
        let event = MechanicusDungeonSettled {
            uid: settle.uid,
            dungeon_id: settled.dungeon_id,
            success,
            kill_monsters: held.kill_monsters,
        };
        emit(world, event);
    }
}

/// The scene's first mechanicus play, official `findPlay<MechanicusMultistagePlay>`.
fn scene_mechanicus_play(world: &World, scene: Entity) -> Option<Entity> {
    let plays = world.get::<SceneMultistagePlays>(scene)?;
    plays
        .0
        .values()
        .copied()
        .find(|play| world.get::<MechanicusPlay>(*play).is_some())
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
    use std::time::Duration;

    use open_shen_proto::game::{EnterType, MultistagePlayInfoNotify};
    use open_shen_types::{ConfigId, EntityId, ItemLimitType, MonsterId, Vec3};
    use open_shen_world_dungeon::{
        DungeonDef, DungeonOutcome, DungeonPhase, PassCond, PassLogic, PassRule, PassTracker,
        settle,
    };
    use open_shen_world_gadget::MonsterKind;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::MechanicusDungeonSettled;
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
    fn the_card_stage_runs_out_on_its_timer_so_the_next_round_builds() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let none = BTreeMap::new();

        start_stage(&mut harness.world, play, 5, BUILD, "build1", &none).unwrap();
        harness.advance(Duration::from_secs(5));
        start_stage(&mut harness.world, play, 0, KILL, "battle1", &none).unwrap();
        multistage::end_stage(&mut harness.world, play, true);
        let flip = start_stage(&mut harness.world, play, 30, FLIP_CARD, "card2", &none);
        let wait_seconds = held(&harness, play).card_flip_wait_seconds;
        harness.settle();
        harness.sequence();
        harness.advance(Duration::from_secs(30));
        let flip_end = harness.sequence();
        let build = start_stage(&mut harness.world, play, 78, BUILD, "build2", &none);

        assert!(flip.is_ok() && build.is_ok());
        assert_eq!(wait_seconds, 5);
        assert_eq!(flip_end, ["9 stage 63 1 2 1 card2"]);
    }

    #[test]
    fn a_kill_stage_end_grants_the_stage_bonus_to_every_player() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let none = BTreeMap::new();

        start_stage(world, play, 0, BUILD, "BuildStage_1", &none).unwrap();
        multistage::end_stage(world, play, true);
        let after_build = building_points(world, play, OWNER);
        multistage::set_value(world, play, "stage_bonus_building_points", 50).unwrap();
        start_stage(world, play, 0, KILL, "KillStage_1", &none).unwrap();
        multistage::end_stage(world, play, true);

        assert_eq!(after_build, 400);
        assert_eq!(building_points(world, play, OWNER), 450);
    }

    fn held(harness: &Harness, play: Entity) -> &MechanicusPlay {
        harness.world.get::<MechanicusPlay>(play).unwrap()
    }

    #[test]
    fn value_setters_keep_monsters_rounds_and_seconds_and_refuse_other_keys() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let values = BTreeMap::from([
            ("round".to_owned(), 2),
            ("rounds".to_owned(), 5),
            ("left_monsters".to_owned(), 7),
            ("max_escapable_monsters".to_owned(), 10),
            ("card_flip_wait_seconds".to_owned(), 8),
            ("building_stage_seconds".to_owned(), 30),
        ]);

        multistage::set_values(world, play, &values).unwrap();
        multistage::set_value(world, play, "escaped_monsters", 3).unwrap();
        multistage::set_value(world, play, "round", 1).unwrap();
        multistage::set_value(world, play, "escaped_monsters", 4).unwrap();
        let unknown = multistage::set_value(world, play, "coins", 1);

        assert!(matches!(unknown, Err(PlayError::NoPlayValueSetter(_))));
        let held = held(&harness, play);
        assert_eq!((held.round, held.rounds, held.left_monsters), (2, 5, 7));
        assert_eq!(
            (held.escaped_monsters, held.max_escapable_monsters),
            (4, 10)
        );
        assert_eq!(held.round_escaped, BTreeMap::from([(2, 4)]));
        assert_eq!(
            (held.card_flip_wait_seconds, held.building_stage_seconds),
            (8, 30)
        );
    }

    #[test]
    fn entrance_and_exit_points_need_a_map_point_row_and_clear_together() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;

        multistage::set_value(world, play, "add_entrance_point", MECHANICUS_POINT).unwrap();
        multistage::set_value(world, play, "add_entrance_point", 999).unwrap();
        multistage::set_value(world, play, "add_exit_point", MECHANICUS_POINT).unwrap();
        let before_clear = held(&harness, play).clone();
        let world = &mut harness.world;
        multistage::set_value(world, play, "clear_all_points", 0).unwrap();

        assert_eq!(before_clear.entrances, BTreeSet::from([MECHANICUS_POINT]));
        assert_eq!(before_clear.exits, BTreeSet::from([MECHANICUS_POINT]));
        let cleared = held(&harness, play);
        assert!(cleared.entrances.is_empty() && cleared.exits.is_empty());
    }

    #[test]
    fn can_use_skill_tells_the_scene_only_on_a_change() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        harness.drain();
        let world = &mut harness.world;

        multistage::set_value(world, play, "can_use_skill", 1).unwrap();
        multistage::set_value(world, play, "can_use_skill", 2).unwrap();
        multistage::set_value(world, play, "can_use_skill", 0).unwrap();

        let sent = harness.sent::<CanUseSkillNotify>();
        let flags: Vec<bool> = sent.iter().map(|(_, sent)| sent.is_can_use_skill).collect();
        assert_eq!(flags, [true, false]);
    }

    #[test]
    fn the_stage_info_carries_the_mechanicus_stage_round_and_players() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        multistage::set_value(world, play, "round", 2).unwrap();
        multistage::set_value(world, play, "add_exit_point", MECHANICUS_POINT).unwrap();
        harness.drain();

        let world = &mut harness.world;
        start_stage(world, play, 40, KILL, "KillStage_1", &BTreeMap::new()).unwrap();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let info = sent[0].1.info.clone().unwrap();
        let Some(InfoDetail::MechanicusInfo(mechanicus)) = info.detail else {
            panic!("no mechanicus_info");
        };
        assert_eq!(mechanicus.stage, InBattleMechanicusStageType::KILL);
        assert_eq!((mechanicus.round, mechanicus.total_round), (2, 3));
        assert_eq!(mechanicus.duration_ms, 40_000);
        assert_eq!(mechanicus.exit_list, [MECHANICUS_POINT]);
        let players: Vec<(u32, u32)> = mechanicus
            .player_list
            .iter()
            .map(|player| (player.uid, player.building_points))
            .collect();
        assert_eq!(players, [(OWNER.0, 400)]);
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

    fn kill(harness: &mut Harness, kill_score: u32) {
        let died = MonsterDied {
            scene: harness.scene(),
            entity_id: EntityId::from_raw(1),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            room: 0,
            killer: Some(OWNER),
            monster_id: MonsterId(1),
            group_id: CONTROL_GROUP,
            config_id: ConfigId(1),
            owners: vec![OWNER],
            script_drop_owners: vec![OWNER],
            kill_drop_owners: vec![OWNER],
            activity_drop_owners: vec![OWNER],
            kind: MonsterKind::Unknown,
            drop: None,
            drop_tag: None,
            drop_limit: ItemLimitType::NONE,
            level: 1,
            kill_drop: None,
            kill_score,
            climate_area: 0,
        };
        emit(&mut harness.world, died);
        harness.settle();
    }

    #[test]
    fn a_monster_death_counts_the_kill_and_grants_its_score_to_every_player() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.load_control_group();
        make_dungeon(&mut harness);
        let both = params(Some(3), Some(400));
        let play = init(&mut harness, &[OWNER, GUEST], &both).unwrap();

        kill(&mut harness, 30);
        kill(&mut harness, 0);

        assert_eq!(held(&harness, play).kill_monsters, 2);
        let points = [OWNER, GUEST].map(|uid| building_points(&harness.world, play, uid));
        assert_eq!(points, [430, 430]);
    }

    #[test]
    fn a_player_entering_after_the_start_joins_with_the_initial_points_and_hears_the_stage() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = play(&mut harness);
        add_building_points(&mut harness.world, play, OWNER, 50).unwrap();
        harness.drain();

        for uid in [GUEST, OWNER] {
            let entered = EnteredScene {
                uid,
                scene_id: BIG_WORLD,
                kind: SceneKind::BigWorld,
                owner_uid: OWNER,
                enter_type: EnterType::ENTER_SELF,
            };
            emit(&mut harness.world, entered);
        }
        harness.settle();
        kill(&mut harness, 30);

        let points = [OWNER, GUEST].map(|uid| building_points(&harness.world, play, uid));
        assert_eq!(points, [480, 430]);
        let told: Vec<Recipient> = harness
            .sent::<MultistagePlayInfoNotify>()
            .into_iter()
            .map(|(recipient, _)| recipient)
            .collect();
        assert_eq!(told, [Recipient::Player(GUEST), Recipient::Player(OWNER)]);
    }

    /// `play`, the owner a settling player of the dungeon.
    fn settling_play(harness: &mut Harness) -> Entity {
        let play = play(harness);
        let scene = harness.scene();
        let mut instance = harness.world.get_mut::<DungeonScene>(scene).unwrap();
        instance.players = vec![OWNER];
        play
    }

    #[test]
    fn a_settle_after_the_end_tells_each_play_player_its_kills_and_a_cancel_tells_nobody() {
        let mut won = Harness::new();
        let won_play = settling_play(&mut won);
        kill(&mut won, 10);
        let mut cancelled = Harness::new();
        settling_play(&mut cancelled);

        multistage::end(&mut won.world, won_play, true);
        let won_scene = won.scene();
        settle(&mut won.world, won_scene, DungeonOutcome::Success);
        won.settle();
        let cancelled_scene = cancelled.scene();
        settle(
            &mut cancelled.world,
            cancelled_scene,
            DungeonOutcome::Cancel,
        );
        cancelled.settle();

        let expected = MechanicusDungeonSettled {
            uid: OWNER,
            dungeon_id: DUNGEON,
            success: true,
            kill_monsters: 1,
        };
        assert_eq!(won.events::<MechanicusDungeonSettled>(), vec![expected]);
        assert!(cancelled.events::<MechanicusDungeonSettled>().is_empty());
    }
}
