//! Arc lights: the client lets a player fly along one only while the server keeps it open.

use std::collections::BTreeMap;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ArcLightStateChangeNotify, ArcLightStateNotify};
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::{find_active_group, loads_again, member};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::SceneEnterDone;
use open_shen_world_scene::ids::InScene;

/// On a scene: the curve id of each arc light its players hold open, by the gadget it starts at.
#[derive(Component, Default)]
pub(crate) struct OpenArcLights(BTreeMap<(GroupId, ConfigId), u32>);

/// Opens the arc light that starts at the member, if one does.
pub(crate) fn open(world: &mut World, gadget: Entity, group: GroupId, config: ConfigId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.scene().arc_lights.get((group, config)) else {
        return;
    };

    let Some(scene) = world.get::<InScene>(gadget).map(|at| at.scene) else {
        return;
    };

    let mut scene_entity = world.entity_mut(scene);
    let mut lights = scene_entity.entry::<OpenArcLights>().or_default();
    if lights.get_mut().0.insert((group, config), row.id).is_none() {
        notify(world, scene, row.id, true);
    }
}

/// Shuts the lights whose gadget is gone, but none whose group is only out of range.
///
/// The client drops a rider whose light shuts, and a long flight outruns its group.
pub(crate) fn shut_gone(world: &mut World, scenes: &mut QueryState<(Entity, &OpenArcLights)>) {
    let mut gone = Vec::new();
    for (scene, lights) in scenes.iter(world) {
        for (start, curve_id) in &lights.0 {
            if is_gone(world, scene, *start) {
                gone.push((scene, *start, *curve_id));
            }
        }
    }

    for (scene, start, curve_id) in gone {
        if let Some(mut lights) = world.get_mut::<OpenArcLights>(scene) {
            lights.0.remove(&start);
        }

        notify(world, scene, curve_id, false);
    }
}

fn is_gone(world: &World, scene: Entity, (group, config): (GroupId, ConfigId)) -> bool {
    match find_active_group(world, scene, group) {
        Some(loaded) => member(world, loaded, MemberKind::Gadget, config).is_none(),
        None => !loads_again(world, scene, group),
    }
}

fn notify(world: &mut World, scene: Entity, curve_id: u32, is_unlock: bool) {
    let notify = ArcLightStateChangeNotify {
        curve_id,
        is_unlock,
        is_forward: true,
        ..ArcLightStateChangeNotify::default()
    };
    send(world, Recipient::Scene { scene, except: None }, notify);
}

