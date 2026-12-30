//! A world built from the real plugin, with helpers to seat players and avatars in scenes.

use std::sync::Arc;

use open_shen_ecs::persist::{WorldRole, restore_player, snapshot};
use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{
    CombatInvocationsNotify, CombatInvokeEntry, EnterSceneDoneReq, EnterSceneReadyReq,
    EntityMoveInfo, ForwardType, MotionInfo, MotionState, PostEnterSceneReq, SceneAvatarInfo,
    SceneInitFinishReq, VisionType, combat_invoke_entry::CombatData,
};
use open_shen_resources::{
    AbilityTables, AreaPolygon, CityRow, ClimateAreaShape, ClimateAreaTypes, ClimateConfig,
    ConstValueRow, ConstValues, ItemTables, LevelEntity, LevelTagGroup, LevelTagGroupsRow,
    LevelTagRow, PlatformPoint, PointArray, ResourcePack, SceneOpenArea, ScenePoint,
    ScenePointArrays, ScenePointKind, ScenePoints, SceneRow, SceneTables, SceneTagCond,
    SceneTagRow, Table, TransPointType, WeatherAreaShape, WeatherAreaShapes, WeatherRow,
    WeatherTemplateRow, WorldAreaRow, WorldAreaShapes, WorldAreaType,
};
use open_shen_types::{
    AvatarId, ClientSeq, EntityCategory, GadgetId, GroupId, Guid, PointId, Retcode, SceneId,
    SceneType, Uid, UnixMillis, Vec2, Vec3,
};

