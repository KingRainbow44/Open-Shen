//! The Quick Challenge: a weekly boss from the Adventurer's Handbook, its entrance still locked.

use open_shen_ecs::prelude::*;
use open_shen_player_core::dungeon_records::DungeonRecords;
use open_shen_proto::game::{
    DungeonQuickOpenReq, DungeonQuickOpenRsp, PlayerQuickEnterDungeonReq,
    PlayerQuickEnterDungeonRsp,
};
use open_shen_resources::DungeonEntryRow;
use open_shen_types::{DungeonId, PointId, Retcode};
use open_shen_world_dungeon::{EntryLead, dungeon_of};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::debug;

use super::{check_exists, enter_checked, plan_from};

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(quick_open);
    r.on_request(quick_enter);
}

/// Turns an entrance's Quick Challenge on, for good.
fn quick_open(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonQuickOpenReq,
) -> DungeonQuickOpenRsp {
    let entry = req.dungeon_entry_config_id;
    let retcode = match open_entry(world, ctx.player, entry) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => {
            debug!("{} cannot quick open entry {entry}: {retcode:?}", ctx.uid);
            retcode
        }
    };

    DungeonQuickOpenRsp {
        dungeon_entry_config_id: entry,
        retcode: retcode.0,
        ..DungeonQuickOpenRsp::default()
    }
}

fn open_entry(world: &mut World, player: Entity, entry: u32) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .dungeon()
        .entries
        .get(entry)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    check_quick(world, player, row)?;

    let mut player = world.entity_mut(player);
    let mut records = player.entry::<DungeonRecords>().or_default().into_mut();
    records.quick_opened.insert(entry);

    Ok(())
}

/// Enters the boss, and leads back out to where the player stands now.
fn quick_enter(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerQuickEnterDungeonReq,
) -> PlayerQuickEnterDungeonRsp {
    let retcode = match enter_quick(world, ctx.player, DungeonId(req.dungeon_id)) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => {
            debug!(
                "{} cannot quick enter dungeon {}: {retcode:?}",
                ctx.uid, req.dungeon_id
            );
            retcode
        }
    };

    PlayerQuickEnterDungeonRsp {
        dungeon_id: req.dungeon_id,
        retcode: retcode.0,
        ..PlayerQuickEnterDungeonRsp::default()
    }
}

fn enter_quick(world: &mut World, player: Entity, dungeon_id: DungeonId) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let opened = world
        .get::<DungeonRecords>(player)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let row = opened
        .quick_opened
        .iter()
        .filter_map(|entry| data.dungeon().entries.get(*entry))
        .find(|row| {
            check_exists(
                world,
                player,
                row.scene_id,
                dungeon_id,
                row.dungeon_entry_id,
            )
            .is_ok()
        })
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    check_quick(world, player, row)?;

    let plan = plan_from(world, player, dungeon_id, PointId(0));

    enter_checked(world, player, plan, EntryLead::Owner).map(drop)
}