/// Lists the open lights to whoever entered, an empty list too.
///
/// Scenes share curve ids, so a list left from the last scene opens the wrong lights.
pub(crate) fn on_scene_enter_done(world: &mut World, done: &SceneEnterDone) {
    if world.resource::<GameData>().0.scene().arc_lights.is_empty() {
        return;
    }

    let player = world.resource::<PlayerIndex>().get(done.uid);
    let Some(scene) = player
        .and_then(|player| world.get::<ScenePresence>(player))
        .map(|presence| presence.scene)
    else {
        return;
    };

    let open = world.get::<OpenArcLights>(scene);
    let notify = ArcLightStateNotify {
        changed_curve_id_list: open
            .map_or_else(Vec::new, |open| open.0.values().copied().collect()),
        ..ArcLightStateNotify::default()
    };
    send(world, Recipient::Player(done.uid), notify);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_resources::SceneTables;
    use open_shen_types::{Uid, Vec3};
    use open_shen_world_group::api::{remove_by_config, set_group_dead, spawn_by_config};
    use open_shen_world_group::group::dynamic::{
        Unload, register_dynamic_group, unregister_dynamic_group,
    };
    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_group::spawn::RemoveMode;

    use super::*;
    use crate::testing::{
        ARC_LIGHT, ARC_LIGHT_START, BIG_WORLD, GUEST, Harness, OWNER, PLAIN, pack, scene_tables,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const FAR: Vec3 = Vec3::new(1550.0, 0.0, 1550.0);
    const GROUP: GroupId = ARC_LIGHT_START.0;
    const START: ConfigId = ARC_LIGHT_START.1;

    struct Flight {
        harness: Harness,
        scene: Entity,
        avatar: Entity,
        group: Entity,
    }

    impl Flight {
        /// The light's group registered and loaded around the owner.
        fn new(tables: SceneTables) -> Self {
            let (config, other) = (START.0, START.0 + 1);
            let source = format!(
                "gadgets = {{ {{ config_id = {config}, gadget_id = {PLAIN}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
                   {{ config_id = {other}, gadget_id = {PLAIN}, \
                   pos = {{ x = 150, y = 0, z = 152 }}, level = 1 }} }}\n\
                 init_config = {{ suite = 1 }}\n\
                 suites = {{ {{ gadgets = {{ {config}, {other} }}, rand_weight = 100 }} }}\n"
            );
            let mut data = pack();
            data.set_scene(tables);

            let mut harness = Harness::with_data(&[(GROUP.0, AT, source.as_str())], data);
            let scene = harness.big_world();
            let avatar = harness.enter(OWNER, scene, AT);
            register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GROUP, 0).unwrap();
            harness.tick();
            let group = harness.group(scene, GROUP.0).expect("loaded");

            Self { harness, scene, avatar, group }
        }

        /// Whether each change the scene was told of opened the light.
        fn changes(&mut self) -> Vec<bool> {
            let sent = self.harness.sent::<ArcLightStateChangeNotify>().into_iter();

            sent.map(|(to, change)| {
                assert_eq!(to, Recipient::Scene { scene: self.scene, except: None });
                let is_unlock = change.is_unlock;
                let told = ArcLightStateChangeNotify {
                    curve_id: ARC_LIGHT,
                    is_unlock,
                    is_forward: true,
                    ..ArcLightStateChangeNotify::default()
                };
                assert_eq!(change, told);

                is_unlock
            })
            .collect()
        }

        fn lists(&mut self, uid: Uid) -> Vec<Vec<u32>> {
            let done = SceneEnterDone { uid, scene_id: BIG_WORLD };
            emit(&mut self.harness.world, done);
            self.harness.settle();
            let lists = self.harness.sent::<ArcLightStateNotify>().into_iter();

            lists
                .map(|(to, list)| {
                    assert_eq!(to, Recipient::Player(uid));
                    list.changed_curve_id_list
                })
                .collect()
        }

        fn remove(&mut self, mode: RemoveMode) {
            let kind = MemberKind::Gadget;
            assert!(remove_by_config(
                &mut self.harness.world,
                self.group,
                kind,
                START,
                mode
            ));
        }

        fn unregister(&mut self) {
            let world = &mut self.harness.world;
            unregister_dynamic_group(world, OWNER, BIG_WORLD, GROUP, Unload::Now);
        }

        /// Long enough for a group out of range to unload.
        fn walk(&mut self, to: Vec3) {
            self.harness.walk(self.avatar, to);
            self.harness.advance(Duration::from_secs(60));
            self.harness.tick();
        }

        fn stands(&self) -> bool {
            let group = self.harness.group(self.scene, GROUP.0);

            group.is_some_and(|group| self.harness.gadget(group, START.0).is_some())
        }
    }

    #[test]
    fn a_light_opens_as_its_gadget_appears_and_shuts_as_it_goes() {
        for mode in [RemoveMode::Silent, RemoveMode::KillIfAlive] {
            let mut flight = Flight::new(scene_tables());
            assert_eq!(flight.changes(), [true]);

            flight.remove(mode);
            flight.harness.settle();
            flight.harness.tick();

            assert_eq!(flight.changes(), [false], "{mode:?}");
        }
    }

    #[test]
    fn a_light_stays_open_for_its_riders_while_its_group_is_out_of_range() {
        let mut flight = Flight::new(scene_tables());
        assert_eq!(flight.changes(), [true]);

        flight.walk(FAR);

        assert!(!flight.stands());
        assert_eq!(flight.lists(OWNER), [vec![ARC_LIGHT]]);

        flight.walk(AT);

        assert!(flight.stands());
        assert_eq!(flight.changes(), Vec::<bool>::new());
    }

    #[test]
    fn a_light_shuts_as_its_group_is_gone_for_good() {
        let unregistered: fn(&mut Flight) = Flight::unregister;
        let dead: fn(&mut Flight) = |flight| {
            assert!(set_group_dead(
                &mut flight.harness.world,
                flight.scene,
                GROUP
            ));
        };

        for (case, end) in [("unregistered", unregistered), ("dead", dead)] {
            for from in [AT, FAR] {
                let mut flight = Flight::new(scene_tables());
                flight.walk(from);
                assert_eq!(flight.changes(), [true]);

                end(&mut flight);
                flight.harness.settle();
                flight.harness.tick();

                assert!(!flight.stands());
                assert_eq!(flight.changes(), [false], "{case} from {from:?}");
            }
        }
    }

    #[test]
    fn a_light_shuts_as_its_group_comes_back_without_its_gadget() {
        let mut flight = Flight::new(scene_tables());
        assert_eq!(flight.changes(), [true]);

        flight.remove(RemoveMode::KillIfAlive);
        let world = &mut flight.harness.world;
        unload_group(world, flight.group, UnloadReason::OutOfRange);
        flight.harness.settle();
        flight.harness.tick();

        assert!(flight.harness.group(flight.scene, GROUP.0).is_some() && !flight.stands());
        assert_eq!(flight.changes(), [false]);
    }

    #[test]
    fn a_light_whose_gadget_is_killed_and_made_again_at_once_stays_open() {
        let mut flight = Flight::new(scene_tables());
        assert_eq!(flight.changes(), [true]);

        flight.remove(RemoveMode::KillIfAlive);
        let world = &mut flight.harness.world;
        spawn_by_config(world, flight.group, MemberKind::Gadget, START).unwrap();
        flight.harness.settle();
        flight.harness.tick();

        assert!(flight.stands());
        assert_eq!(flight.changes(), Vec::<bool>::new());
    }

    #[test]
    fn whoever_enters_a_scene_is_told_its_open_lights_or_that_none_is() {
        let mut flight = Flight::new(scene_tables());
        flight.harness.add_guest();
        let room = flight.harness.room();
        flight.harness.enter(GUEST, room, AT);

        assert_eq!(flight.lists(OWNER), [vec![ARC_LIGHT]]);
        assert_eq!(flight.lists(GUEST), [Vec::<u32>::new()]);
    }

    #[test]
    fn a_pack_without_arc_lights_tells_nobody_of_any() {
        let tables = SceneTables { arc_lights: Default::default(), ..scene_tables() };
        let mut flight = Flight::new(tables);

        assert_eq!(flight.lists(OWNER), Vec::<Vec<u32>>::new());
        assert_eq!(flight.changes(), Vec::<bool>::new());
    }
}
