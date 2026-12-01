//! Official `ChessMultistagePlay` and its `TowerDefensePlay` points, without cards or towers.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::multistage_play_info::Detail as InfoDetail;
use open_shen_proto::game::multistage_play_settle_notify::Detail as SettleDetail;
use open_shen_proto::game::{
    ChessMysteryInfo, ChessPlayerInfo, InBattleChessInfo, InBattleChessSettleInfo,
    MultistagePlayInfo, MultistagePlaySettleNotify,
};
use open_shen_types::{Retcode, Uid};
use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled};
use open_shen_world_group::find_group;
use open_shen_world_group::variable::set_variable;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::{players_in_scene, scene_entity};
use tracing::warn;

use super::{MultistagePlay, SceneMultistagePlays, take_ended};
use crate::error::PlayError;
use crate::events::ChessDungeonSettled;
use crate::gallery::scene_s;

/// Official `data::MultistageStageType` codes of the chess stages.
pub const BUILD: u32 = 7;
pub const KILL: u32 = 8;

/// Official 3.4's row holds only `chess_mp_building_point_factor_`, bounded to (0, 1].
const PARAMS_CONST: &str = "CONST_VALUE_CHESS_PARAMS";
const MAX_ESCAPABLE_VAR: &str = "max_escapable_monsters";

/// Official `regValueSetters`' keys.
pub(super) const VALUE_KEYS: [&str; 6] = [
    "round",
    "rounds",
    "left_monsters",
    "escaped_monsters",
    "max_escapable_monsters",
    "stage_bonus_building_points",
];

/// Filled by the game seam; until then no player has an opening chess.
#[derive(Resource, Clone, Copy)]
pub struct ChessReads {
    /// The level of the uid's opening `CHESS` activity, `None` offline or without one.
    pub level: fn(&World, Uid) -> Option<u32>,
}

impl Default for ChessReads {
    fn default() -> Self {
        Self { level: |_, _| None }
    }
}

/// Official `ChessMystery`, set whole by `SetChessMystery`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChessMystery {
    pub entrance_points: BTreeMap<u32, u32>,
    pub exit_point_ids: Vec<u32>,
    /// By round, each pool's id and entrance point in the script's order.
    pub pools: BTreeMap<u32, Vec<(u32, u32)>>,
}

/// Official `ChessPlayer` and `TowerDefensePlay::PlayerInfo` together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChessPlayer {
    pub level: u32,
    pub building_points: u32,
    pub cost_points: u32,
    pub obtained_points: u32,
}

#[derive(Component, Clone, Debug, Default)]
pub struct ChessPlay {
    pub map_id: u32,
    pub is_teach: bool,
    pub total_round: u32,
    /// Official `TowerDefensePlay::current_round_`, which only rises.
    pub round: u32,
    pub left_monsters: u32,
    pub escaped_monsters: u32,
    pub max_escapable_monsters: u32,
    pub stage_bonus_building_points: u32,
    pub round_escaped: BTreeMap<u32, u32>,
    pub kill_stage_seconds: BTreeMap<u32, u32>,
    /// A uid missing is "not in battle".
    pub players: BTreeMap<Uid, ChessPlayer>,
    pub mystery: ChessMystery,
}

/// The ended play's state on its scene, for the dungeon settle that follows the end.
#[derive(Component, Clone, Debug)]
struct EndedChess(ChessPlay);

/// Official `initByParamTable`; the card pools and banned card tags are not built.
pub(super) fn new(
    world: &World,
    scene: Entity,
    uids: &BTreeSet<Uid>,
    params: &BTreeMap<String, u32>,
) -> Result<ChessPlay, PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    let Some(dungeon) = world.get::<DungeonScene>(scene) else {
        return refused("chess needs a dungeon scene");
    };
    let data = &world.resource::<GameData>().0;
    let tables = &data.activity().chess;
    let Some(map) = tables.map_of_dungeon(dungeon.def.id.0) else {
        return refused("chess needs its dungeon's map row");
    };
    let total_round = params.get("rounds").copied().unwrap_or(0);
    if total_round == 0 {
        return refused("chess needs rounds");
    }

    let reads = world
        .get_resource::<ChessReads>()
        .copied()
        .unwrap_or_default();
    let mut players = BTreeMap::new();
    for uid in &dungeon.team {
        let Some(level) = (reads.level)(world, *uid) else {
            continue;
        };
        let Some(row) = tables.levels.get(level) else {
            warn!("chess level {level} of {uid} has no row");
            continue;
        };
        let player = ChessPlayer {
            level,
            building_points: row.initial_build,
            ..ChessPlayer::default()
        };
        players.insert(*uid, player);
    }
    if uids.iter().any(|uid| !dungeon.team.contains(uid)) {
        return refused("find chess player failed");
    }
    let valid_level = players.values().map(|player| player.level).max();
    let Some(level_row) = valid_level.and_then(|level| tables.levels.get(level)) else {
        return refused("no chess team player has a level row");
    };

    Ok(ChessPlay {
        map_id: map.chess_map_id,
        is_teach: map.is_teach_map,
        total_round,
        max_escapable_monsters: level_row.home_hp,
        players,
        ..ChessPlay::default()
    })
}