/// The client's own three refusals: the adventure rank, co-op and a domain.
fn check_quick(world: &World, player: Entity, row: &DungeonEntryRow) -> Result<(), Retcode> {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    if row.quick_open_level == 0 {
        return Err(Retcode::FAIL);
    }
    if level < row.quick_open_level {
        return Err(Retcode::DUNGEON_ENTER_LEVEL_LIMIT);
    }
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        return Err(Retcode::MP_IN_MP_MODE);
    }
    if dungeon_of(world, player).is_some() {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use open_shen_player_core::basic::daily::DailyRules;
    use open_shen_player_core::scene_progress::unlock_point;
    use open_shen_proto::Command;
    use open_shen_proto::game::{GetDailyDungeonEntryInfoReq, GetDailyDungeonEntryInfoRsp};
    use open_shen_resources::{
        DungeonRow, DungeonTables, QuestTables, ResourcePack, ScenePoint, ScenePointKind,
        ScenePoints, SceneRow, SceneTables, Table,
    };
    use open_shen_types::{ClientSeq, SceneId, SceneType, Uid, UnixMillis, Vec3};
    use open_shen_world_dungeon::ReturnPoint;
    use open_shen_world_scene::enter::Entering;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::movement::location::PlayerLocation;
    use open_shen_world_scene::scene::SceneLayouts;
    use open_shen_world_scene::world::WorldRoot;

    use super::*;
    use crate::coop::testing::{self, HOST};
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const PLAYER: Uid = Uid(700_000_001);
    const SCENE: SceneId = SceneId(3);
    /// `DungeonEntryExcelConfigData`'s Golden House and Stormterror's Lair.
    const GOLDEN_HOUSE: u32 = 1016;
    const STORMTERROR: u32 = 1006;
    const CHILDE: DungeonId = DungeonId(103);
    const HOUSE: PointId = PointId(218);
    const ARENA: SceneId = SceneId(1001);

    fn entry(id: u32, point: PointId, quick_open_level: u32) -> DungeonEntryRow {
        DungeonEntryRow {
            id,
            dungeon_entry_id: point,
            scene_id: SCENE,
            is_show_in_adv_handbook: true,
            quick_open_level,
            ..DungeonEntryRow::default()
        }
    }

    /// Puts Childe behind the Golden House, in the dungeon scene of the minimal pack.
    fn set_entrances(pack: &mut ResourcePack) {
        let childe = DungeonRow {
            id: CHILDE,
            scene_id: ARENA,
            ..DungeonRow::default()
        };
        let rows = vec![
            entry(GOLDEN_HOUSE, HOUSE, 40),
            entry(STORMTERROR, PointId(38), 0),
        ];
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![childe]).unwrap(),
            entries: Table::from_rows("entries", rows).unwrap(),
            ..DungeonTables::default()
        });

        let entrance = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: vec![CHILDE],
            ..ScenePoint::default()
        };
        let points = ScenePoints { points: [(HOUSE, entrance)].into() };
        let scene = |id, scene_type| SceneRow { id, scene_type, ..SceneRow::default() };
        let scenes = vec![
            scene(SCENE, SceneType::World),
            scene(ARENA, SceneType::Dungeon),
        ];
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            points: HashMap::from([(SCENE, points)]),
            ..SceneTables::default()
        });
    }

    fn world(level: u32, mode: WorldMode) -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.3.0");
        set_entrances(&mut pack);
        pack.set_quest(QuestTables::new(
            Table::default(),
            Table::default(),
            Table::default(),
            Table::default(),
        ));

        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.insert_resource(DailyRules::default());
        let player = world.spawn((PlayerUid(PLAYER), PlayerLevel(level))).id();
        let root = world.spawn(WorldRoot).id();
        world.insert_resource(WorldState {
            owner: PLAYER,
            mode,
            main_scene: Some(SCENE),
            root,
            owner_pause: ClockState::Running,
        });

        (world, player)
    }

    fn opened(world: &World, player: Entity) -> Vec<u32> {
        world
            .get::<DungeonRecords>(player)
            .map(|records| records.quick_opened.iter().copied().collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_quick_challenge_opens_from_its_adventure_rank_and_stays_open() {
        let (mut world, player) = world(40, WorldMode::Single);

        assert_eq!(open_entry(&mut world, player, GOLDEN_HOUSE), Ok(()));

        assert_eq!(opened(&world, player), [GOLDEN_HOUSE]);
    }

    #[test]
    fn a_low_rank_co_op_and_an_entrance_without_one_open_no_quick_challenge() {
        let asked = |level, mode, entry| {
            let (mut world, player) = world(level, mode);
            let refused = open_entry(&mut world, player, entry);
            assert!(opened(&world, player).is_empty());
            refused
        };

        assert_eq!(
            asked(39, WorldMode::Single, GOLDEN_HOUSE),
            Err(Retcode::DUNGEON_ENTER_LEVEL_LIMIT)
        );
        assert_eq!(
            asked(60, WorldMode::Multi, GOLDEN_HOUSE),
            Err(Retcode::MP_IN_MP_MODE)
        );
        assert_eq!(
            asked(60, WorldMode::Single, STORMTERROR),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_boss_whose_quick_challenge_is_not_open_is_not_entered() {
        let (mut world, player) = world(60, WorldMode::Single);
        let before = enter_quick(&mut world, player, CHILDE);
        open_entry(&mut world, player, GOLDEN_HOUSE).unwrap();
        world.resource_mut::<WorldState>().mode = WorldMode::Multi;

        assert_eq!(before, Err(Retcode::NOT_FOUND_CONFIG));
        // Past the lookup now, so co-op is what refuses it.
        let after = enter_quick(&mut world, player, CHILDE);
        assert_eq!(after, Err(Retcode::MP_IN_MP_MODE));
    }

    /// The host at rank 60 in scene 3, over the real plugins.
    fn running() -> (Arc<Registry>, World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(crate::coop::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());

        let mut world = testing::world(&registry, HOST);
        let mut pack = fixture_pack();
        set_entrances(&mut pack);
        world.insert_resource(GameData(Arc::new(pack)));
        let mut layouts = (*world.resource::<SceneLayouts>().0).clone();
        layouts.insert(ARENA, layouts[&SCENE]);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));

        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        world.entity_mut(host).insert(PlayerLevel(60));

        (registry, world, host)
    }

    #[test]
    fn a_quick_challenge_enters_the_boss_and_leads_back_to_where_the_player_stood() {
        let (_, mut world, host) = running();
        let stood = Vec3::new(12.0, 34.0, 56.0);
        world
            .get_mut::<PlayerLocation>(host)
            .unwrap()
            .last_valid_pos = stood;
        open_entry(&mut world, host, GOLDEN_HOUSE).unwrap();

        assert_eq!(enter_quick(&mut world, host, CHILDE), Ok(()));

        let entering = world.get::<Entering>(host).unwrap();
        assert_eq!(entering.dest.dungeon, Some(CHILDE));
        let back = world.get::<ReturnPoint>(host).unwrap();
        assert_eq!((back.scene_id, back.pos), (SCENE, stood));
    }

    #[test]
    fn the_handbook_hears_which_entrance_is_unlocked_and_which_quick_opened() {
        let (registry, mut world, host) = running();
        let Some(Handler::Request(handler)) = registry.handler(GetDailyDungeonEntryInfoReq::KIND)
        else {
            panic!("nobody answers the handbook");
        };
        let ctx = HandlerCtx {
            uid: HOST,
            player: host,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        let house = |world: &mut World| {
            let req = GetDailyDungeonEntryInfoReq::default();
            let rsp = handler(world, &ctx, req.into());
            let listed = GetDailyDungeonEntryInfoRsp::try_from(rsp)
                .unwrap()
                .daily_dungeon_info_list;
            let row = listed.first().unwrap();
            assert_eq!(
                (listed.len(), row.dungeon_entry_config_id),
                (1, GOLDEN_HOUSE)
            );

            (row.is_unlocked, row.is_quick_open)
        };

        assert_eq!(house(&mut world), (false, false));

        open_entry(&mut world, host, GOLDEN_HOUSE).unwrap();
        assert_eq!(house(&mut world), (false, true));

        assert!(unlock_point(&mut world, host, SCENE, HOUSE));
        assert_eq!(house(&mut world), (true, true));
    }
}