use crate::PLUGIN;
use crate::aoi::{Visibility, VisionLevel, activate_view, seed_table};
use crate::authority::AuthorityRule;
use crate::enter::handshake::handlers::{
    on_enter_scene_done, on_enter_scene_ready, on_post_enter_scene, on_scene_init_finish,
};
use crate::enter::membership::reserve_weapon_ids;
use crate::enter::{
    Arrival, ArrivalFrom, LoginEnter, LoginEnterKind, Resolved, TransferDest, TransferReason,
    TransferStart, begin_arrival, begin_login_enter, begin_transfer, resolve,
};
use crate::enter::{Entering, ScenePresence};
use crate::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use crate::events::{
    AvatarOutOfBounds, AvatarSwitched, ClimateAreaChanged, ClimateAreaEntered, ClimateChanged,
    ClimateMeterFull, ClimateTypeChanged, CrossWorldTransfer, CrossedShooterPlace, CutSceneEnded,
    EnteredScene, EntitiesDespawned, EntitiesSpawned, GameHourPassed, GameTimeChanged,
    LeftQuestSceneRange, LeftScene, LevelTagChanged, MonsterOutOfBounds, PointJumpStarted,
    ReachedQuestPlace, SceneEnterDone, SceneInitFinished, SceneTagChanged, SceneTeamChanged,
    SpeedKick, TransPointUnlocked, TransferFinished, TransferGuardKick, WeatherChanged,
    WorldAreaEntered, WorldFullKick, WorldSceneListSent,
};
use crate::ids::{InScene, LevelTagId, SceneTagId, WeatherAreaId};
use crate::kind::SceneKind;
use crate::movement::place_player;
use crate::scene::{
    DummyPoint, SceneDummyPoints, SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use crate::team::{CurrentAvatar, OnField};
use crate::weather::{MeshCell, WeatherCells};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const DUNGEON: SceneId = SceneId(1001);
/// `DUNGEON`'s level entity config.
pub(crate) const DUNGEON_LEVEL: &str = "Level_Dungeon";
pub(crate) const EXTRA_LEVEL: &str = "LevelEntity_ElementAddHurt_Fire";
pub(crate) const ROUTE_ARRAY: u32 = 7;
pub(crate) const PERSISTENT_DUNGEON: SceneId = SceneId(1002);
pub(crate) const ROOM: SceneId = SceneId(2001);
pub(crate) const HOME: SceneId = SceneId(2002);
pub(crate) const WAYPOINT: PointId = PointId(10);
pub(crate) const JUMP_POINT: PointId = PointId(11);
/// Scene 3's, both nearer the born point than `WAYPOINT`.
pub(crate) const DUNGEON_ENTRY: PointId = PointId(12);
pub(crate) const PORTAL: PointId = PointId(13);
/// `DUNGEON`'s only point, unlocked by its config.
pub(crate) const DUNGEON_WAYPOINT: PointId = PointId(20);
pub(crate) const LOCKED_WORLD: SceneId = SceneId(5);
pub(crate) const DEFAULT_TAG: SceneTagId = SceneTagId(101);
pub(crate) const COND_TAG: SceneTagId = SceneTagId(102);
pub(crate) const OPTIONAL_TAG: SceneTagId = SceneTagId(103);
/// Scene 3's, off by default, and the only tag without `isSkipLoading`.
pub(crate) const LOADING_TAG: SceneTagId = SceneTagId(104);
pub(crate) const LOCKED_WORLD_TAG: SceneTagId = SceneTagId(201);
pub(crate) const DUNGEON_TAG: SceneTagId = SceneTagId(301);
/// Adds `OPTIONAL_TAG`, removes `DEFAULT_TAG`.
pub(crate) const NIGHT: LevelTagId = LevelTagId(1);
/// Removes `COND_TAG`.
///
/// With `NIGHT` the one subgroup of series 1, and its initial tag.
pub(crate) const DAY: LevelTagId = LevelTagId(2);
/// Series 2 with `CLEAR`, its initial tag.
///
/// Neither touches a scene tag.
pub(crate) const RAIN: LevelTagId = LevelTagId(3);
pub(crate) const CLEAR: LevelTagId = LevelTagId(4);
/// Scene 3's, in no series, removes `COND_TAG`.
pub(crate) const SERIESLESS: LevelTagId = LevelTagId(5);
/// Scene 3's level 1 area and its level 2 child.
pub(crate) const AREA: u32 = 1;
pub(crate) const SUB_AREA: u32 = 5;
/// Scene 5's, shaped like `AREA`, so only the scene refuses it.
pub(crate) const LOCKED_WORLD_AREA: u32 = 9;
/// Scene 3's level 1 area with no polygon.
///
/// `AREA`'s is a 20 m square around the born point.
pub(crate) const UNSHAPED_AREA: u32 = 7;
/// Scene 3's level 1 area in no city.
///
/// Every other level 1 area is in one.
pub(crate) const CITYLESS_AREA: u32 = 8;
/// Scene 3, raining and closed by default.
///
/// `LOCKED_WORLD_WEATHER` is scene 5's.
pub(crate) const RAINY: WeatherAreaId = WeatherAreaId(1);
pub(crate) const LOCKED_WORLD_WEATHER: WeatherAreaId = WeatherAreaId(2);
pub(crate) const DUNGEON_WEATHER: WeatherAreaId = WeatherAreaId(3);
pub(crate) const ROOM_WEATHER: WeatherAreaId = WeatherAreaId(4);
/// `RAINY`'s second height area, above `RAINY_TOP`, so opening `RAINY` alone leaves it shut.
pub(crate) const RAINY_ABOVE: WeatherAreaId = WeatherAreaId(201);
/// Scene 3's, `Cold` (1) by config.
///
/// `DUNGEON_CLIMATE_AREA` is the dungeon's, `ColdMonster` (3).
pub(crate) const CLIMATE_AREA: u32 = 2;
pub(crate) const DUNGEON_CLIMATE_AREA: u32 = 1;
/// Scene 3's `HotMonster` (4) area, over `CLIMATE_AREA`'s far corner.
pub(crate) const HOT_CLIMATE_AREA: u32 = 6;
/// Inside `CLIMATE_AREA` alone, whose x and z run 200 to 300 and y 0 to 100.
pub(crate) const CLIMATE_SPOT: Vec3 = Vec3::new(220.0, 10.0, 220.0);
/// Inside both `CLIMATE_AREA` and `HOT_CLIMATE_AREA` (x and z 250 to 350).
pub(crate) const CLIMATE_OVERLAP_SPOT: Vec3 = Vec3::new(270.0, 10.0, 270.0);
/// `RAINY`'s template: rain is always followed by snow, and snow by rain.
pub(crate) const WEATHER_TEMPLATE: &str = "Weather_Test";
/// `RAINY`'s shape: x and z from -100 to 100, y from -100 to 50, the born position inside.
pub(crate) const RAINY_TOP: f32 = 50.0;

/// Scene 3's only dummy point, at `dummy_point()`.
pub(crate) const DUMMY_POINT: &str = "Q10101BookRoute2";

pub(crate) fn dummy_point() -> DummyPoint {
    DummyPoint {
        pos: Vec3::new(20.0, 30.0, 40.0),
        rot: Vec3::new(0.0, 45.0, 0.0),
    }
}

/// Scene 3's layout in tests: a 2 km square around the origin.
pub(crate) fn layout() -> SceneLayout {
    SceneLayout {
        begin: Vec2::new(-1000.0, -1000.0),
        size: Vec2::new(2000.0, 2000.0),
        born_pos: Vec3::new(1.0, 2.0, 3.0),
        born_rot: Vec3::new(0.0, 180.0, 0.0),
        die_y: -500.0,
    }
}
const START: UnixMillis = UnixMillis(1_700_000_000_000);

pub(crate) struct Harness {
    pub world: World,
    pub owner: Uid,
    registry: Arc<Registry>,
    tick: Schedule,
    react: Schedule,
    unread: Vec<Outbound>,
}

#[derive(Resource)]
struct Recorded<E: Send + Sync + 'static>(Vec<E>);

/// Every recorded event's type name, across types, in delivery order.
#[derive(Resource, Default)]
struct RecordedOrder(Vec<&'static str>);

fn record<E: Event + Clone>(world: &mut World, event: &E) {
    match world.get_resource_mut::<Recorded<E>>() {
        Some(mut recorded) => recorded.0.push(event.clone()),
        None => world.insert_resource(Recorded(vec![event.clone()])),
    }
    let name = std::any::type_name::<E>()
        .rsplit("::")
        .next()
        .unwrap_or_default();
    world.get_resource_or_init::<RecordedOrder>().0.push(name);
}

const RECORDER: Plugin = Plugin {
    name: "test-recorder",
    api: 1,
    build: |r| {
        r.on_event(record::<GameTimeChanged>);
        r.on_event(record::<GameHourPassed>);
        r.on_event(record::<WeatherChanged>);
        r.on_event(record::<LeftQuestSceneRange>);
        r.on_event(record::<ReachedQuestPlace>);
        r.on_event(record::<CrossedShooterPlace>);
        r.on_event(record::<AvatarOutOfBounds>);
        r.on_event(record::<MonsterOutOfBounds>);
        r.on_event(record::<SpeedKick>);
        r.on_event(record::<WorldFullKick>);
        r.on_event(record::<TransferGuardKick>);
        r.on_event(record::<CrossWorldTransfer>);
        r.on_event(record::<EnteredScene>);
        r.on_event(record::<LeftScene>);
        r.on_event(record::<SceneInitFinished>);
        r.on_event(record::<SceneEnterDone>);
        r.on_event(record::<TransferFinished>);
        r.on_event(record::<PointJumpStarted>);
        r.on_event(record::<TransPointUnlocked>);
        r.on_event(record::<AvatarSwitched>);
        r.on_event(record::<SceneTeamChanged>);
        r.on_event(record::<WorldAreaEntered>);
        r.on_event(record::<SceneTagChanged>);
        r.on_event(record::<WorldSceneListSent>);
        r.on_event(record::<LevelTagChanged>);
        r.on_event(record::<CutSceneEnded>);
        r.on_event(record::<ClimateChanged>);
        r.on_event(record::<ClimateAreaChanged>);
        r.on_event(record::<ClimateAreaEntered>);
        r.on_event(record::<ClimateMeterFull>);
        r.on_event(record::<ClimateTypeChanged>);
        r.on_event(record::<EntitiesSpawned>);
        r.on_event(record::<EntitiesDespawned>);
    },
};

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let scenes = [
        (SceneId(3), SceneType::World),
        (LOCKED_WORLD, SceneType::World),
        (DUNGEON, SceneType::Dungeon),
        (ROOM, SceneType::Room),
        (HOME, SceneType::HomeWorld),
    ]
    .map(|(id, scene_type)| SceneRow {
        id,
        scene_type,
        level_entity_config: if id == DUNGEON {
            DUNGEON_LEVEL.to_owned()
        } else {
            String::new()
        },
        safe_point: if id == SceneId(3) {
            WAYPOINT
        } else {
            PointId::default()
        },
        ..SceneRow::default()
    })
    .into_iter()
    .chain([SceneRow {
        id: PERSISTENT_DUNGEON,
        scene_type: SceneType::Dungeon,
        subtype: "SCENE_SUB_TYPE_PERSISTENT_DUNGEON".into(),
        ..SceneRow::default()
    }])
    .collect();
    let waypoint = ScenePoint {
        kind: ScenePointKind::SceneTransPoint,
        pos: Vec3::new(95.0, 200.0, 300.0),
        tran_pos: Vec3::new(100.0, 200.0, 300.0),
        tran_rot: Vec3::new(0.0, 90.0, 0.0),
        ..ScenePoint::default()
    };

    let jump = ScenePoint {
        kind: ScenePointKind::PersonalSceneJumpPoint,
        pos: Vec3::new(10.0, 0.0, 10.0),
        tran_pos: Vec3::new(5.0, 6.0, 7.0),
        tran_scene_id: DUNGEON,
        ..ScenePoint::default()
    };

    let entry = ScenePoint {
        kind: ScenePointKind::DungeonEntry,
        pos: Vec3::new(40.0, 0.0, 40.0),
        ..ScenePoint::default()
    };

    let portal = ScenePoint {
        kind: ScenePointKind::SceneTransPoint,
        trans_type: TransPointType::Portal,
        pos: Vec3::new(5.0, 0.0, 5.0),
        ..ScenePoint::default()
    };

    let points = ScenePoints {
        points: [
            (WAYPOINT, waypoint),
            (JUMP_POINT, jump),
            (DUNGEON_ENTRY, entry),
            (PORTAL, portal),
        ]
        .into(),
    };

    let dungeon_waypoint = ScenePoint {
        kind: ScenePointKind::SceneTransPoint,
        unlocked: true,
        ..ScenePoint::default()
    };

    let dungeon_points = ScenePoints {
        points: [(DUNGEON_WAYPOINT, dungeon_waypoint)].into(),
    };

    let tag = |id, scene_id, is_default_valid, cond: &str| SceneTagRow {
        id,
        scene_id,
        is_default_valid,
        cond: [cond]
            .into_iter()
            .filter(|cond| !cond.is_empty())
            .map(|cond_type| SceneTagCond {
                cond_type: cond_type.to_owned(),
                ..SceneTagCond::default()
            })
            .collect(),
        is_skip_loading: true,
    };

    let tags = vec![
        tag(DEFAULT_TAG.0, SceneId(3), true, ""),
        tag(
            COND_TAG.0,
            SceneId(3),
            true,
            "SCENE_TAG_COND_TYPE_ACTIVITY_OPEN",
        ),
        tag(OPTIONAL_TAG.0, SceneId(3), false, ""),
        SceneTagRow {
            is_skip_loading: false,
            ..tag(LOADING_TAG.0, SceneId(3), false, "")
        },
        tag(LOCKED_WORLD_TAG.0, LOCKED_WORLD, true, ""),
        tag(DUNGEON_TAG.0, DUNGEON, false, ""),
    ];
    let area = |id, scene_id, area_type, area_id1, area_id2| WorldAreaRow {
        id,
        scene_id,
        area_type,
        area_id1,
        area_id2,
        ..Default::default()
    };

    let areas = vec![
        area(1, SceneId(3), WorldAreaType::Level1, AREA, 0),
        area(2, SceneId(3), WorldAreaType::Level2, AREA, SUB_AREA),
        area(3, LOCKED_WORLD, WorldAreaType::Level1, LOCKED_WORLD_AREA, 0),
        area(4, SceneId(3), WorldAreaType::Level1, UNSHAPED_AREA, 0),
        area(5, SceneId(3), WorldAreaType::Level1, CITYLESS_AREA, 0),
    ];
    let cities = vec![
        CityRow {
            city_id: 1,
            area_id_vec: vec![AREA, UNSHAPED_AREA],
            ..CityRow::default()
        },
        CityRow {
            city_id: 2,
            area_id_vec: vec![LOCKED_WORLD_AREA],
            ..CityRow::default()
        },
    ];
    let square = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)];
    let road_points = square.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec();
    let shape = |area| {
        let road_points = road_points.clone();
        let level1 = [(area, AreaPolygon { road_points })].into();

        WorldAreaShapes { level1 }
    };

    let level_tag = |id: LevelTagId, add: &[SceneTagId], remove: &[SceneTagId]| LevelTagRow {
        id: id.0,
        scene_id: SceneId(3),
        add_scene_tag_id_list: add.iter().map(|tag| tag.0).collect(),
        remove_scene_tag_id_list: remove.iter().map(|tag| tag.0).collect(),
        load_dynamic_group_list: vec![GroupId(133_003_001)],
        ..LevelTagRow::default()
    };

    let level_tags = vec![
        level_tag(NIGHT, &[OPTIONAL_TAG], &[DEFAULT_TAG]),
        level_tag(DAY, &[], &[COND_TAG]),
        level_tag(RAIN, &[], &[]),
        level_tag(CLEAR, &[], &[]),
        level_tag(SERIESLESS, &[], &[COND_TAG]),
    ];
    let series = |id, tags: [LevelTagId; 2]| LevelTagGroupsRow {
        id,
        level_tag_group_list: vec![LevelTagGroup {
            level_tag_id_list: tags.map(|tag| tag.0).to_vec(),
        }],
        initial_level_tag_id_list: vec![tags[1].0],
        ..LevelTagGroupsRow::default()
    };

    let level_tag_groups = vec![series(1, [NIGHT, DAY]), series(2, [RAIN, CLEAR])];
    let weather = |area: WeatherAreaId, scene_id, default_climate: &str| WeatherRow {
        area_id: area.0,
        weather_area_id: area.0 + 100,
        scene_id,
        gadget_id: GadgetId(70_020_001),
        default_climate: default_climate.to_owned(),
        ..WeatherRow::default()
    };

    let rainy = WeatherRow {
        max_height: Some(RAINY_TOP),
        template_name: WEATHER_TEMPLATE.to_owned(),
        ..weather(RAINY, SceneId(3), "CLIMATE_RAIN")
    };

    let rainy_above = WeatherRow {
        area_id: RAINY_ABOVE.0,
        ..weather(RAINY, SceneId(3), "CLIMATE_RAIN")
    };

    let template = |weather_type: &str, rain_prob, snow_prob| WeatherTemplateRow {
        template_name: WEATHER_TEMPLATE.to_owned(),
        weather_type: weather_type.to_owned(),
        rain_prob,
        snow_prob,
        ..WeatherTemplateRow::default()
    };

    let weather_templates = vec![
        template("CLIMATE_RAIN", 0.0, 1.0),
        template("CLIMATE_SNOW", 1.0, 0.0),
    ];
    let weathers = vec![
        rainy,
        weather(LOCKED_WORLD_WEATHER, LOCKED_WORLD, "CLIMATE_SNOW"),
        weather(DUNGEON_WEATHER, DUNGEON, "CLIMATE_CLOUDY"),
        weather(ROOM_WEATHER, ROOM, "CLIMATE_SUNNY"),
        rainy_above,
    ];
    let corners = [
        (-100.0, -100.0),
        (100.0, -100.0),
        (100.0, 100.0),
        (-100.0, 100.0),
    ];
    let rainy_shape = WeatherAreaShape {
        polygon: AreaPolygon {
            road_points: corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec(),
        },
        is_use_height_border: true,
        top: RAINY_TOP,
        bottom: -100.0,
        ..WeatherAreaShape::default()
    };

    let open_area = SceneOpenArea(AreaPolygon {
        road_points: corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec(),
    });

    let rainy_areas = WeatherAreaShapes { areas: [(RAINY.0 + 100, rainy_shape)].into() };
    let mut point_arrays = ScenePointArrays::default();
    point_arrays
        .insert("scene3_point_array.json", SceneId(3), vec![route_array()])
        .unwrap();
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
        point_arrays,
        points: [(SceneId(3), points), (DUNGEON, dungeon_points)].into(),
        world_areas: Table::from_rows("WorldAreaConfigData.json", areas).unwrap(),
        cities: Table::from_rows("CityConfigData.json", cities).unwrap(),
        scene_tags: Table::from_rows("SceneTagConfigData.json", tags).unwrap(),
        level_tags: Table::from_rows("LevelTagExcelConfigData.json", level_tags).unwrap(),
        level_tag_groups: Table::from_rows("LevelTagGroupsExcelConfigData.json", level_tag_groups)
            .unwrap(),
        weathers: Table::from_rows("WeatherExcelConfigData.json", weathers).unwrap(),
        weather_templates,
        weather_areas: [(SceneId(3), rainy_areas)].into(),
        open_areas: [(SceneId(3), open_area)].into(),
        climate_areas: [
            (
                SceneId(3),
                climate(&[(CLIMATE_AREA, 1, 200.0), (HOT_CLIMATE_AREA, 4, 250.0)]),
            ),
            (DUNGEON, climate(&[(DUNGEON_CLIMATE_AREA, 3, 0.0)])),
        ]
        .into(),
        climate: climate_config(),
        world_area_shapes: [
            (SceneId(3), shape(AREA)),
            (LOCKED_WORLD, shape(LOCKED_WORLD_AREA)),
        ]
        .into(),
        ..SceneTables::default()
    });

    let speed = ConstValueRow {
        name: "CONST_VALUE_MOVE_SPEED_CHECK_PARAM".to_owned(),
        value: ["1000", "40", "40", "40", "40", "40"]
            .map(str::to_owned)
            .to_vec(),
    };

    let init_time = ConstValueRow {
        name: "CONST_VALUE_INIT_GAME_TIME".to_owned(),
        value: ["7.31", "", "", "", "", ""].map(str::to_owned).to_vec(),
    };

    let weather_interval = ConstValueRow {
        name: "CONST_VALUE_WEATHER_INTERVAL".to_owned(),
        value: ["8", "", "", "", "", ""].map(str::to_owned).to_vec(),
    };

    let level = |name: &str| (name.to_owned(), LevelEntity::default());
    pack.set_ability(AbilityTables {
        level_entities: [level(DUNGEON_LEVEL), level(EXTRA_LEVEL)].into(),
        ..AbilityTables::default()
    });

    pack.set_item(ItemTables {
        const_values: ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            vec![speed, init_time, weather_interval],
        )
        .unwrap(),
        ..ItemTables::default()
    });

    pack
}

