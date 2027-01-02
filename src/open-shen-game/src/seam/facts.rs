//! Fact writers: `WorldFacts`, `FieldAvatars`, `SceneUnlockFacts` and `MatchFacts`.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::facts::MatchFacts;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::{
    ScenePoints, SceneProgress, map_layer_group_scenes, map_layer_scenes, unlocked_map_tags,
};
use open_shen_player_core::team::facts::{FieldAvatars, WorldFacts};
use open_shen_player_core::team::{resonance, talents};
use open_shen_resources::{MapLayerGroupRow, ResourcePack};
use open_shen_types::{SceneId, Uid};
use open_shen_world_ability::sync_field_grants;
use open_shen_world_scene::area::SceneUnlockFacts;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::{EnteredScene, LeftScene, SceneInitFinished, SceneTeamChanged};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::on_field;
use open_shen_world_scene::world::{WorldMode, WorldState};

use crate::coop::{PlayerJoinedWorld, PlayerLeftWorld};

/// Registered before every other seam route, so quest and watcher routes read fresh facts.
pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.team_changed.push(rebuild_resonances);
    });

    r.on_player(PlayerPhase::Spawned, on_spawned);
    r.on_event(on_entered_scene);
    r.on_event(on_left_scene);
    r.on_event(on_scene_team_changed);
    r.on_event(on_scene_init_finished);
    r.on_event(on_player_joined_world);
    r.on_event(on_player_left_world);
    r.on_event(on_player_event);
}

fn on_spawned(world: &mut World, player: Entity) {
    refresh(world);
    write_scene_unlocks(world, player);
}

fn on_entered_scene(world: &mut World, _: &EnteredScene) {
    refresh(world);
}

fn on_left_scene(world: &mut World, _: &LeftScene) {
    refresh(world);
}

fn on_scene_team_changed(world: &mut World, _: &SceneTeamChanged) {
    refresh(world);
}

/// A same-scene entry raises no `EnteredScene`, yet `join_scene` may shrink the field.
fn on_scene_init_finished(world: &mut World, _: &SceneInitFinished) {
    refresh(world);
}

fn on_player_joined_world(world: &mut World, _: &PlayerJoinedWorld) {
    refresh(world);
}

fn on_player_left_world(world: &mut World, _: &PlayerLeftWorld) {
    refresh(world);
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if matches!(
        event.kind,
        PlayerEventKind::SceneUnlocked { .. }
            | PlayerEventKind::SceneLocked { .. }
            | PlayerEventKind::ForceChanged { .. }
            | PlayerEventKind::AreaUnlocked { .. }
            | PlayerEventKind::MapLayersChanged
    ) {
        write_scene_unlocks(world, event.player);
    }
}

/// Written on spawn even with no `SceneProgress`, as world-scene's first write sends no list.
fn write_scene_unlocks(world: &mut World, player: Entity) {
    let mut facts = world
        .get::<SceneProgress>(player)
        .map(|progress| scene_unlock_facts(progress.iter()))
        .unwrap_or_default();
    facts.map_layers = map_layer_scenes(world, player);
    facts.map_layer_groups = map_layer_group_scenes(world, player);
    facts.map_tags = unlocked_map_tags(world, player);
    if let Some(progress) = world.get::<SceneProgress>(player) {
        let pack = &world.resource::<GameData>().0;
        for (scene, points) in progress.iter() {
            include_area_layers(pack, scene, points, &mut facts);
        }
    }

    if world.get::<SceneUnlockFacts>(player) != Some(&facts) {
        world.entity_mut(player).insert(facts);
    }
}

/// Adds the layers of the scene's revealed areas, but for those a quest sets.
fn include_area_layers(
    pack: &ResourcePack,
    scene: SceneId,
    points: &ScenePoints,
    facts: &mut SceneUnlockFacts,
) {
    let (tables, quests) = (pack.scene(), pack.quest());
    let revealed = |group: &&MapLayerGroupRow| {
        let mut areas = group.area_id_list.iter();
        areas.any(|area| points.areas.contains(area))
            && tables.map_layer_group_scene(group.id) == Some(scene)
    };

    for group in tables.map_layer_groups.iter().filter(revealed) {
        // A group's default floor may belong to another group.
        let shows = |floor: u32| {
            floor == group.default_floor_id
                || tables
                    .map_layer_floors
                    .get(floor)
                    .is_some_and(|row| row.group_id == group.id)
        };
        let layers: Vec<u32> = tables
            .map_layers
            .iter()
            .filter(|layer| shows(layer.floor_id) && !quests.sets_map_layer(layer.id))
            .map(|layer| layer.id)
            .collect();
        if layers.is_empty() {
            continue;
        }

        facts
            .map_layer_groups
            .entry(scene)
            .or_default()
            .insert(group.id);
        facts.map_layers.entry(scene).or_default().extend(layers);
    }
}

/// Unlocked world scenes and each scene's forces.
///
/// Empty force sets are left out.
fn scene_unlock_facts<'a>(
    scenes: impl IntoIterator<Item = (SceneId, &'a ScenePoints)>,
) -> SceneUnlockFacts {
    let mut facts = SceneUnlockFacts::default();
    for (scene, points) in scenes {
        if points.unlocked {
            facts.unlocked_scenes.insert(scene);
        }
        if !points.forces.is_empty() {
            facts.forces.insert(scene, points.forces.clone());
        }
    }

    facts
}