/// The rest of official `initByParamTable`, once the play is keyed: its group hears the limit.
pub(super) fn on_init(world: &mut World, play: Entity) {
    let Some(held) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (scene, group_id) = (held.scene, held.group);
    let limit = world
        .get::<ChessPlay>(play)
        .map_or(0, |chess| chess.max_escapable_monsters);
    let Some(group) = find_group(world, scene, group_id) else {
        return;
    };

    if let Err(error) = set_variable(world, group, MAX_ESCAPABLE_VAR, limit.into()) {
        warn!("group {group_id} kept no {MAX_ESCAPABLE_VAR}: {error}");
    }
}

/// Official `regValueSetters`; `max_escapable_monsters` only logs, as official.
pub(super) fn set_value(
    world: &mut World,
    play: Entity,
    key: &str,
    value: u32,
) -> Result<(), PlayError> {
    let mut chess = world
        .get_mut::<ChessPlay>(play)
        .ok_or(PlayError::MultistageRefused("not a chess play"))?;
    match key {
        "round" if value > chess.round => chess.round = value,
        "round" => warn!("chess round {value} is not past {}", chess.round),
        "rounds" => chess.total_round = value,
        "left_monsters" => chess.left_monsters = value,
        "escaped_monsters" => set_escaped_monsters(&mut chess, value),
        "max_escapable_monsters" => {}
        "stage_bonus_building_points" => chess.stage_bonus_building_points = value,
        _ => return Err(PlayError::NoPlayValueSetter(key.to_owned())),
    }
    Ok(())
}

/// Official `setEscapedMonsters`: a rise also counts toward the current round.
fn set_escaped_monsters(chess: &mut ChessPlay, value: u32) {
    if value > chess.escaped_monsters {
        let round = chess.round_escaped.entry(chess.round).or_default();
        *round += value - chess.escaped_monsters;
    }
    chess.escaped_monsters = value;
}

/// Official `onStageEnd`: a kill stage's seconds by round.
pub(super) fn on_stage_end(world: &mut World, play: Entity) {
    let Some(held) = world.get::<MultistagePlay>(play) else {
        return;
    };
    if held.stage_type != KILL {
        return;
    }
    let seconds = scene_s(world, held.scene).saturating_sub(held.begin_s);

    if let Some(mut chess) = world.get_mut::<ChessPlay>(play) {
        let round = chess.round;
        chess.kill_stage_seconds.insert(round, seconds);
    }
}

/// Kept on the scene so the settle the end leads to still finds the play.
pub(super) fn on_end(world: &mut World, play: Entity, scene: Entity) {
    if let Some(chess) = world.get::<ChessPlay>(play).cloned() {
        world.entity_mut(scene).insert(EndedChess(chess));
    }
}

/// Official `toClient`'s `chess_info`; no cards, so no candidates or selected cards.
pub(super) fn fill(world: &World, play: Entity, info: &mut MultistagePlayInfo) {
    let Some(chess) = world.get::<ChessPlay>(play) else {
        return;
    };
    let player_info_map = chess
        .players
        .iter()
        .map(|(uid, player)| (uid.0, player_info(*uid, player)))
        .collect();
    let mystery_info = ChessMysteryInfo {
        entrance_point_map: chess.mystery.entrance_points.clone().into_iter().collect(),
        exit_point_id_list: chess.mystery.exit_point_ids.clone(),
        ..ChessMysteryInfo::default()
    };

    info.detail = Some(InfoDetail::ChessInfo(InBattleChessInfo {
        round: chess.round,
        total_round: chess.total_round,
        left_monsters: chess.left_monsters,
        escaped_monsters: chess.escaped_monsters,
        max_escapable_monsters: chess.max_escapable_monsters,
        player_info_map,
        mystery_info: Some(mystery_info),
        ..InBattleChessInfo::default()
    }));
}

