use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ChangeGameTimeReq, ChangeGameTimeRsp, ClientSetGameTimeReq, ClientSetGameTimeRsp,
    CombatInvocationsNotify, CombatTypeArgument, CutSceneFinishNotify, EnterSceneDoneReq,
    EnterSceneDoneRsp, EnterSceneReadyReq, EnterSceneReadyRsp, EnterWorldAreaReq,
    EnterWorldAreaRsp, EntityForceSyncReq, EntityForceSyncRsp, EntityMoveRoomNotify,
    ForceDragBackTransferNotify, PostEnterSceneReq, PostEnterSceneRsp, RefreshEntityAuthNotify,
    SceneInitFinishReq, SceneInitFinishRsp, SceneWeatherForcastReq, SceneWeatherForcastRsp,
};
use open_shen_resources::ResourcePack;
use open_shen_types::SceneId;
use tracing::warn;

use crate::aoi::{
    AoiStats, ViewHooks, VisionTable, on_entity_move_room, refilter_vision_types, update_sight,
};
use crate::area::play::drop_saved_climate;
use crate::area::{on_enter_world_area, resend_unlock_facts};
use crate::authority::{
    STALE_CHECK_PERIOD, on_refresh_entity_auth, refresh_authority, refresh_stale_holders,
};
use crate::climate::start_climate_timer;
use crate::config::WorldSceneConfig;
use crate::enter::handshake::handlers::{
    on_enter_scene_done, on_enter_scene_ready, on_post_enter_scene, on_scene_init_finish,
};
use crate::enter::leave_world;
use crate::enter::transfer::guard;
use crate::enter::unexpected_pos::{UNEXPECTED_POS_PERIOD, on_unexpected_pos_timer};
use crate::events::WorldFullKick;
use crate::ids::EntityIndex;
use crate::info::{InfoHooks, ResonanceResend, sync_avatar_look, sync_team_resonance};
use crate::invoke::{CombatInvokeRoutes, on_combat_invocations};
use crate::movement::location::{LOCATION_PERIOD, broadcast_locations};
use crate::movement::{
    MoveSpeedLimits, on_entity_force_sync, on_entity_move, on_force_drag_back_transfer,
    on_force_set_pos, on_sync_transform,
};
use crate::peer::{Peers, assign_peer};
use crate::persist;
use crate::scene::cutscene::on_cut_scene_finish;
use crate::scene::tags::on_change_scene_tag;
use crate::scene::{SceneDummyPoints, SceneIndex, SceneLayouts};
use crate::team::sync_scene_team;
use crate::weather::forecast::on_scene_weather_forcast;
use crate::weather::{WEATHER_CHECK_PERIOD, WeatherCells, check_weather};
use crate::world::players::{RTT_PERIOD, broadcast_rtt};
use crate::world::room_lock::{ROOM_LOCK_PERIOD, on_room_lock_timer};
use crate::world::time::{
    self, TIME_SYNC_PERIOD, on_change_game_time, on_client_set_game_time, sync_game_time,
};
use crate::world::{WorldMode, WorldRoot, WorldState};

pub const PLUGIN: Plugin = Plugin { name: "world-scene", api: 1, build };

/// The player world's main scene when the pack has no `WorldExcelConfigData` row for it.
pub const BIG_WORLD_MAIN_SCENE: SceneId = SceneId(3);

const DEFAULT_WORLD_ID: &str = "CONST_VALUE_DEFAULT_WORLD_ID";

/// The default world's main scene, from `WorldExcelConfigData`.
pub fn default_main_scene(data: &ResourcePack) -> SceneId {
    let world_id = data.item().const_values.u32(DEFAULT_WORLD_ID);
    let main = world_id.and_then(|world_id| data.scene().main_scene_of(world_id));

    main.unwrap_or_else(|| {
        warn!("no default world main scene in the pack, scene {BIG_WORLD_MAIN_SCENE} stands in");
        BIG_WORLD_MAIN_SCENE
    })
}

fn build(r: &mut Registrar) {
    r.init_world(init);
    r.tick(|schedule| {
        schedule.add_systems(
            (update_sight, refilter_vision_types, refresh_authority)
                .chain()
                .in_set(Phase::World),
        );
    });

    r.react(|schedule| {
        schedule.add_systems(
            (
                sync_scene_team,
                sync_avatar_look,
                sync_team_resonance.in_set(ResonanceResend),
                resend_unlock_facts,
            )
                .in_set(Phase::World),
        );
    });

    r.on_notify::<CombatInvocationsNotify>(on_combat_invocations);
    r.on_notify::<EntityMoveRoomNotify>(on_entity_move_room);
    r.on_notify::<CutSceneFinishNotify>(on_cut_scene_finish);
    r.on_notify::<ForceDragBackTransferNotify>(on_force_drag_back_transfer);
    r.on_notify::<RefreshEntityAuthNotify>(on_refresh_entity_auth);

    r.on_request::<ChangeGameTimeReq, ChangeGameTimeRsp>(on_change_game_time);
    r.on_request::<ClientSetGameTimeReq, ClientSetGameTimeRsp>(on_client_set_game_time);
    r.on_request::<EnterWorldAreaReq, EnterWorldAreaRsp>(on_enter_world_area);
    r.on_request::<EntityForceSyncReq, EntityForceSyncRsp>(on_entity_force_sync);
    r.on_request::<EnterSceneReadyReq, EnterSceneReadyRsp>(on_enter_scene_ready);
    r.on_request::<SceneInitFinishReq, SceneInitFinishRsp>(on_scene_init_finish);
    r.on_request::<EnterSceneDoneReq, EnterSceneDoneRsp>(on_enter_scene_done);
    r.on_request::<PostEnterSceneReq, PostEnterSceneRsp>(on_post_enter_scene);
    r.on_request::<SceneWeatherForcastReq, SceneWeatherForcastRsp>(on_scene_weather_forcast);
    r.on_request(on_change_scene_tag);

    r.on_player(PlayerPhase::Spawned, on_spawned);
    r.on_player(PlayerPhase::FirstLogin, time::on_first_login);
    r.on_player(PlayerPhase::Leaving, leave_world);
    r.persist(persist::PRESENCE);
    r.persist(persist::OWNED_WORLD);

    guard::register(r);
    crate::commands::register(r);
}