/// Every player's `WorldFacts` and `MatchFacts`, the world's `FieldAvatars`, each only if changed.
pub(crate) fn refresh(world: &mut World) {
    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();
    for player in players {
        let Some(facts) = world_facts(world, player) else {
            continue;
        };

        let matching = match_facts(world, facts.in_dungeon);
        if world.get::<MatchFacts>(player) != Some(&matching) {
            world.entity_mut(player).insert(matching);
        }

        if world.get::<WorldFacts>(player) != Some(&facts) {
            world.entity_mut(player).insert(facts);
        }
    }

    refresh_field_avatars(world);
}

fn refresh_field_avatars(world: &mut World) {
    let field = field_avatars(world);
    if world.get_resource::<FieldAvatars>() != Some(&field) {
        world.insert_resource(field);
    }
}

/// Rebuilds the resonances and team passives, then the field's grants.
fn rebuild_resonances(world: &mut World) {
    refresh_field_avatars(world);
    resonance::rebuild(world);
    talents::rebuild(world);
    let field = world.resource::<FieldAvatars>().0.clone();
    sync_field_grants(world, &field);
}

/// The inputs of the mp mode check: the world's owner, kind, mode and players, the scene's kind.
fn world_facts(world: &World, player: Entity) -> Option<WorldFacts> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let state = world.get_resource::<WorldState>()?;
    let owner = state.owner;
    let home = world
        .get_resource::<WorldOwner>()
        .is_some_and(|world_owner| world_owner.kind == WorldKind::Home);
    let world_mp = home || state.mode == WorldMode::Multi;
    let players = u32::try_from(world.resource::<PlayerIndex>().len()).unwrap_or(u32::MAX);
    let last = WorldFacts::of(world, player);
    let (scene_id, in_dungeon) = world
        .get::<ScenePresence>(player)
        .map_or((last.scene_id, last.in_dungeon), |presence| {
            (presence.scene_id, presence.kind == SceneKind::Dungeon)
        });

    Some(WorldFacts {
        scene_id,
        players,
        in_own_world: owner == uid,
        is_host: owner == uid,
        in_dungeon,
        world_mp,
    })
}

/// A home is no player world to match from.
fn match_facts(world: &World, in_dungeon: bool) -> MatchFacts {
    let host = world.get_resource::<WorldState>().map(|state| state.owner);
    let home = world
        .get_resource::<WorldOwner>()
        .is_some_and(|world_owner| world_owner.kind == WorldKind::Home);
    let mut world_members: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    world_members.sort_by_key(|&uid| (Some(uid) != host, uid));

    MatchFacts {
        world_host: host.filter(|_| !home),
        world_members,
        in_dungeon,
        scene_play_battles: scene_play_battles(world),
    }
}

#[cfg(feature = "world-play")]
fn scene_play_battles(world: &World) -> Vec<(Uid, u32)> {
    super::play::scene::enabled_battles(world)
}

#[cfg(not(feature = "world-play"))]
fn scene_play_battles(_: &World) -> Vec<(Uid, u32)> {
    Vec::new()
}