fn player_info(uid: Uid, player: &ChessPlayer) -> ChessPlayerInfo {
    ChessPlayerInfo {
        uid: uid.0,
        building_points: player.building_points,
        ..ChessPlayerInfo::default()
    }
}

/// 0 for a uid not in the play.
pub fn building_points(world: &World, play: Entity, uid: Uid) -> u32 {
    world
        .get::<ChessPlay>(play)
        .and_then(|chess| chess.players.get(&uid))
        .map_or(0, |player| player.building_points)
}

/// Official `addBuildingPoints`, or `subBuildingPoints` of the magnitude below 0.
///
/// A uid out of the scene changes nothing and passes, as official; a short subtraction is 9254.
pub fn add_building_points(
    world: &mut World,
    play: Entity,
    uid: Uid,
    delta: i32,
) -> Result<(), Retcode> {
    let held = world.get::<MultistagePlay>(play).ok_or(Retcode::FAIL)?;
    let present = players_in_scene(world, held.scene);
    if !present.contains(&uid) {
        return Ok(());
    }
    let active = world.get::<ChessPlay>(play).map_or(0, |chess| {
        chess
            .players
            .keys()
            .filter(|player| present.contains(player))
            .count()
    });
    let factor = mp_factor(world);

    let mut chess = world.get_mut::<ChessPlay>(play).ok_or(Retcode::FAIL)?;
    let player = chess.players.get_mut(&uid).ok_or(Retcode::FAIL)?;
    if delta < 0 {
        let cost = delta.unsigned_abs();
        player.building_points = player
            .building_points
            .checked_sub(cost)
            .ok_or(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT)?;
        player.cost_points = player.cost_points.saturating_add(cost);
        return Ok(());
    }

    let gain = if active > 1 {
        scaled(delta, factor)
    } else {
        delta.unsigned_abs()
    };
    player.building_points = player
        .building_points
        .checked_add(gain)
        .ok_or(Retcode::FAIL)?;
    player.obtained_points = player.obtained_points.saturating_add(gain);
    Ok(())
}

/// Official's float product truncated back to a whole number.
fn scaled(delta: i32, factor: f32) -> u32 {
    let product = (delta as f32 * factor) as i32;
    product.unsigned_abs()
}

/// 1 without the const, so a pack lacking it scales nothing.
fn mp_factor(world: &World) -> f32 {
    let data = &world.resource::<GameData>().0;
    let slots = data.item().const_values.get(PARAMS_CONST);
    let factor = slots
        .and_then(|slots| slots.first())
        .and_then(|slot| slot.parse::<f32>().ok());
    factor
        .filter(|factor| *factor > 0.0 && *factor <= 1.0)
        .unwrap_or(1.0)
}

/// Official `setChessMystery`; false for a play that is not a chess one.
pub fn set_mystery(world: &mut World, play: Entity, mystery: ChessMystery) -> bool {
    let Some(mut chess) = world.get_mut::<ChessPlay>(play) else {
        return false;
    };
    chess.mystery = mystery;
    true
}

/// Official `getMonsterPoolIdVecByRound`: the round's pool ids, empty for a round with none.
pub fn monster_pools(world: &World, play: Entity, round: u32) -> Vec<u32> {
    let pools = world
        .get::<ChessPlay>(play)
        .and_then(|chess| chess.mystery.pools.get(&round));
    pools
        .map(|pools| pools.iter().map(|(pool_id, _)| *pool_id).collect())
        .unwrap_or_default()
}

