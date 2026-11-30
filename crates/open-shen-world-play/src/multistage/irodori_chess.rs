//! Official `IrodoriChessMultistagePlay` and its `IrodoriTowerDefensePlay`, without cards or gears.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::multistage_play_info::Detail as InfoDetail;
use open_shen_proto::game::{
    InBattleIrodoriChessInfo, IrodoriChessMysteryInfo, MultistagePlayInfo,
};
use open_shen_types::{Retcode, Uid};
use open_shen_world_ability::key_hash;
use open_shen_world_combat::{HpReason, kill};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_gadget::gadget::Gadget;
use open_shen_world_scene::scene::players_in_scene;
use tracing::warn;

use super::MultistagePlay;
use crate::error::PlayError;

/// Official `data::MultistageStageType` codes of the Irodori chess stages.
pub const BUILD: u32 = 9;
pub const KILL: u32 = 10;

/// Official `regValueSetters`' only key.
pub(super) const VALUE_KEYS: [&str; 1] = ["left_monsters"];

/// Official `IrodoriChessDungeonContext`, on the dungeon scene its entry set it for.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct IrodoriChessContext {
    pub card_ids: BTreeSet<u32>,
    pub level_id: u32,
    pub is_hard_map: bool,
}

#[derive(Component, Clone, Debug, Default)]
pub struct IrodoriChessPlay {
    /// The dungeon team's only player.
    pub player: Uid,
    pub building_points: u32,
    pub map_id: u32,
    pub entrances: Vec<u32>,
    pub exits: Vec<u32>,
    pub context: IrodoriChessContext,
    pub left_monsters: u32,
    /// Official `max_monsters_`, the most `left_monsters` ever held.
    pub max_monsters: u32,
    /// By tower gadget id, the values `AddIrodoriChessTowerServerGlobalValue` added.
    pub tower_values: BTreeMap<u32, BTreeMap<String, f32>>,
}

/// Official `IrodoriTowerDefensePlay::init`.
pub(super) fn new(world: &World, scene: Entity) -> Result<IrodoriChessPlay, PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    let Some(dungeon) = world.get::<DungeonScene>(scene) else {
        return refused("Irodori chess needs a dungeon scene");
    };
    let data = &world.resource::<GameData>().0;
    let Some(map) = data
        .activity()
        .irodori_chess
        .map_of_dungeon(dungeon.def.id.0)
    else {
        return refused("the dungeon has no Irodori chess map");
    };
    let mut team = dungeon.team.iter();
    let (Some(player), None) = (team.next(), team.next()) else {
        return refused("Irodori chess needs a team of one");
    };
    let Some(context) = world.get::<IrodoriChessContext>(scene) else {
        return refused("the dungeon was not entered as Irodori chess");
    };

    Ok(IrodoriChessPlay {
        player: *player,
        building_points: map.init_building_points,
        map_id: map.map_id,
        entrances: map.entrance_point_list.clone(),
        exits: map.exit_point_list.clone(),
        context: context.clone(),
        ..IrodoriChessPlay::default()
    })
}

/// Official `initStage`: only the build and kill stages.
pub(super) fn init_stage(stage_type: u32) -> Result<(), PlayError> {
    match stage_type {
        BUILD | KILL => Ok(()),
        _ => Err(PlayError::MultistageRefused(
            "Irodori chess runs only build and kill stages",
        )),
    }
}

/// Official `setLeftMonsters`; its `IrodoriChessLeftMonsterNotify` has no command to send.
pub(super) fn set_value(
    world: &mut World,
    play: Entity,
    key: &str,
    value: u32,
) -> Result<(), PlayError> {
    if key != "left_monsters" {
        return Err(PlayError::NoPlayValueSetter(key.to_owned()));
    }
    let mut held = world
        .get_mut::<IrodoriChessPlay>(play)
        .ok_or(PlayError::MultistageRefused("not an Irodori chess play"))?;
    held.left_monsters = value;
    held.max_monsters = held.max_monsters.max(value);

    Ok(())
}

/// Official `toClient`'s `irodori_chess_info`, without the settle score or entrance details.
pub(super) fn fill(world: &World, play: Entity, info: &mut MultistagePlayInfo) {
    let Some(held) = world.get::<IrodoriChessPlay>(play) else {
        return;
    };
    let mystery_info = IrodoriChessMysteryInfo {
        entrance_point_id_list: held.entrances.clone(),
        exit_point_id_list: held.exits.clone(),
        ..IrodoriChessMysteryInfo::default()
    };

    info.detail = Some(InfoDetail::IrodoriChessInfo(InBattleIrodoriChessInfo {
        mystery_info: Some(mystery_info),
        selected_card_id_list: held.context.card_ids.iter().copied().collect(),
        left_monsters: held.left_monsters,
        building_points: held.building_points,
        ..InBattleIrodoriChessInfo::default()
    }));
}

/// 0 for a play that is not an Irodori chess one.
pub fn building_points(world: &World, play: Entity) -> u32 {
    world
        .get::<IrodoriChessPlay>(play)
        .map_or(0, |held| held.building_points)
}