/// Point 1 at z 10 moving at 3, point 2 at x 10, z 10 taking 2 s.
fn route_array() -> PointArray {
    let point = |point_id, position, velocity, time| PlatformPoint {
        point_id,
        position,
        velocity,
        time,
        arrive_range: 0.5,
        ..PlatformPoint::default()
    };
    PointArray {
        point_array_id: ROUTE_ARRAY,
        platform_point_list: vec![
            point(1, Vec3::new(0.0, 0.0, 10.0), 3.0, 0.0),
            point(2, Vec3::new(10.0, 0.0, 10.0), 0.0, 2.0),
        ],
        ..PointArray::default()
    }
}

/// The 20 m square holding a position, standing in for a scene script's Normal mesh.
fn weather_cell(_: &World, _: SceneId, pos: Vec2) -> Option<MeshCell> {
    let low = Vec2::new((pos.x / 20.0).floor() * 20.0, (pos.y / 20.0).floor() * 20.0);
    let high = Vec2::new(low.x + 20.0, low.y + 20.0);

    Some(MeshCell { low, high })
}

fn registry() -> Arc<Registry> {
    let mut registrar = Registrar::new();
    registrar.add(PLUGIN).add(RECORDER);

    Arc::new(registrar.finish().unwrap())
}

fn new_world(registry: &Arc<Registry>) -> (World, Schedule, Schedule) {
    let init = WorldInit {
        owner: OWNER,
        kind: WorldKind::Big,
        seed: 7,
        data: Arc::new(pack()),
        now: START,
    };

    let preset = |world: &mut World| {
        world.insert_resource(seed_table());
        let points = [(Arc::from(DUMMY_POINT), dummy_point())].into();
        world.insert_resource(SceneDummyPoints(Arc::new([(SceneId(3), points)].into())));
    };

    let mut parts = registry.new_world(&init, &preset);
    parts
        .world
        .insert_resource(WeatherCells(Some(weather_cell)));

    (parts.world, parts.tick, parts.react)
}

