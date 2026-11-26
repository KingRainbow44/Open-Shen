//! Fact writers: `WorldFacts`, `FieldAvatars`, `SceneUnlockFacts` and 071's `MatchFacts`.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::facts::MatchFacts;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::{ScenePoints, SceneProgress};
use open_shen_player_core::team::facts::{FieldAvatars, WorldFacts};
use open_shen_player_core::team::resonance;
use open_shen_types::{SceneId, Uid};
use open_shen_world_ability::sync_uninitialised_grants;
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
    ) {
        write_scene_unlocks(world, event.player);
    }
}

/// Written on spawn even with no `SceneProgress`, as world-scene's first write sends no list.
fn write_scene_unlocks(world: &mut World, player: Entity) {
    let facts = world
        .get::<SceneProgress>(player)
        .map(|progress| scene_unlock_facts(progress.iter()))
        .unwrap_or_default();
    if world.get::<SceneUnlockFacts>(player) != Some(&facts) {
        world.entity_mut(player).insert(facts);
    }
}

/// Unlocked world scenes and each scene's forces; empty force sets are left out.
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

/// Official `onSceneTeamChange`: the resonances and an uninitialised avatar's embryos come first.
fn rebuild_resonances(world: &mut World) {
    refresh_field_avatars(world);
    resonance::rebuild(world);
    let field = world.resource::<FieldAvatars>().0.clone();
    sync_uninitialised_grants(world, &field);
}

/// Official `isInMpMode` inputs: the world's owner, kind, mode and players, the scene's kind.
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

/// A home is no player world to match from, as official `isInMyPlayerWorld`.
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
    }
}

/// Every player's field avatars in slot order, players by uid.
fn field_avatars(world: &World) -> FieldAvatars {
    let mut players: Vec<(Uid, Entity)> = world.resource::<PlayerIndex>().iter().collect();
    players.sort_by_key(|(uid, _)| *uid);
    let avatars = players
        .into_iter()
        .flat_map(|(_, player)| on_field(world, player))
        .collect();
    FieldAvatars(avatars)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::basic::time::set_paused;
    use open_shen_types::{EntityCategory, EntityId, SceneId};
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::team::OnField;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST};
    use crate::runtime::WorldKey;

    const DUNGEON: SceneId = SceneId(1001);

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
        let presence = ScenePresence {
            scene,
            scene_id,
            kind,
        };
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
        let locked_with_forces = ScenePoints {
            forces: [7].into(),
            ..ScenePoints::default()
        };
        let locked = ScenePoints::default();
        let scenes = [
            (SceneId(101), &unlocked),
            (SceneId(3), &locked_with_forces),
            (SceneId(5), &locked),
        ];

        let expected = SceneUnlockFacts {
            unlocked_scenes: [SceneId(101)].into(),
            forces: [(SceneId(3), [7].into()), (SceneId(101), [4, 5].into())].into(),
        };
        assert_eq!(scene_unlock_facts(scenes), expected);
    }

    #[test]
    fn a_player_without_scene_progress_gets_empty_unlock_facts() {
        let mut world = bare_world();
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
        let key = WorldKey {
            kind: WorldKind::Big,
            owner: HOST,
        };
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

        let left = LeftScene {
            uid: HOST,
            scene_id: SceneId(3),
        };
        emit(&mut world, left);
        testing::emitted::<LeftScene>(&mut world, &registry);

        assert!(!fielded(&world).contains(&avatar));
    }

    #[test]
    fn a_same_scene_entry_updates_the_field_on_scene_init_finished() {
        let (registry, mut world, host) = settled_host();
        let avatar = field(&mut world, host, 0);
        let finished = SceneInitFinished {
            uid: HOST,
            scene_id: SceneId(3),
        };
        emit(&mut world, finished);
        testing::emitted::<SceneInitFinished>(&mut world, &registry);

        assert!(fielded(&world).contains(&avatar));
    }

    #[test]
    fn matching_a_lone_host_into_multiplayer_puts_it_in_co_op() {
        let (_, mut world, host) = settled_host();
        assert!(!facts(&world, host).in_mp());

        crate::coop::set_world_mp_mode(&mut world, HOST);

        assert!(facts(&world, host).world_mp);
        assert!(facts(&world, host).in_mp());
    }
}