/// Official `addBuildingPoints` or `subBuildingPoints`; the player off the scene passes unchanged.
pub fn add_building_points(world: &mut World, play: Entity, delta: i32) -> Result<(), Retcode> {
    let player = world
        .get::<IrodoriChessPlay>(play)
        .ok_or(Retcode::FAIL)?
        .player;
    let scene = world
        .get::<MultistagePlay>(play)
        .ok_or(Retcode::FAIL)?
        .scene;
    if !players_in_scene(world, scene).contains(&player) {
        warn!("Irodori chess player {player:?} is not in the scene");
        return Ok(());
    }
    let mut held = world
        .get_mut::<IrodoriChessPlay>(play)
        .ok_or(Retcode::FAIL)?;
    let changed = if delta < 0 {
        held.building_points
            .checked_sub(delta.unsigned_abs())
            .ok_or(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT)
    } else {
        held.building_points
            .checked_add(delta.unsigned_abs())
            .ok_or(Retcode::FAIL)
    };
    held.building_points = changed?;

    Ok(())
}

/// Official `getSelectedCards`: the entry's cards.
pub fn selected_cards(world: &World, play: Entity) -> Vec<u32> {
    world
        .get::<IrodoriChessPlay>(play)
        .map(|held| held.context.card_ids.iter().copied().collect())
        .unwrap_or_default()
}

/// Official `killTowerByScript`: only a tower gadget dies.
pub fn destroy_tower(world: &mut World, gadget: Entity) -> Result<(), PlayError> {
    let gadget_id = world
        .get::<Gadget>(gadget)
        .ok_or(PlayError::MultistageRefused("not a gadget"))?
        .gadget_id;
    let data = &world.resource::<GameData>().0;
    if !data.activity().irodori_chess.is_tower_gadget(gadget_id.0) {
        return Err(PlayError::MultistageRefused("not an Irodori chess tower"));
    }

    kill(world, gadget, HpReason::SubScript, None);

    Ok(())
}