/// Official `onDungeonSettle` for each settled player in the play; a cancel settles nothing.
pub(crate) fn on_dungeon_settled(world: &mut World, settled: &DungeonSettled) {
    let ended = take_ended::<EndedChess>(world, settled.scene);
    if settled.result.outcome == DungeonOutcome::Cancel {
        return;
    }
    let Some(chess) = settled_chess(world, settled.scene, ended) else {
        return;
    };
    let success = settled.result.outcome == DungeonOutcome::Success;
    let scene_time_ms = world
        .get::<PausableClock>(settled.scene)
        .map_or(0, PausableClock::now_ms);

    let reads = world
        .get_resource::<ChessReads>()
        .copied()
        .unwrap_or_default();
    for settle in &settled.players {
        let uid = settle.uid;
        if !chess.players.contains_key(&uid) || (reads.level)(world, uid).is_none() {
            continue;
        }
        let info = InBattleChessSettleInfo {
            is_success: success,
            scene_time_ms,
            ..InBattleChessSettleInfo::default()
        };
        let notify = MultistagePlaySettleNotify {
            detail: Some(SettleDetail::ChessSettleInfo(info)),
            ..MultistagePlaySettleNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
        let event = ChessDungeonSettled {
            uid,
            dungeon_id: settled.dungeon_id,
            success,
        };
        emit(world, event);
    }
}

/// Official `onLeaveScene`'s punish case; ask from a leave hook, the last leaver's scene goes next.
pub fn leaves_running_play(world: &World, player: Entity) -> bool {
    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return false;
    };
    let unsettled = world.get::<DungeonScene>(scene).is_some_and(|dungeon| {
        matches!(dungeon.phase, DungeonPhase::Created | DungeonPhase::Running)
    });
    let plays = world.get::<SceneMultistagePlays>(scene);
    let running = plays
        .into_iter()
        .flat_map(|plays| plays.0.values())
        .any(|play| world.get::<ChessPlay>(*play).is_some());

    unsettled && running
}