fn init(world: &mut World, init: &WorldInit) {
    let root = world
        .spawn((WorldRoot, PausableClock::new(0, init.now)))
        .id();
    world.insert_resource(WorldState {
        owner: init.owner,
        mode: WorldMode::Single,
        main_scene: (init.kind == WorldKind::Big).then(|| default_main_scene(&init.data)),
        root,
        owner_pause: ClockState::Running,
    });

    world.init_resource::<SceneIndex>();
    world.init_resource::<EntityIndex>();
    world.init_resource::<Peers>();
    world.init_resource::<InfoHooks>();
    world.init_resource::<ViewHooks>();
    world.init_resource::<AoiStats>();
    if world.get_resource::<VisionTable>().is_none() {
        warn!("no vision table was preset, ranged entities are never seen in this world");
    }

    world.init_resource::<SceneLayouts>();
    world.init_resource::<SceneDummyPoints>();
    world.init_resource::<WorldSceneConfig>();
    world.init_resource::<WeatherCells>();

    let mut routes = CombatInvokeRoutes::default();
    routes.add(CombatTypeArgument::ENTITY_MOVE, on_entity_move);
    routes.add(CombatTypeArgument::FORCE_SET_POS_INFO, on_force_set_pos);
    routes.add(CombatTypeArgument::SYNC_TRANSFORM, on_sync_transform);
    world.insert_resource(routes);

    match init.data.item().const_values.speed_limits() {
        Some(limits) => world.insert_resource(MoveSpeedLimits(limits)),
        None => warn!("the pack has no CONST_VALUE_MOVE_SPEED_CHECK_PARAM, speed is not checked"),
    }

    for (period, callback) in [
        (LOCATION_PERIOD, broadcast_locations as TimerFn),
        (RTT_PERIOD, broadcast_rtt),
        (STALE_CHECK_PERIOD, refresh_stale_holders),
        (TIME_SYNC_PERIOD, sync_game_time),
        (WEATHER_CHECK_PERIOD, check_weather),
        (ROOM_LOCK_PERIOD, on_room_lock_timer),
        (UNEXPECTED_POS_PERIOD, on_unexpected_pos_timer),
    ] {
        let spec = TimerSpec {
            clock: Clock::Wall,
            delay: period,
            repeat: Repeat::Every(period),
            owner: root,
            callback,
            payload: 0,
        };
        schedule(world, spec).expect("a wall timer with a non-zero period");
    }

    time::schedule_game_hour(world);
}

/// Peers first: appear info and authority read them.
fn on_spawned(world: &mut World, player: Entity) {
    if let Err(error) = assign_peer(world, player) {
        warn!("no peer for {player}: {error}");
        if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
            emit(world, WorldFullKick { uid });
        }
    }

    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) == Some(owner) {
        time::restore_game_clock(world);
    }

    start_climate_timer(world, player);
    drop_saved_climate(world, player);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        ConstValueRow, ConstValues, ItemTables, SceneTables, Table, WorldRow,
    };

    use super::*;

    fn pack(default_world: Option<&str>, worlds: Vec<WorldRow>) -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let rows = default_world.map(|id| ConstValueRow {
            name: DEFAULT_WORLD_ID.to_owned(),
            value: vec![id.to_owned()],
        });

        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", rows.into_iter().collect()).unwrap(),
            ..ItemTables::default()
        });

        pack.set_scene(SceneTables {
            worlds: Table::from_rows("worlds", worlds).unwrap(),
            ..SceneTables::default()
        });

        pack
    }

    fn world(id: u32, main_scene_id: u32) -> WorldRow {
        WorldRow {
            id,
            main_scene_id: SceneId(main_scene_id),
            ..WorldRow::default()
        }
    }

    #[test]
    fn the_main_scene_is_the_default_worlds_row_and_scene_3_without_one() {
        let worlds = || vec![world(1, 7), world(2, 2001)];

        assert_eq!(default_main_scene(&pack(Some("1"), worlds())), SceneId(7));
        assert_eq!(
            default_main_scene(&pack(Some("2"), worlds())),
            SceneId(2001)
        );
        assert_eq!(
            default_main_scene(&pack(Some("9"), worlds())),
            BIG_WORLD_MAIN_SCENE
        );
        assert_eq!(
            default_main_scene(&pack(None, worlds())),
            BIG_WORLD_MAIN_SCENE
        );
        assert_eq!(
            default_main_scene(&pack(Some("1"), Vec::new())),
            BIG_WORLD_MAIN_SCENE
        );
    }
}