/// Kept per tower gadget id, 0 meaning every tower; the foundation part that reads them is unbuilt.
pub fn add_tower_values(
    world: &mut World,
    play: Entity,
    gadget_id: u32,
    values: BTreeMap<String, f32>,
) -> Result<(), PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    let tables = &world.resource::<GameData>().0.activity().irodori_chess;
    let towers: Vec<u32> = if gadget_id == 0 {
        tables.gears.iter().map(|gear| gear.gadget_id).collect()
    } else if tables.is_tower_gadget(gadget_id) {
        vec![gadget_id]
    } else {
        return refused("not an Irodori chess tower");
    };
    // Official refuses keys outside its ability strings; lacking that table, only the empty key.
    if values.keys().any(|key| key_hash(key).0.0 == 0) {
        return refused("a tower value key hashes to 0");
    }
    let Some(mut held) = world.get_mut::<IrodoriChessPlay>(play) else {
        return refused("not an Irodori chess play");
    };

    for tower in towers {
        let tower = held.tower_values.entry(tower).or_default();
        for (key, value) in &values {
            *tower.entry(key.clone()).or_default() += value;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::MultistagePlayInfoNotify;
    use open_shen_world_dungeon::DungeonDef;
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::member;

    use super::*;
    use crate::multistage::{self, find, start_stage};
    use crate::testing::*;

    const IRODORI_CHESS: u32 = 6;

    fn make_dungeon(harness: &mut Harness, team: &[Uid]) {
        let scene = harness.scene();
        let def = DungeonDef::resolve(harness.world.resource::<GameData>(), DUNGEON).unwrap();
        let mut instance = DungeonScene::new(def, OWNER, None);
        instance.team = team.iter().copied().collect();
        instance.players = team.to_vec();
        harness.world.entity_mut(scene).insert(instance);
    }

    fn context() -> IrodoriChessContext {
        IrodoriChessContext {
            card_ids: BTreeSet::from([9, 7]),
            level_id: 1,
            is_hard_map: false,
        }
    }

    fn init(harness: &mut Harness) -> Result<Entity, PlayError> {
        let scene = harness.scene();
        let players = BTreeSet::from([OWNER]);
        multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            IRODORI_CHESS,
            players,
            &BTreeMap::new(),
        )
    }

    fn play(harness: &mut Harness) -> Entity {
        harness.load_control_group();
        make_dungeon(harness, &[OWNER]);
        let scene = harness.scene();
        harness.world.entity_mut(scene).insert(context());
        init(harness).unwrap()
    }

    fn held(harness: &Harness, play: Entity) -> &IrodoriChessPlay {
        harness.world.get::<IrodoriChessPlay>(play).unwrap()
    }

    #[test]
    fn init_needs_a_dungeon_with_its_map_a_lone_team_player_and_the_entry_context() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        let scene = harness.scene();

        let open_world = init(&mut harness);
        make_dungeon(&mut harness, &[OWNER, GUEST]);
        let two_players = init(&mut harness);
        make_dungeon(&mut harness, &[OWNER]);
        let no_context = init(&mut harness);
        let keyed_after_refusals = find(&harness.world, scene, CONTROL_GROUP, 1);
        harness.world.entity_mut(scene).insert(context());
        let made = init(&mut harness).unwrap();

        assert!(open_world.is_err() && two_players.is_err() && no_context.is_err());
        assert_eq!(keyed_after_refusals, None);
        let held = held(&harness, made);
        assert_eq!((held.player, held.building_points), (OWNER, IRODORI_POINTS));
        assert_eq!(
            (held.entrances.as_slice(), held.exits.as_slice()),
            (&[1, 2][..], &[3][..])
        );
        assert_eq!(held.context, context());
    }

    #[test]
    fn building_points_add_subtract_and_answer_officials_codes() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;

        add_building_points(world, play, 100).unwrap();
        add_building_points(world, play, -300).unwrap();
        let too_few = add_building_points(world, play, -10_000);
        add_building_points(world, play, i32::MAX).unwrap();
        let overflow = add_building_points(world, play, i32::MAX);

        assert_eq!(
            too_few,
            Err(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT)
        );
        assert_eq!(overflow, Err(Retcode::FAIL));
        let expected = IRODORI_POINTS - 200 + i32::MAX.unsigned_abs();
        assert_eq!(building_points(world, play), expected);
    }

    #[test]
    fn only_the_build_and_kill_stages_run() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let none = BTreeMap::new();

        let build = start_stage(world, play, 60, BUILD, "BuildStage_1", &none);
        let kill = start_stage(world, play, 60, KILL, "KillStage_1", &none);
        let other = start_stage(world, play, 60, 3, "IdleStage_1", &none);

        assert!(build.is_ok() && kill.is_ok());
        assert!(other.is_err());
    }

    #[test]
    fn left_monsters_is_its_only_value_and_the_most_held_is_kept() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;

        multistage::set_value(world, play, "left_monsters", 12).unwrap();
        multistage::set_value(world, play, "left_monsters", 5).unwrap();
        let rounds = multistage::set_value(world, play, "rounds", 3);

        assert!(matches!(rounds, Err(PlayError::NoPlayValueSetter(_))));
        let held = held(&harness, play);
        assert_eq!((held.left_monsters, held.max_monsters), (5, 12));
    }

    #[test]
    fn the_stage_info_carries_the_points_cards_and_map_points() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        harness.drain();

        let world = &mut harness.world;
        start_stage(world, play, 40, BUILD, "BuildStage_1", &BTreeMap::new()).unwrap();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let info = sent[0].1.info.clone().unwrap();
        assert_eq!(info.play_type, IRODORI_CHESS);
        let Some(InfoDetail::IrodoriChessInfo(irodori)) = info.detail else {
            panic!("no irodori_chess_info");
        };
        assert_eq!(irodori.building_points, IRODORI_POINTS);
        assert_eq!(irodori.selected_card_id_list, [7, 9]);
        let mystery = irodori.mystery_info.unwrap();
        assert_eq!(mystery.entrance_point_id_list, [1, 2]);
        assert_eq!(mystery.exit_point_id_list, [3]);
    }

    #[test]
    fn tower_values_add_up_for_a_tower_gadget_only() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let values = |value| BTreeMap::from([("SGV_AttackDamageLevel".to_owned(), value)]);

        add_tower_values(world, play, IRODORI_TOWERS[0], values(1.0)).unwrap();
        add_tower_values(world, play, IRODORI_TOWERS[0], values(2.0)).unwrap();
        let other = add_tower_values(world, play, 70210002, values(1.0));

        assert!(other.is_err());
        let held = held(&harness, play);
        assert_eq!(
            held.tower_values[&IRODORI_TOWERS[0]]["SGV_AttackDamageLevel"],
            3.0
        );
    }

    #[test]
    fn gadget_0_adds_to_every_tower_and_a_key_outside_the_ability_strings_is_refused() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let values = |key: &str| BTreeMap::from([(key.to_owned(), 1.0)]);

        add_tower_values(world, play, IRODORI_TOWERS[1], values("SGV_AttackRatioUp")).unwrap();
        add_tower_values(world, play, 0, values("SGV_AttackRatioUp")).unwrap();
        let empty_key = add_tower_values(world, play, 0, values(""));

        assert!(empty_key.is_err());
        let held = held(&harness, play);
        let ratio = |tower| held.tower_values[&tower]["SGV_AttackRatioUp"];
        assert_eq!(
            (ratio(IRODORI_TOWERS[0]), ratio(IRODORI_TOWERS[1])),
            (1.0, 2.0)
        );
        assert!(!held.tower_values.contains_key(&0));
    }

    #[test]
    fn destroying_a_gadget_outside_the_tower_gears_is_refused() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let group = harness.load_control_group();
        let seal = member(&harness.world, group, MemberKind::Gadget, SEAL_CONFIG).unwrap();

        let refused = destroy_tower(&mut harness.world, seal);
        let not_a_gadget = destroy_tower(&mut harness.world, play);

        assert!(refused.is_err() && not_a_gadget.is_err());
        assert!(harness.world.get::<Gadget>(seal).is_some());
    }
}