/// The scene's running chess play, else the one that ended on it.
fn settled_chess(world: &World, scene: Entity, ended: Option<EndedChess>) -> Option<ChessPlay> {
    let plays = world.get::<SceneMultistagePlays>(scene);
    let running = plays
        .into_iter()
        .flat_map(|plays| plays.0.values())
        .find_map(|play| world.get::<ChessPlay>(*play));
    running.cloned().or(ended.map(|ended| ended.0))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use open_shen_proto::game::MultistagePlayInfoNotify;
    use open_shen_world_dungeon::{DungeonDef, settle};
    use open_shen_world_group::variable::variable;
    use open_shen_world_scene::enter::leave_world;
    use open_shen_world_scene::info::InfoHooks;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::multistage::{self, find, start_stage};
    use crate::testing::*;

    const CHESS: u32 = 5;

    fn rounds(rounds: u32) -> BTreeMap<String, u32> {
        BTreeMap::from([("rounds".to_owned(), rounds)])
    }

    /// Owner at chess level 2, the guest at level 1, anyone else without an opening chess.
    fn levels(_: &World, uid: Uid) -> Option<u32> {
        match uid {
            OWNER => Some(2),
            GUEST => Some(1),
            _ => None,
        }
    }

    fn make_dungeon(harness: &mut Harness, team: &[Uid]) {
        let scene = harness.scene();
        let def = DungeonDef::resolve(harness.world.resource::<GameData>(), DUNGEON).unwrap();
        let mut instance = DungeonScene::new(def, OWNER, None);
        instance.team = team.iter().copied().collect();
        instance.players = team.to_vec();
        harness.world.entity_mut(scene).insert(instance);
    }

    fn init(harness: &mut Harness, params: &BTreeMap<String, u32>) -> Result<Entity, PlayError> {
        let scene = harness.scene();
        let players = BTreeSet::from([OWNER]);
        multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            CHESS,
            players,
            params,
        )
    }

    fn play(harness: &mut Harness, team: &[Uid]) -> Entity {
        harness.world.insert_resource(ChessReads { level: levels });
        harness.load_control_group();
        make_dungeon(harness, team);
        init(harness, &rounds(3)).unwrap()
    }

    fn chess(harness: &Harness, play: Entity) -> &ChessPlay {
        harness.world.get::<ChessPlay>(play).unwrap()
    }

    #[test]
    fn init_needs_a_dungeon_with_a_map_rounds_and_a_levelled_team_player() {
        let mut harness = Harness::new();
        let group = harness.load_control_group();

        let open_world = init(&mut harness, &rounds(3));
        make_dungeon(&mut harness, &[OWNER, Uid(77)]);
        let no_level = init(&mut harness, &rounds(3));
        harness.world.insert_resource(ChessReads { level: levels });
        let no_rounds = init(&mut harness, &rounds(0));
        let made = init(&mut harness, &rounds(3)).unwrap();

        assert!(open_world.is_err() && no_level.is_err() && no_rounds.is_err());
        let held = chess(&harness, made);
        assert_eq!(
            (held.map_id, held.is_teach, held.total_round),
            (CHESS_MAP, true, 3)
        );
        assert_eq!(held.max_escapable_monsters, 25);
        let owner = held.players[&OWNER];
        assert_eq!(
            (owner.level, owner.building_points),
            (2, CHESS_INITIAL_BUILD[1])
        );
        assert_eq!(held.players.len(), 1);
        let limit = variable(&harness.world, group, "max_escapable_monsters");
        assert_eq!(limit, Some(25));
    }

    #[test]
    fn the_highest_team_level_sets_the_escape_limit_and_each_player_starts_at_their_own() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = play(&mut harness, &[GUEST, OWNER]);

        let held = chess(&harness, play);
        assert_eq!(held.max_escapable_monsters, 25);
        assert_eq!(held.players[&GUEST].building_points, CHESS_INITIAL_BUILD[0]);
        assert_eq!(held.players[&OWNER].building_points, CHESS_INITIAL_BUILD[1]);
    }

    #[test]
    fn building_points_add_subtract_and_answer_officials_codes() {
        let mut harness = Harness::new();
        let play = play(&mut harness, &[OWNER]);
        let start = CHESS_INITIAL_BUILD[1];
        let world = &mut harness.world;

        add_building_points(world, play, OWNER, 100).unwrap();
        add_building_points(world, play, OWNER, -600).unwrap();
        let short = add_building_points(world, play, OWNER, -(start as i32));
        let absent = add_building_points(world, play, Uid(77), 5);

        assert_eq!(
            short,
            Err(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT)
        );
        assert_eq!(absent, Ok(()));
        assert_eq!(building_points(world, play, OWNER), start - 500);
        assert_eq!(building_points(world, play, Uid(77)), 0);
        let owner = chess(&harness, play).players[&OWNER];
        assert_eq!((owner.obtained_points, owner.cost_points), (100, 600));
    }

    #[test]
    fn a_coop_play_scales_gains_by_the_chess_factor_and_not_costs() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = play(&mut harness, &[OWNER, GUEST]);
        let start = CHESS_INITIAL_BUILD[0];
        let world = &mut harness.world;

        add_building_points(world, play, GUEST, 105).unwrap();
        add_building_points(world, play, GUEST, -100).unwrap();

        assert_eq!(building_points(world, play, GUEST), start + 63 - 100);
    }

    #[test]
    fn a_scene_player_outside_the_play_is_refused() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = play(&mut harness, &[OWNER]);

        let refused = add_building_points(&mut harness.world, play, GUEST, 5);

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn value_setters_keep_rounds_and_escapes_and_refuse_other_keys() {
        let mut harness = Harness::new();
        let play = play(&mut harness, &[OWNER]);
        let world = &mut harness.world;

        multistage::set_value(world, play, "round", 2).unwrap();
        multistage::set_value(world, play, "escaped_monsters", 3).unwrap();
        multistage::set_value(world, play, "round", 1).unwrap();
        multistage::set_value(world, play, "escaped_monsters", 1).unwrap();
        multistage::set_value(world, play, "round", 3).unwrap();
        multistage::set_value(world, play, "escaped_monsters", 4).unwrap();
        let values = BTreeMap::from([
            ("left_monsters".to_owned(), 9),
            ("max_escapable_monsters".to_owned(), 99),
            ("rounds".to_owned(), 5),
            ("stage_bonus_building_points".to_owned(), 40),
        ]);
        multistage::set_values(world, play, &values).unwrap();
        let unknown = multistage::set_value(world, play, "coins", 1);

        assert!(matches!(unknown, Err(PlayError::NoPlayValueSetter(_))));
        let held = chess(&harness, play);
        assert_eq!(
            (held.round, held.total_round, held.left_monsters),
            (3, 5, 9)
        );
        assert_eq!(
            (held.escaped_monsters, held.max_escapable_monsters),
            (4, 25)
        );
        assert_eq!(held.stage_bonus_building_points, 40);
        assert_eq!(held.round_escaped, BTreeMap::from([(2, 3), (3, 3)]));
    }

    #[test]
    fn the_mystery_names_each_rounds_pools_in_order() {
        let mut harness = Harness::new();
        let play = play(&mut harness, &[OWNER]);
        let mystery = ChessMystery {
            entrance_points: BTreeMap::from([(1, 11)]),
            exit_point_ids: vec![21],
            pools: BTreeMap::from([(1, vec![(303, 11), (301, 12)]), (2, vec![(305, 11)])]),
        };

        let empty = monster_pools(&harness.world, play, 1);
        assert!(set_mystery(&mut harness.world, play, mystery));

        assert!(empty.is_empty());
        assert_eq!(monster_pools(&harness.world, play, 1), vec![303, 301]);
        assert_eq!(monster_pools(&harness.world, play, 2), vec![305]);
        assert!(monster_pools(&harness.world, play, 3).is_empty());
    }

    #[test]
    fn a_kill_stage_keeps_its_seconds_by_round() {
        let mut harness = Harness::new();
        let play = play(&mut harness, &[OWNER]);
        let none = BTreeMap::new();
        multistage::set_value(&mut harness.world, play, "round", 1).unwrap();

        start_stage(&mut harness.world, play, 0, BUILD, "BuildStage_1", &none).unwrap();
        harness.advance(Duration::from_secs(5));
        multistage::end_stage(&mut harness.world, play, true);
        start_stage(&mut harness.world, play, 0, KILL, "KillStage_1", &none).unwrap();
        harness.advance(Duration::from_secs(12));
        multistage::end_stage(&mut harness.world, play, true);

        assert_eq!(
            chess(&harness, play).kill_stage_seconds,
            BTreeMap::from([(1, 12)])
        );
    }

    #[test]
    fn the_stage_info_carries_the_rounds_points_and_mystery() {
        let mut harness = Harness::new();
        let play = play(&mut harness, &[OWNER]);
        let mystery = ChessMystery {
            entrance_points: BTreeMap::from([(1, 11)]),
            exit_point_ids: vec![21],
            ..ChessMystery::default()
        };
        set_mystery(&mut harness.world, play, mystery);
        multistage::set_value(&mut harness.world, play, "round", 1).unwrap();
        harness.drain();

        start_stage(
            &mut harness.world,
            play,
            0,
            BUILD,
            "BuildStage_1",
            &BTreeMap::new(),
        )
        .unwrap();
        harness.settle();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let info = sent[0].1.info.clone().unwrap();
        assert_eq!(info.play_type, CHESS);
        let Some(InfoDetail::ChessInfo(chess_info)) = info.detail else {
            panic!("no chess info");
        };
        assert_eq!((chess_info.round, chess_info.total_round), (1, 3));
        assert_eq!(chess_info.max_escapable_monsters, 25);
        let owner = &chess_info.player_info_map[&OWNER.0];
        assert_eq!(
            (owner.uid, owner.building_points),
            (OWNER.0, CHESS_INITIAL_BUILD[1])
        );
        let mystery = chess_info.mystery_info.unwrap();
        assert_eq!(mystery.entrance_point_map[&1], 11);
        assert_eq!(mystery.exit_point_id_list, vec![21]);
    }

    #[test]
    fn a_settle_after_the_end_tells_each_chess_player_and_a_cancel_tells_nobody() {
        let mut won = Harness::new();
        let won_play = play(&mut won, &[OWNER]);
        let mut cancelled = Harness::new();
        play(&mut cancelled, &[OWNER]);
        won.drain();
        cancelled.drain();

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

        let expected = ChessDungeonSettled {
            uid: OWNER,
            dungeon_id: DUNGEON,
            success: true,
        };
        assert_eq!(won.events::<ChessDungeonSettled>(), vec![expected]);
        let notifies = won.sent::<MultistagePlaySettleNotify>();
        let Some(SettleDetail::ChessSettleInfo(info)) = &notifies[0].1.detail else {
            panic!("no chess settle info");
        };
        assert!(info.is_success);
        assert!(cancelled.events::<ChessDungeonSettled>().is_empty());
        assert_eq!(find(&won.world, won_scene, CONTROL_GROUP, 1), None);
    }

    #[derive(Resource, Default)]
    struct Punished(Vec<Uid>);

    fn punish_leaver(world: &mut World, player: Entity) {
        let uid = world.get::<PlayerUid>(player).unwrap().0;
        if leaves_running_play(world, player) {
            world
                .get_resource_or_insert_with(Punished::default)
                .0
                .push(uid);
        }
    }

    fn punished(harness: &mut Harness) -> Vec<Uid> {
        let punished = harness.world.remove_resource::<Punished>();
        punished.unwrap_or_default().0
    }

    fn hook_punishes(harness: &mut Harness) {
        let mut hooks = harness.world.resource_mut::<InfoHooks>();
        hooks.player_leaving.push(punish_leaver);
    }

    #[test]
    fn a_guest_moving_out_of_a_running_chess_play_is_punished() {
        let mut harness = Harness::new();
        harness.add_guest();
        play(&mut harness, &[OWNER, GUEST]);
        hook_punishes(&mut harness);

        harness.transfer(GUEST, OTHER_SCENE);

        assert_eq!(punished(&mut harness), [GUEST]);
    }

    #[test]
    fn the_last_player_leaving_the_world_mid_play_is_punished_before_the_scene_goes() {
        let mut harness = Harness::new();
        play(&mut harness, &[OWNER]);
        hook_punishes(&mut harness);
        let (player, scene) = (harness.player(OWNER), harness.scene());

        leave_world(&mut harness.world, player);
        despawn_scene(&mut harness.world, scene);
        harness.settle();

        assert_eq!(punished(&mut harness), [OWNER]);
    }

    #[test]
    fn leaving_after_the_settle_or_without_a_chess_play_punishes_nobody() {
        let mut settled = Harness::new();
        let play = play(&mut settled, &[OWNER]);
        let mut no_play = Harness::new();
        no_play.load_control_group();
        make_dungeon(&mut no_play, &[OWNER]);
        hook_punishes(&mut settled);
        hook_punishes(&mut no_play);

        multistage::end(&mut settled.world, play, true);
        let scene = settled.scene();
        settle(&mut settled.world, scene, DungeonOutcome::Success);
        settled.settle();
        let settled_player = settled.player(OWNER);
        leave_world(&mut settled.world, settled_player);
        let no_play_player = no_play.player(OWNER);
        leave_world(&mut no_play.world, no_play_player);

        assert!(punished(&mut settled).is_empty());
        assert!(punished(&mut no_play).is_empty());
    }

    #[test]
    fn set_values_with_a_key_no_setter_knows_sets_none() {
        let mut harness = Harness::new();
        let play = play(&mut harness, &[OWNER]);
        let values = BTreeMap::from([("left_monsters".to_owned(), 9), ("unknown".to_owned(), 1)]);

        let refused = multistage::set_values(&mut harness.world, play, &values);

        assert!(matches!(refused, Err(PlayError::NoPlayValueSetter(key)) if key == "unknown"));
        assert_eq!(chess(&harness, play).left_monsters, 0);
    }

    #[test]
    fn init_refuses_a_play_uid_outside_the_dungeon_team() {
        let mut harness = Harness::new();
        harness.world.insert_resource(ChessReads { level: levels });
        harness.load_control_group();
        make_dungeon(&mut harness, &[OWNER]);
        let scene = harness.scene();
        let players = BTreeSet::from([OWNER, GUEST]);

        let refused = multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            CHESS,
            players,
            &rounds(3),
        );

        assert!(matches!(refused, Err(PlayError::MultistageRefused(_))));
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 1), None);
    }

    #[test]
    fn a_settle_after_the_chess_closed_tells_nobody() {
        let mut harness = Harness::new();
        play(&mut harness, &[OWNER]);
        harness.drain();
        harness
            .world
            .insert_resource(ChessReads { level: |_, _| None });

        let scene = harness.scene();
        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();

        assert!(harness.events::<ChessDungeonSettled>().is_empty());
        assert!(harness.sent::<MultistagePlaySettleNotify>().is_empty());
    }

    #[test]
    fn a_restart_in_place_settles_without_the_last_runs_chess() {
        let mut harness = Harness::new();
        let play = play(&mut harness, &[OWNER]);
        multistage::end(&mut harness.world, play, true);
        let scene = harness.scene();
        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();

        make_dungeon(&mut harness, &[OWNER]);
        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();

        assert_eq!(harness.events::<ChessDungeonSettled>().len(), 1);
    }
}