/// Every player's field avatars in slot order, players by uid.
fn field_avatars(world: &World) -> FieldAvatars {
    let avatars = world
        .resource::<PlayerIndex>()
        .iter()
        .flat_map(|(_, player)| on_field(world, player))
        .collect();
    FieldAvatars(avatars)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::{Arc, OnceLock};

    use open_shen_player_core::avatar::{AddNotify, by_id, obtain};
    use open_shen_player_core::basic::time::set_paused;
    use open_shen_player_core::event::emit_player;
    use open_shen_player_core::team::specified::set_scene_team;
    use open_shen_player_core::team::{TeamId, TeamPreset, Teams};
    use open_shen_proto::Packet;
    use open_shen_proto::game::{
        AbilityControlBlock, ActionReasonType, EnterSceneReadyReq, EnterType, SceneInitFinishReq,
    };
    use open_shen_resources::{
        Area, PackDir, QuestExec, QuestExecType, QuestTables, ResourcesConfig, SceneTables,
        SubQuestRow, Table, TypeName,
    };
    use open_shen_types::{
        AbilityHash, AvatarId, ClientSeq, EntityCategory, EntityId, Guid, MainQuestId, QuestId,
        SceneId,
    };
    use open_shen_world_ability::{Abilities, InitState, key_hash};
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::enter::{
        Arrival, ArrivalFrom, TransferDest, TransferReason, begin_arrival,
    };
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::team::OnField;
    use serde_json::{Value, json};

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST};
    use crate::login::born::tests::HERO;
    use crate::runtime::WorldKey;
    use crate::runtime::testing::{LEVEL, copy_dir};

    const DUNGEON: SceneId = SceneId(1001);
    const MAP_SCENE: SceneId = SceneId(3);
    const FOREIGN_MAP_SCENE: SceneId = SceneId(5);
    const MAP_AREA: u32 = 55;
    const SHARED_MAP_AREA: u32 = 56;
    const FOREIGN_MAP_AREA: u32 = 88;
    const MAP_GROUP: u32 = 10;
    const SHARED_MAP_GROUP: u32 = 20;
    const FOREIGN_MAP_GROUP: u32 = 30;
    const MAP_FLOOR: u32 = 1001;
    const DEEP_MAP_FLOOR: u32 = 1002;
    const SHARED_MAP_FLOOR: u32 = 2001;
    const FOREIGN_MAP_FLOOR: u32 = 3001;

    fn area_map_tables() -> SceneTables {
        use open_shen_resources::{MapLayerFloorRow, MapLayerRow, WorldAreaRow, WorldAreaType};

        let group = |id, area, default_floor_id| MapLayerGroupRow {
            id,
            default_floor_id,
            area_id_list: vec![area],
        };
        let floor = |id, group_id| MapLayerFloorRow { id, group_id };
        let layer = |id| MapLayerRow { id, floor_id: id };
        let area = |area_id1, scene_id| WorldAreaRow {
            id: area_id1,
            area_id1,
            scene_id,
            area_type: WorldAreaType::Level1,
            ..Default::default()
        };

        SceneTables {
            world_areas: Table::from_rows(
                "areas",
                vec![
                    area(MAP_AREA, MAP_SCENE),
                    area(SHARED_MAP_AREA, MAP_SCENE),
                    area(FOREIGN_MAP_AREA, FOREIGN_MAP_SCENE),
                ],
            )
            .unwrap(),
            map_layer_groups: Table::from_rows(
                "groups",
                vec![
                    group(MAP_GROUP, MAP_AREA, MAP_FLOOR),
                    group(SHARED_MAP_GROUP, SHARED_MAP_AREA, MAP_FLOOR),
                    group(FOREIGN_MAP_GROUP, FOREIGN_MAP_AREA, FOREIGN_MAP_FLOOR),
                ],
            )
            .unwrap(),
            map_layer_floors: Table::from_rows(
                "floors",
                vec![
                    floor(MAP_FLOOR, MAP_GROUP),
                    floor(DEEP_MAP_FLOOR, MAP_GROUP),
                    floor(SHARED_MAP_FLOOR, SHARED_MAP_GROUP),
                    floor(FOREIGN_MAP_FLOOR, FOREIGN_MAP_GROUP),
                ],
            )
            .unwrap(),
            map_layers: Table::from_rows(
                "layers",
                vec![
                    layer(MAP_FLOOR),
                    layer(DEEP_MAP_FLOOR),
                    layer(SHARED_MAP_FLOOR),
                    layer(FOREIGN_MAP_FLOOR),
                ],
            )
            .unwrap(),
            ..Default::default()
        }
    }

    fn area_map_pack() -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.3.0");
        pack.set_scene(area_map_tables());
        pack.set_quest(QuestTables::default());

        pack
    }

    #[test]
    fn area_map_layers_leave_those_a_quest_sets_to_the_quest() {
        let exec = QuestExec {
            kind: TypeName::Known(QuestExecType::SetMapLayerUnlockState),
            params: vec![
                format!("{MAP_FLOOR};{FOREIGN_MAP_FLOOR}").into(),
                "1".into(),
            ],
        };
        let step = SubQuestRow {
            id: QuestId(100),
            main: MainQuestId(1),
            finish_exec: vec![exec],
            ..SubQuestRow::default()
        };
        let quests = QuestTables::new(
            Table::default(),
            Table::from_rows("subs", vec![step]).unwrap(),
            Table::default(),
            Table::default(),
        );
        let mut pack = area_map_pack();
        pack.set_quest(quests);

        let areas = [MAP_AREA, FOREIGN_MAP_AREA].into();
        let points = ScenePoints { areas, ..Default::default() };
        let mut facts = SceneUnlockFacts::default();

        include_area_layers(&pack, MAP_SCENE, &points, &mut facts);
        include_area_layers(&pack, FOREIGN_MAP_SCENE, &points, &mut facts);

        assert_eq!(
            facts.map_layers,
            [(MAP_SCENE, [DEEP_MAP_FLOOR].into())].into()
        );
        assert_eq!(
            facts.map_layer_groups,
            [(MAP_SCENE, [MAP_GROUP].into())].into()
        );
    }

    #[test]
    fn area_map_layers_extend_explicit_unlocks_with_every_area_floor() {
        let points = ScenePoints { areas: [MAP_AREA].into(), ..Default::default() };
        let mut facts = SceneUnlockFacts {
            map_layers: [(MAP_SCENE, [SHARED_MAP_FLOOR].into())].into(),
            map_layer_groups: [(MAP_SCENE, [SHARED_MAP_GROUP].into())].into(),
            ..Default::default()
        };

        include_area_layers(&area_map_pack(), MAP_SCENE, &points, &mut facts);

        assert_eq!(
            facts.map_layer_groups[&MAP_SCENE],
            [MAP_GROUP, SHARED_MAP_GROUP].into()
        );
        assert_eq!(
            facts.map_layers[&MAP_SCENE],
            [MAP_FLOOR, DEEP_MAP_FLOOR, SHARED_MAP_FLOOR].into()
        );
    }

    #[test]
    fn area_map_layers_include_a_default_floor_owned_by_another_group() {
        let points = ScenePoints {
            areas: [SHARED_MAP_AREA].into(),
            ..Default::default()
        };
        let mut facts = SceneUnlockFacts::default();

        include_area_layers(&area_map_pack(), MAP_SCENE, &points, &mut facts);

        assert_eq!(
            facts.map_layer_groups[&MAP_SCENE],
            [SHARED_MAP_GROUP].into()
        );
        assert_eq!(
            facts.map_layers[&MAP_SCENE],
            [MAP_FLOOR, SHARED_MAP_FLOOR].into()
        );
    }

    #[test]
    fn area_map_layers_keep_unexplored_groups_and_other_scenes_out() {
        let points = ScenePoints {
            areas: [FOREIGN_MAP_AREA].into(),
            ..Default::default()
        };
        let pack = area_map_pack();
        let mut facts = SceneUnlockFacts::default();

        include_area_layers(&pack, MAP_SCENE, &points, &mut facts);
        assert!(facts.map_layers.is_empty());
        assert!(facts.map_layer_groups.is_empty());

        include_area_layers(&pack, FOREIGN_MAP_SCENE, &points, &mut facts);
        assert_eq!(
            facts.map_layer_groups,
            [(FOREIGN_MAP_SCENE, [FOREIGN_MAP_GROUP].into())].into()
        );
        assert_eq!(
            facts.map_layers,
            [(FOREIGN_MAP_SCENE, [FOREIGN_MAP_FLOOR].into())].into()
        );
    }

    fn bare_world() -> World {
        bare_world_of(WorldKind::Big, WorldMode::Single)
    }

    fn bare_world_of(kind: WorldKind, mode: WorldMode) -> World {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.insert_resource(WorldOwner { uid: HOST, kind });
        let root = world.spawn_empty().id();
        world.insert_resource(WorldState {
            owner: HOST,
            mode,
            main_scene: Some(SceneId(3)),
            root,
            owner_pause: ClockState::Running,
        });

        world
    }

    fn player_in(world: &mut World, uid: Uid, scene_id: SceneId, kind: SceneKind) -> Entity {
        let scene = world.spawn_empty().id();
        let presence = ScenePresence { scene, scene_id, kind };

        world.spawn((PlayerUid(uid), presence)).id()
    }

    fn facts(world: &World, player: Entity) -> WorldFacts {
        *world
            .get::<WorldFacts>(player)
            .expect("the seam wrote facts")
    }

    fn field(world: &mut World, player: Entity, slot: u8) -> Entity {
        let weapon_id = EntityId::new(EntityCategory::Weapon, u32::from(slot) + 1).unwrap();
        world
            .spawn((OnField { slot, weapon_id }, ChildOf(player)))
            .id()
    }

    #[test]
    fn scene_unlock_facts_copy_unlocked_scenes_and_non_empty_forces() {
        let unlocked = ScenePoints {
            unlocked: true,
            forces: [4, 5].into(),
            ..ScenePoints::default()
        };

        let locked_with_forces = ScenePoints { forces: [7].into(), ..ScenePoints::default() };
        let locked = ScenePoints::default();
        let scenes = [
            (SceneId(101), &unlocked),
            (SceneId(3), &locked_with_forces),
            (SceneId(5), &locked),
        ];

        let expected = SceneUnlockFacts {
            unlocked_scenes: [SceneId(101)].into(),
            forces: [(SceneId(3), [7].into()), (SceneId(101), [4, 5].into())].into(),
            ..SceneUnlockFacts::default()
        };

        assert_eq!(scene_unlock_facts(scenes), expected);
    }

    #[test]
    fn a_player_without_scene_progress_gets_empty_unlock_facts() {
        let mut world = bare_world();
        world.insert_resource(GameData(resonance_pack()));
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        write_scene_unlocks(&mut world, host);

        let facts = world.get::<SceneUnlockFacts>(host);
        assert_eq!(facts, Some(&SceneUnlockFacts::default()));
    }

    #[test]
    fn a_lone_owner_gets_single_player_facts() {
        let mut world = bare_world();
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        refresh(&mut world);

        let expected = WorldFacts {
            scene_id: SceneId(3),
            players: 1,
            in_own_world: true,
            is_host: true,
            in_dungeon: false,
            world_mp: false,
        };

        assert_eq!(facts(&world, host), expected);
        assert!(!facts(&world, host).in_mp());
    }

    #[test]
    fn a_guest_puts_both_players_in_co_op() {
        let mut world = bare_world();
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        let guest = player_in(&mut world, GUEST, SceneId(3), SceneKind::BigWorld);
        refresh(&mut world);

        let (host, guest) = (facts(&world, host), facts(&world, guest));
        assert_eq!(
            (host.players, host.in_own_world, host.is_host),
            (2, true, true)
        );
        assert_eq!(
            (guest.players, guest.in_own_world, guest.is_host),
            (2, false, false)
        );
        assert!(host.in_mp() && guest.in_mp());
    }

    #[test]
    fn the_last_guest_leaving_writes_one_player_instead_of_removing_the_facts() {
        let mut world = bare_world();
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        let guest = player_in(&mut world, GUEST, SceneId(3), SceneKind::BigWorld);
        refresh(&mut world);
        world.despawn(guest);
        refresh(&mut world);

        assert_eq!(facts(&world, host).players, 1);
        assert!(!facts(&world, host).in_mp());
    }

    #[test]
    fn a_home_owner_alone_is_in_co_op() {
        let mut world = bare_world_of(WorldKind::Home, WorldMode::Single);
        let host = player_in(&mut world, HOST, SceneId(2001), SceneKind::HomeWorld);
        refresh(&mut world);

        assert_eq!(facts(&world, host).players, 1);
        assert!(facts(&world, host).world_mp);
        assert!(facts(&world, host).in_mp());
    }

    #[test]
    fn a_lone_host_in_a_multiplayer_world_is_in_co_op() {
        let mut world = bare_world_of(WorldKind::Big, WorldMode::Multi);
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        refresh(&mut world);

        assert!(facts(&world, host).world_mp);
        assert!(facts(&world, host).in_mp());
    }

    #[test]
    fn match_facts_list_the_host_first_then_by_uid() {
        let mut world = bare_world();
        let early = Uid(HOST.0 - 1);
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        player_in(&mut world, GUEST, SceneId(3), SceneKind::BigWorld);
        let guest = player_in(&mut world, early, DUNGEON, SceneKind::Dungeon);
        refresh(&mut world);

        let expected = MatchFacts {
            world_host: Some(HOST),
            world_members: vec![HOST, early, GUEST],
            in_dungeon: false,
            scene_play_battles: Vec::new(),
        };

        assert_eq!(world.get::<MatchFacts>(host), Some(&expected));
        let in_dungeon = world.get::<MatchFacts>(guest).map(|facts| facts.in_dungeon);
        assert_eq!(in_dungeon, Some(true));
    }

    #[test]
    fn a_home_has_no_match_host() {
        let mut world = bare_world_of(WorldKind::Home, WorldMode::Single);
        let host = player_in(&mut world, HOST, SceneId(2001), SceneKind::HomeWorld);
        refresh(&mut world);

        let expected = MatchFacts {
            world_host: None,
            world_members: vec![HOST],
            in_dungeon: false,
            scene_play_battles: Vec::new(),
        };

        assert_eq!(world.get::<MatchFacts>(host), Some(&expected));
    }

    #[test]
    fn a_dungeon_scene_sets_in_dungeon() {
        let mut world = bare_world();
        let host = player_in(&mut world, HOST, DUNGEON, SceneKind::Dungeon);
        refresh(&mut world);

        assert_eq!(facts(&world, host).scene_id, DUNGEON);
        assert!(facts(&world, host).in_dungeon);
    }

    #[test]
    fn a_player_between_scenes_keeps_its_last_scene_facts() {
        let mut world = bare_world();
        let host = player_in(&mut world, HOST, DUNGEON, SceneKind::Dungeon);
        refresh(&mut world);
        world.entity_mut(host).remove::<ScenePresence>();
        refresh(&mut world);

        assert_eq!(facts(&world, host).scene_id, DUNGEON);
        assert!(facts(&world, host).in_dungeon);
    }

    #[test]
    fn unchanged_facts_and_field_are_not_rewritten() {
        let mut world = bare_world();
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        field(&mut world, host, 0);
        refresh(&mut world);
        let facts_tick = world
            .entity(host)
            .get_ref::<WorldFacts>()
            .unwrap()
            .last_changed();
        let field_tick = world.resource_ref::<FieldAvatars>().last_changed();
        world.increment_change_tick();
        refresh(&mut world);

        let entity = world.entity(host);
        assert_eq!(
            entity.get_ref::<WorldFacts>().unwrap().last_changed(),
            facts_tick
        );
        assert_eq!(
            world.resource_ref::<FieldAvatars>().last_changed(),
            field_tick
        );
    }

    #[test]
    fn field_avatars_list_every_players_field_in_slot_order() {
        let mut world = bare_world();
        let host = player_in(&mut world, HOST, SceneId(3), SceneKind::BigWorld);
        let guest = player_in(&mut world, GUEST, SceneId(3), SceneKind::BigWorld);
        let guest_avatar = field(&mut world, guest, 0);
        let second = field(&mut world, host, 1);
        let first = field(&mut world, host, 0);
        refresh(&mut world);

        let expected = FieldAvatars(vec![first, second, guest_avatar]);
        assert_eq!(*world.resource::<FieldAvatars>(), expected);
    }

    #[test]
    fn entering_a_dungeon_reaches_the_facts_through_the_route() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::into_dungeon(&mut world, host, DungeonKind::Plot);
        let scene_id = world.get::<ScenePresence>(host).unwrap().scene_id;
        let entered = EnteredScene {
            uid: HOST,
            scene_id,
            kind: SceneKind::Dungeon,
            owner_uid: HOST,
            enter_type: EnterType::ENTER_DUNGEON,
        };

        emit(&mut world, entered);
        testing::emitted::<EnteredScene>(&mut world, &registry);

        assert_eq!(facts(&world, host).scene_id, scene_id);
        assert!(facts(&world, host).in_dungeon);
    }

    #[test]
    fn the_host_stays_in_multiplayer_after_the_last_guest_leaves() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        open_shen_world_scene::world::set_mode(&mut world, WorldMode::Multi);
        refresh(&mut world);
        assert!(facts(&world, host).world_mp);
        world.despawn(guest);
        let key = WorldKey { kind: WorldKind::Big, owner: HOST };
        crate::coop::left(&mut world, key, GUEST);
        testing::emitted::<PlayerLeftWorld>(&mut world, &registry);

        assert_eq!(facts(&world, host).players, 1);
        assert!(facts(&world, host).world_mp);
        assert!(facts(&world, host).in_mp());
    }

    #[test]
    fn a_spawned_guest_resumes_the_hosts_paused_clock() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        if world.get::<PausableClock>(host).is_none() {
            world
                .entity_mut(host)
                .insert(PausableClock::new(0, testing::NOW));
        }

        set_paused(&mut world, host, ClockState::Paused);
        assert_eq!(
            world.get::<PausableClock>(host).unwrap().state(),
            ClockState::Paused
        );
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        testing::emitted::<PlayerJoinedWorld>(&mut world, &registry);

        let clock = world.get::<PausableClock>(host).unwrap();
        assert_eq!(clock.state(), ClockState::Running);
    }

    /// A spawned host with its first settle done, so later facts come only from what a test emits.
    fn settled_host() -> (Arc<Registry>, World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::emitted::<PlayerJoinedWorld>(&mut world, &registry);

        (registry, world, host)
    }

    fn fielded(world: &World) -> &[Entity] {
        &world.resource::<FieldAvatars>().0
    }

    #[test]
    fn a_scene_team_change_reaches_the_field_through_the_route() {
        let (registry, mut world, host) = settled_host();
        let avatar = field(&mut world, host, 0);
        emit(&mut world, SceneTeamChanged { uid: HOST });
        testing::emitted::<SceneTeamChanged>(&mut world, &registry);

        assert!(fielded(&world).contains(&avatar));
    }

    #[test]
    fn leaving_a_scene_drops_the_players_field_through_the_route() {
        let (registry, mut world, host) = settled_host();
        let avatar = field(&mut world, host, 0);
        emit(&mut world, SceneTeamChanged { uid: HOST });
        testing::emitted::<SceneTeamChanged>(&mut world, &registry);
        assert!(fielded(&world).contains(&avatar));

        world.despawn(avatar);
        world.entity_mut(host).remove::<ScenePresence>();

        let left = LeftScene { uid: HOST, scene_id: SceneId(3) };
        emit(&mut world, left);
        testing::emitted::<LeftScene>(&mut world, &registry);

        assert!(!fielded(&world).contains(&avatar));
    }

    #[test]
    fn a_same_scene_entry_updates_the_field_on_scene_init_finished() {
        let (registry, mut world, host) = settled_host();
        let avatar = field(&mut world, host, 0);
        let finished = SceneInitFinished { uid: HOST, scene_id: SceneId(3) };
        emit(&mut world, finished);
        testing::emitted::<SceneInitFinished>(&mut world, &registry);

        assert!(fielded(&world).contains(&avatar));
    }

    #[test]
    fn a_map_layer_change_rewrites_the_unlock_facts_through_the_route() {
        let (registry, mut world, host) = settled_host();
        world.entity_mut(host).remove::<SceneUnlockFacts>();

        emit_player(&mut world, host, PlayerEventKind::MapLayersChanged);
        testing::emitted::<PlayerEvent>(&mut world, &registry);

        assert!(world.get::<SceneUnlockFacts>(host).is_some());
    }

    #[test]
    fn matching_a_lone_host_into_multiplayer_puts_it_in_co_op() {
        let (_, mut world, host) = settled_host();
        assert!(!facts(&world, host).in_mp());

        crate::coop::set_world_mp_mode(&mut world, HOST);

        assert!(facts(&world, host).world_mp);
        assert!(facts(&world, host).in_mp());
    }

    pub(crate) const PYRO: AvatarId = AvatarId(10000902);
    pub(crate) const PYRO_TWO: AvatarId = AvatarId(10000903);
    pub(crate) const HYDRO: AvatarId = AvatarId(10000904);
    pub(crate) const ELECTRO: AvatarId = AvatarId(10000905);
    pub(crate) const ANEMO: AvatarId = AvatarId(10000906);
    /// The fixture's Fire (two Pyro) and all-different (four elements) rows, each one ability.
    pub(crate) const FIRE: AbilityHash = AbilityHash::of("TeamResonance_Fire_Lv2");
    #[cfg(feature = "feature-exploration")]
    pub(crate) const ALL_DIFFERENT: AbilityHash = AbilityHash::of("TeamResonance_AllDifferent");
    /// The Fire row's `paramList` puts 0.25 in the `%1` its `ModifyAbility` adds to this special.
    const FIRE_ATTACK_RATIO: &str = "TeamResonance_Fire_Lv2_AttackRatio";
    pub(crate) const FISHING_GROUP: &str = "AbilityGroup_Fishing_Test";
    #[cfg(feature = "feature-exploration")]
    pub(crate) const FISHING: AbilityHash = AbilityHash::of("Fishing_Test");

    /// The fixture pack plus five elemental hero copies and the resonance and fishing abilities.
    pub(crate) fn resonance_pack() -> Arc<ResourcePack> {
        static PACK: OnceLock<Arc<ResourcePack>> = OnceLock::new();
        PACK.get_or_init(|| Arc::new(build_resonance_pack("resonance")))
            .clone()
    }

    /// `name` keeps two packs built at once in folders of their own.
    pub(crate) fn build_resonance_pack(name: &str) -> ResourcePack {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
        );
        let name = format!("open-shen-game-{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        copy_dir(Path::new(fixture), &root);

        let depot = |avatar: AvatarId| u64::from(avatar.0 - 10_000_000);
        let skill = |avatar: AvatarId| depot(avatar) * 100 + 4;
        let elements = [
            (PYRO, "Fire"),
            (PYRO_TWO, "Fire"),
            (HYDRO, "Water"),
            (ELECTRO, "Electric"),
            (ANEMO, "Wind"),
        ];
        let excel = root.join("ExcelBinOutput");
        let avatars = elements.map(|(avatar, _)| {
            let fields =
                json!({ "skillDepotId": depot(avatar), "candSkillDepotIds": [depot(avatar)] });
            (u64::from(avatar.0), fields)
        });

        push_copies(
            &excel.join("AvatarExcelConfigData.json"),
            HERO.into(),
            &avatars,
        );
        let depots =
            elements.map(|(avatar, _)| (depot(avatar), json!({ "energySkill": skill(avatar) })));
        push_copies(
            &excel.join("AvatarSkillDepotExcelConfigData.json"),
            901,
            &depots,
        );
        let skills =
            elements.map(|(avatar, element)| (skill(avatar), json!({ "costElemType": element })));
        push_copies(
            &excel.join("AvatarSkillExcelConfigData.json"),
            90104,
            &skills,
        );

        let write = |path: &str, json: Value| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, json.to_string()).unwrap();
        };

        let add = |name: &str| json!([{ "$type": "AddAbility", "abilityName": name }]);
        let fire = json!([
            { "$type": "AddAbility", "abilityName": "TeamResonance_Fire_Lv2" },
            { "$type": "ModifyAbility", "abilityName": "TeamResonance_Fire_Lv2",
              "paramDelta": "%1", "paramSpecial": FIRE_ATTACK_RATIO },
        ]);
        let talents = json!({
            "TeamResonance_Fire_Lv2": fire,
            "TeamResonance_AllDifferent": add("TeamResonance_AllDifferent"),
        });

        write("BinOutput/Talent/TeamResonance.json", talents);
        let config = |name: &str| json!({ "Default": { "abilityName": name } });
        let fire = json!({ "Default": {
            "abilityName": "TeamResonance_Fire_Lv2",
            "abilitySpecials": { FIRE_ATTACK_RATIO: 0.0 },
        }});

        let abilities = json!([
            fire,
            config("TeamResonance_AllDifferent"),
            config("Fishing_Test"),
        ]);
        write("BinOutput/Ability/TeamResonance.json", abilities);
        let group = json!({ FISHING_GROUP: {
            "abilityGroupTargetType": "ABILITY_GROUP_TARGET_AVATAR",
            "targetAbilities": [{ "abilityName": "Fishing_Test", "abilityOverride": "" }],
        }});

        write("BinOutput/AbilityGroup/Fishing.json", group);

        let config = ResourcesConfig { path: root.clone() };
        let pack = ResourcePack::load_from(&PackDir::open(&config).unwrap(), &Area::ALL).unwrap();
        fs::remove_dir_all(&root).unwrap();

        pack
    }

    /// Appends a copy of row `template` per entry, with its id and the entry's fields.
    fn push_copies(path: &Path, template: u64, copies: &[(u64, Value)]) {
        let mut rows: Vec<Value> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let template = rows
            .iter()
            .find(|row| row["id"] == template)
            .unwrap()
            .clone();
        for (id, fields) in copies {
            let mut row = template.clone();
            row["id"] = (*id).into();
            for (key, value) in fields.as_object().unwrap() {
                row[key] = value.clone();
            }

            rows.push(row);
        }

        fs::write(path, Value::from(rows).to_string()).unwrap();
    }

    /// The co-op test registry with world-ability, whose embryos the team updates carry.
    pub(crate) fn ability_registry() -> Arc<Registry> {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(crate::coop::plugin());
        registrar.add(open_shen_world_ability::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);

        Arc::new(registrar.finish().unwrap())
    }

    pub(crate) fn obtained(world: &mut World, player: Entity, ids: &[AvatarId]) -> Vec<Entity> {
        let reason = ActionReasonType::ADD_AVATAR;
        ids.iter()
            .map(|id| {
                obtain(world, player, *id, reason, AddNotify::Skip);
                by_id(world, player, *id).unwrap()
            })
            .collect()
    }

    /// Each of `ids` obtained by `player`, then its scene team in that order, settled.
    pub(crate) fn field_team(
        world: &mut World,
        registry: &Registry,
        player: Entity,
        ids: &[AvatarId],
    ) -> Vec<Entity> {
        let avatars = obtained(world, player, ids);
        let guids: Vec<Guid> = avatars
            .iter()
            .map(|avatar| world.get::<ObjectGuid>(*avatar).unwrap().0)
            .collect();
        set_scene_team(world, player, &guids);

        let (mut react, limits) = (registry.build_react(), SettleLimits::default());
        settle(world, registry.routes(), &mut react, limits);

        avatars
    }

    /// The client's ability init finished for each of `avatars`.
    pub(crate) fn loaded(world: &mut World, avatars: &[Entity]) {
        for avatar in avatars {
            world.get_mut::<Abilities>(*avatar).unwrap().init = InitState::Finished;
        }
    }

    pub(crate) fn entity_id(world: &World, avatar: Entity) -> u32 {
        world.get::<InScene>(avatar).unwrap().id.raw()
    }

    /// Each team update entry and ability change in send order, with its `watched` embryos.
    pub(crate) fn embryo_sends(
        sent: Vec<(Recipient, Packet)>,
        watched: &[AbilityHash],
    ) -> Vec<(&'static str, u32, Vec<AbilityHash>)> {
        let held = |block: Option<AbilityControlBlock>| -> Vec<AbilityHash> {
            block
                .map(|block| block.ability_embryo_list)
                .unwrap_or_default()
                .into_iter()
                .map(|embryo| AbilityHash(embryo.ability_name_hash))
                .filter(|hash| watched.contains(hash))
                .collect()
        };

        sent.into_iter()
            .flat_map(|(_, packet)| match packet {
                Packet::SceneTeamUpdateNotify(update) => update
                    .scene_team_avatar_list
                    .into_iter()
                    .map(|entry| ("team", entry.entity_id, held(entry.ability_control_block)))
                    .collect(),
                Packet::AbilityChangeNotify(change) => {
                    vec![(
                        "change",
                        change.entity_id,
                        held(change.ability_control_block),
                    )]
                }
                _ => Vec::new(),
            })
            .collect()
    }

    /// Runs `uid`'s request through its registered handler, queues the answer and settles.
    pub(crate) fn send_request(world: &mut World, registry: &Registry, uid: Uid, req: Packet) {
        let Some(Handler::Request(handler)) = registry.handler(req.kind()) else {
            panic!("no request handler for {:?}", req.kind());
        };

        let ctx = HandlerCtx {
            uid,
            player: world.resource::<PlayerIndex>().get(uid).unwrap(),
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let rsp = handler(world, &ctx, req);
        world
            .resource_mut::<Outbox>()
            .send_packet(Recipient::Player(uid), rsp);

        let (mut react, limits) = (registry.build_react(), SettleLimits::default());
        settle(world, registry.routes(), &mut react, limits);
    }

    #[test]
    fn a_guests_join_update_carries_the_hosts_new_resonance_embryos() {
        let registry = ability_registry();
        let mut world = testing::world(&registry, HOST);
        world.insert_resource(GameData(resonance_pack()));
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let host_team = field_team(&mut world, &registry, host, &[PYRO, HYDRO]);
        loaded(&mut world, &host_team);
        open_shen_world_scene::world::set_mode(&mut world, WorldMode::Multi);
        let role = WorldRole::Guest;
        let envelope = SaveEnvelope::default();
        let guest = registry
            .restore_player(&mut world, GUEST, &envelope, role)
            .unwrap();
        let guest_team = obtained(&mut world, guest, &[PYRO_TWO, ELECTRO]);
        let guids: Vec<Guid> = guest_team
            .iter()
            .map(|avatar| world.get::<ObjectGuid>(*avatar).unwrap().0)
            .collect();
        let preset = TeamPreset {
            last_current: Some(guids[0]),
            avatars: guids,
            ..TeamPreset::default()
        };

        let teams = Teams {
            presets: [(TeamId::FIRST, preset)].into(),
            current: TeamId::FIRST,
            ..Teams::default()
        };

        world.entity_mut(guest).insert(teams);
        let arrival = Arrival {
            dest: TransferDest::Born { scene_id: SceneId(3) },
            reason: TransferReason::TeamJoin,
            from: ArrivalFrom::Elsewhere,
        };

        let token = begin_arrival(&mut world, guest, arrival).unwrap().0;
        testing::sent(&mut world);

        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        send_request(&mut world, &registry, GUEST, ready.into());
        testing::sent(&mut world);
        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        send_request(&mut world, &registry, GUEST, init.into());

        let id = |avatar: Entity| entity_id(&world, avatar);
        let (pyro, hydro) = (id(host_team[0]), id(host_team[1]));
        let (pyro_two, electro) = (id(guest_team[0]), id(guest_team[1]));
        let expected = [
            ("team", pyro, vec![FIRE]),
            ("team", hydro, vec![FIRE]),
            ("team", pyro_two, vec![FIRE]),
            ("team", electro, vec![FIRE]),
            ("change", pyro, vec![FIRE]),
            ("change", hydro, vec![FIRE]),
        ];
        let sent = testing::sent(&mut world);
        assert_eq!(embryo_sends(sent, &[FIRE]), expected);
    }

    fn fire_attack_ratio(world: &World, avatar: Entity) -> Option<f32> {
        let abilities = world.get::<Abilities>(avatar)?;
        let fire = abilities
            .iter()
            .find(|instance| instance.config.hash == FIRE)?;

        fire.server_overrides.get(key_hash(FIRE_ATTACK_RATIO))
    }

    #[test]
    fn a_second_pyro_swapped_in_updates_first_then_tells_each_stayer_its_quarter_attack() {
        let registry = ability_registry();
        let mut world = testing::world(&registry, HOST);
        world.insert_resource(GameData(resonance_pack()));
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let team = field_team(
            &mut world,
            &registry,
            player,
            &[PYRO, HYDRO, ELECTRO, ANEMO],
        );
        loaded(&mut world, &team);
        let second = obtained(&mut world, player, &[PYRO_TWO])[0];
        let stayers = &team[..3];
        let guids: Vec<Guid> = stayers
            .iter()
            .chain([&second])
            .map(|avatar| world.get::<ObjectGuid>(*avatar).unwrap().0)
            .collect();
        testing::sent(&mut world);

        set_scene_team(&mut world, player, &guids);
        let (mut react, limits) = (registry.build_react(), SettleLimits::default());
        settle(&mut world, registry.routes(), &mut react, limits);

        let ids: Vec<u32> = stayers
            .iter()
            .chain([&second])
            .map(|avatar| entity_id(&world, *avatar))
            .collect();
        let mut expected: Vec<(&str, u32, Vec<AbilityHash>)> = Vec::new();
        for id in &ids {
            expected.push(("team", *id, vec![FIRE]));
        }

        for id in &ids[..3] {
            expected.push(("change", *id, vec![FIRE]));
        }

        assert_eq!(embryo_sends(testing::sent(&mut world), &[FIRE]), expected);
        for avatar in stayers.iter().chain([&second]) {
            assert_eq!(fire_attack_ratio(&world, *avatar), Some(0.25));
        }
    }
}