/// A big world owned by `OWNER`, restored from an empty save.
pub(crate) fn harness() -> Harness {
    let registry = registry();
    let (world, tick, react) = new_world(&registry);
    let mut harness = Harness {
        world,
        owner: OWNER,
        registry,
        tick,
        react,
        unread: Vec::new(),
    };

    let owner = restore_player(
        &mut harness.world,
        harness.registry.persist(),
        OWNER,
        &SaveEnvelope::default(),
        WorldRole::Owner,
    )
    .unwrap();
    harness
        .registry
        .run_player_hooks(&mut harness.world, PlayerPhase::Spawned, owner);

    harness
}

/// A player restored into a fresh world from an envelope.
pub(crate) struct Restored {
    world: World,
    player: Entity,
}

impl Restored {
    pub fn get<C: Component>(&self) -> Option<&C> {
        self.world.get::<C>(self.player)
    }

    pub fn resolve(&self, dest: &TransferDest) -> Result<Resolved, Retcode> {
        resolve(&self.world, self.player, dest)
    }
}

impl Harness {
    pub fn big_world(&mut self) -> Entity {
        self.scene(SceneId(3), SceneKind::BigWorld)
    }

    pub fn scene(&mut self, id: SceneId, kind: SceneKind) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, id, kind).unwrap()
    }

    /// Spawns the player and runs the `Spawned` hooks, which give it a peer.
    pub fn add_player(&mut self, uid: Uid) -> Entity {
        let player = spawn_player(&mut self.world, uid).unwrap();
        self.run_spawned(player);

        player
    }

    pub fn run_spawned(&mut self, player: Entity) {
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Spawned, player);
    }

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    /// Scene membership with an active view, as after `EnterSceneDoneReq`.
    pub fn join(&mut self, player: Entity, scene: Entity) {
        let root = *self.world.get::<SceneRoot>(scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });
        activate_view(&mut self.world, player, None);
    }

    /// The player's only and current avatar, on the field in `scene` at `pos`.
    pub fn field_avatar(&mut self, uid: Uid, scene: Entity, pos: Vec3) -> Entity {
        let player = self.player(uid);
        self.join(player, scene);
        let guid = Guid::new(uid, 1);
        let avatar = spawn_object(&mut self.world, player, guid).unwrap();
        let info = SceneAvatarInfo {
            uid: uid.0,
            avatar_id: 10000007,
            guid: guid.0,
            ..SceneAvatarInfo::default()
        };

        self.world.entity_mut(avatar).insert((
            Avatar { avatar_id: AvatarId(10000007) },
            AvatarSceneInfo(info),
        ));
        self.world
            .entity_mut(player)
            .insert(ActiveTeam { avatars: vec![avatar], current: avatar });
        place_player(&mut self.world, player, scene, pos, Vec3::ZERO);
        let avatar = self.spawn(
            Some(avatar),
            scene,
            EntityCategory::Avatar,
            pos,
            Visibility::Always,
            AuthorityRule::Owner(uid),
        );
        let weapon_id = reserve_weapon_ids(&mut self.world, scene, 1).unwrap()[0];
        self.world
            .entity_mut(avatar)
            .insert((OnField { slot: 0, weapon_id }, CurrentAvatar));
        activate_view(&mut self.world, player, None);

        avatar
    }

    pub fn set_layout(&mut self, scene_id: SceneId, layout: SceneLayout) {
        let mut layouts = (*self.world.resource::<SceneLayouts>().0).clone();
        layouts.insert(scene_id, layout);
        self.world.insert_resource(SceneLayouts(Arc::new(layouts)));
    }

    /// An avatar of `uid` with guid index `n`, not on any team yet.
    pub fn team_avatar(&mut self, uid: Uid, n: u32) -> Entity {
        let player = self.player(uid);
        let guid = Guid::new(uid, n);
        let avatar = spawn_object(&mut self.world, player, guid).unwrap();
        let info = SceneAvatarInfo {
            uid: uid.0,
            avatar_id: 10000000 + n,
            guid: guid.0,
            ..SceneAvatarInfo::default()
        };

        self.world.entity_mut(avatar).insert((
            Avatar { avatar_id: AvatarId(10000000 + n) },
            AvatarSceneInfo(info),
        ));

        avatar
    }

    /// Two avatars, the first current.
    pub fn give_team(&mut self, uid: Uid) -> Vec<Entity> {
        let avatars = vec![self.team_avatar(uid, 1), self.team_avatar(uid, 2)];
        let player = self.player(uid);
        self.world
            .entity_mut(player)
            .insert(ActiveTeam { avatars: avatars.clone(), current: avatars[0] });

        avatars
    }

    pub fn ctx(&self, uid: Uid) -> HandlerCtx {
        HandlerCtx {
            uid,
            player: self.player(uid),
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    fn token(&self, uid: Uid) -> u32 {
        let player = self.player(uid);
        self.world
            .get::<Entering>(player)
            .map_or(0, |entering| entering.token.0)
    }

    /// Ready and init finish of the transfer in progress.
    pub fn ready_and_init(&mut self, uid: Uid) {
        let ctx = self.ctx(uid);
        let token = self.token(uid);
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        assert_eq!(
            on_enter_scene_ready(&mut self.world, &ctx, ready).retcode,
            0
        );
        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        assert_eq!(on_scene_init_finish(&mut self.world, &ctx, init).retcode, 0);
        self.settle();
    }

    /// Done and post of the transfer in progress.
    pub fn done_and_post(&mut self, uid: Uid) {
        let ctx = self.ctx(uid);
        let token = self.token(uid);
        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };

        assert_eq!(on_enter_scene_done(&mut self.world, &ctx, done).retcode, 0);
        let post = PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        };

        assert_eq!(on_post_enter_scene(&mut self.world, &ctx, post).retcode, 0);
        self.settle();
    }

    /// Logs `uid` in at scene 3's born point with a two-avatar team, up to init finish.
    pub fn login_until_init(&mut self, uid: Uid) -> Entity {
        self.set_layout(SceneId(3), layout());
        self.give_team(uid);
        let player = self.player(uid);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        begin_login_enter(&mut self.world, player, login).unwrap();
        self.ready_and_init(uid);

        player
    }

    /// A guest arriving at scene 3's born point with a two-avatar team, up to init finish.
    pub fn arrive_until_init(&mut self, uid: Uid) -> Entity {
        let player = self.arrive(uid);
        self.ready_and_init(uid);

        player
    }

    /// A guest's arrival at scene 3's born point with a two-avatar team, nothing answered yet.
    pub fn arrive(&mut self, uid: Uid) -> Entity {
        self.set_layout(SceneId(3), layout());
        self.give_team(uid);
        let player = self.player(uid);
        let arrival = Arrival {
            dest: TransferDest::Born { scene_id: SceneId(3) },
            reason: TransferReason::TeamJoin,
            from: ArrivalFrom::Elsewhere,
        };

        begin_arrival(&mut self.world, player, arrival).unwrap();

        player
    }

    pub fn initialized_owner(&mut self) -> Entity {
        self.login_until_init(self.owner)
    }

    /// The owner logged in through the whole handshake.
    pub fn entered_owner(&mut self) -> Entity {
        let owner = self.initialized_owner();
        self.done_and_post(self.owner);

        owner
    }

    /// A full four-step transfer of an entered player.
    pub fn transfer(&mut self, player: Entity, dest: TransferDest, reason: TransferReason) {
        let uid = self.world.get::<PlayerUid>(player).unwrap().0;
        let started = begin_transfer(&mut self.world, player, dest, reason).unwrap();
        assert!(matches!(started, TransferStart::Started(_)));
        self.ready_and_init(uid);
        self.done_and_post(uid);
    }

    /// Seen within the normal vision range.
    pub fn spawn_in(&mut self, scene: Entity, category: EntityCategory, pos: Vec3) -> Entity {
        let range = Visibility::Range(VisionLevel::Normal);
        self.spawn(None, scene, category, pos, range, AuthorityRule::Host)
    }

    fn spawn(
        &mut self,
        target: Option<Entity>,
        scene: Entity,
        category: EntityCategory,
        pos: Vec3,
        visibility: Visibility,
        authority: AuthorityRule,
    ) -> Entity {
        let spec = SpawnSpec {
            scene,
            category,
            transform: Transform { pos, rot: Vec3::ZERO },
            visibility,
            authority,
            id: SpawnId::Allocate,
        };
        let vision = VisionContext { kind: VisionType::MEET, param: 0 };

        spawn_entities(&mut self.world, vec![(target, spec)], vision).unwrap()[0]
    }

    pub fn invoke(&mut self, uid: Uid, msg: CombatInvocationsNotify) {
        let ctx = HandlerCtx {
            uid,
            player: self.player(uid),
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        crate::invoke::on_combat_invocations(&mut self.world, &ctx, msg);
    }

    /// One entity move with motion state `state`, sent by `uid` at scene time 0.
    pub fn walk(&mut self, uid: Uid, entity: Entity, pos: Vec3, state: MotionState) {
        let id = self.world.get::<InScene>(entity).unwrap().id.raw();
        let motion_info = MotionInfo {
            pos: Some(to_vector(pos)),
            rot: Some(to_vector(Vec3::new(0.0, 90.0, 0.0))),
            state,
            ..MotionInfo::default()
        };

        let entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: id,
                motion_info: Some(motion_info),
                reliable_seq: 9,
                ..EntityMoveInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };

        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        self.invoke(uid, msg);
    }

    /// Sets last valid to `valid`, then moves the avatar on to `then` before last valid can follow.
    pub fn walk_past_last_valid(&mut self, uid: Uid, avatar: Entity, valid: Vec3, then: Vec3) {
        self.walk(uid, avatar, valid, MotionState::RUN);
        let now = self.world.resource::<WallClock>().now().0;
        self.world
            .resource_mut::<WallClock>()
            .set(UnixMillis(now + 1001));
        self.walk(uid, avatar, valid, MotionState::RUN);
        self.walk(uid, avatar, then, MotionState::RUN);
    }

    /// Takes the messages of kind `M` pushed so far.
    ///
    /// Other kinds wait for their own call.
    pub fn sent<M: Command>(&mut self) -> Vec<(Recipient, M)> {
        let pushed = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(pushed);
        let (wanted, rest) = std::mem::take(&mut self.unread)
            .into_iter()
            .partition(|entry| entry.packet.kind() == M::KIND);
        self.unread = rest;

        wanted
            .into_iter()
            .map(|entry: Outbound| {
                let message = M::try_from(entry.packet).unwrap_or_else(|_| unreachable!());
                (entry.to, message)
            })
            .collect()
    }

    /// Drops everything pushed so far, read or not.
    pub fn clear_sent(&mut self) {
        self.world.resource_mut::<Outbox>().take();
        self.unread.clear();
    }

    pub fn tick(&mut self) {
        self.tick.run(&mut self.world);
    }

    pub fn settle(&mut self) {
        let routes = self.registry.routes();
        settle(
            &mut self.world,
            routes,
            &mut self.react,
            SettleLimits::default(),
        );
    }

    /// Takes the recorded event names, so a test can skip its setup's events.
    pub fn take_event_order(&mut self) -> Vec<&'static str> {
        self.world
            .get_resource_mut::<RecordedOrder>()
            .map(|mut order| std::mem::take(&mut order.0))
            .unwrap_or_default()
    }

    pub fn events<E: Event + Clone>(&self) -> Vec<E> {
        self.world
            .get_resource::<Recorded<E>>()
            .map(|recorded| recorded.0.clone())
            .unwrap_or_default()
    }

    pub fn save(&mut self, player: Entity) -> SaveEnvelope {
        snapshot(&mut self.world, self.registry.persist(), player)
            .unwrap()
            .envelope
    }

    pub fn restore(&self, uid: Uid, envelope: &SaveEnvelope) -> Restored {
        let (mut world, _, _) = new_world(&self.registry);
        let player = restore_player(
            &mut world,
            self.registry.persist(),
            uid,
            envelope,
            WorldRole::Owner,
        )
        .unwrap();

        Restored { world, player }
    }
}

/// The 7.2 client's common fields, with its `Cold` (1) and `TransClimate` (9) speeds.
fn climate_config() -> ClimateConfig {
    ClimateConfig {
        length: 100.0,
        threshold_ratio: 1.0,
        damping_ms: 1000,
        fade_speed: 5.0,
        speeds: [(1, 1.0), (9, 25.0)].into(),
        debuffs: [(1, vec![300001, 300002])].into(),
        area_buffs: [(1, vec![300003])].into(),
    }
}

/// Each `(area, type, low)`: x and z from `low` to `low + 100`, y from 0 to 100.
fn climate(areas: &[(u32, u32, f32)]) -> ClimateAreaTypes {
    let square = |low: f32| {
        let high = low + 100.0;
        let corners = [(low, low), (high, low), (high, high), (low, high)];

        ClimateAreaShape {
            polygon: AreaPolygon {
                road_points: corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec(),
            },
            bottom: 0.0,
            top: 100.0,
            trans_points: Vec::new(),
        }
    };

    ClimateAreaTypes {
        areas: areas.iter().map(|&(area, kind, _)| (area, kind)).collect(),
        shapes: areas
            .iter()
            .map(|&(area, _, low)| (area, square(low)))
            .collect(),
    }
}
