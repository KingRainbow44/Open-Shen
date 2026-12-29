//! Saurians to ride: the transfer into a living one or a totem, and the Spiritsconces they leave.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_types::{ConfigId, GadgetId, Uid};
use open_shen_world_ability::FeatureTags;
use open_shen_world_ability::exec::lua::{AbilityLuaCall, UnscriptedLuaCall};
use open_shen_world_combat::HpReason;
use open_shen_world_group::group::{FromGroup, Group, MemberKind};
use open_shen_world_group::spawn::{RemoveMode, release_member, remove_member};
use open_shen_world_group::spawn_by_config;
use open_shen_world_scene::enter::jump_in_place;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::current_avatar;
use tracing::{debug, warn};

use crate::error::VehicleError;
use crate::gadget::{Gadget, GadgetStateComp};
use crate::interact::{is_within, stands_within};
use crate::is_alive;
use crate::monster::death::MonsterDied;
use crate::monster::{Monster, MonsterKind};
use crate::vehicle::{
    DRIVER_SEAT, Vehicle, VehicleSpawn, create_player_vehicle, destroy, enter, replace_older,
    riding,
};

const TRANSFER: &str = "SLC_Transfer_Vehicle";
const TRY_ON_MOTH: &str = "SLC_TryOnMothSpirit";

const MOTH_SPIRIT: GadgetId = GadgetId(45003201);

/// The rings' own `SGV_QuickMove_ScanMaxDistance`: the client hooks one from this far.
const MOTH_RING_M: f32 = 40.0;

/// The client offers the key from 15 m, and both may still move until the call is here.
const SAURIAN_M: f32 = 19.5;

/// The wiki's respawn time of an indwelt saurian, not read from the client.
const SAURIAN_RETURNS_AFTER: Duration = Duration::from_secs(60);

/// The wiki's respawn time of a boarded Spiritsconce, not read from the client. Totems share it.
const SPIRITSCONCE_RETURNS_AFTER: Duration = Duration::from_secs(15);

/// A saurian's species tag, on its monsters and its vehicles alike.
struct Saurian {
    tag: u32,
    vehicle: GadgetId,
}

/// The vehicles the client's own ability clears on leaving Natlan.
const SAURIANS: [Saurian; 6] = [
    Saurian { tag: 30011, vehicle: GadgetId(45003011) },
    Saurian { tag: 30012, vehicle: GadgetId(45003021) },
    Saurian { tag: 30013, vehicle: GadgetId(45003031) },
    Saurian { tag: 30014, vehicle: GadgetId(45003041) },
    Saurian { tag: 30015, vehicle: GadgetId(45003051) },
    Saurian { tag: 30016, vehicle: GadgetId(45003061) },
];

/// Totems and what they turn a player into, by the vehicle ability each preloads.
const TOTEMS: [(GadgetId, GadgetId); 8] = [
    (GadgetId(70801015), GadgetId(45003021)),
    (GadgetId(70801016), GadgetId(45003011)),
    (GadgetId(70801017), GadgetId(45003031)),
    (GadgetId(70801018), GadgetId(45003051)),
    (GadgetId(70801019), GadgetId(45003041)),
    (GadgetId(70801020), GadgetId(45003061)),
    (GadgetId(73021067), PAINT_SEELIE),
    (GadgetId(73021091), PAINT_SEELIE),
];
const PAINT_SEELIE: GadgetId = GadgetId(45004101);

#[derive(Debug, thiserror::Error)]
enum MountError {
    #[error("the call names no player in the world")]
    NoPlayer,
    #[error("the player has no avatar in the scene")]
    NoAvatar,
    #[error("the source is no living saurian and no ready totem")]
    NotASaurian,
    #[error(transparent)]
    Vehicle(#[from] VehicleError),
    #[error("the player is not seated: {0:?}")]
    Refused(Retcode),
}

pub(crate) fn on_unscripted_call(world: &mut World, event: &UnscriptedLuaCall) {
    let UnscriptedLuaCall(call) = event;
    let ride = match call.function.as_str() {
        TRANSFER => indwell,
        TRY_ON_MOTH => mount_moth,
        _ => return,
    };
    if !is_called_there(world, call) {
        debug!("{} names {:?}, who is not there", call.function, call.uid);
        return;
    }

    if let Err(error) = ride(world, call) {
        debug!("{} for {:?} did nothing: {error}", call.function, call.uid);
        show_avatar_again(world, call);
    }
}

/// The client names the player, so another's client could name anyone from afar.
fn is_called_there(world: &World, call: &AbilityLuaCall) -> bool {
    let Ok((_, player)) = caller(world, call) else {
        return false;
    };

    call.src
        .and_then(|src| entity_by_id(world, call.scene, src.entity_id))
        // The invoke's own team or avatar is no mount.
        .filter(|&mount| {
            world.get::<Monster>(mount).is_some() || world.get::<Gadget>(mount).is_some()
        })
        .is_some_and(|mount| match call.function.as_str() {
            TRY_ON_MOTH => stands_within(world, player, mount, MOTH_RING_M),
            _ => is_within(world, player, mount, SAURIAN_M),
        })
}

/// The client hides the avatar before it asks, and only a scene entry brings it back.
fn show_avatar_again(world: &mut World, call: &AbilityLuaCall) {
    let Ok((uid, player)) = caller(world, call) else {
        return;
    };

    // A repeated call is refused too, and its caller already sits in the saurian.
    if riding(world, uid).is_some() {
        return;
    }

    if let Err(retcode) = jump_in_place(world, player) {
        debug!("{uid} stays hidden after a refused mount: {retcode:?}");
    }
}

/// The saurian or totem leaves without dying: it gives no drops and counts as no kill.
fn indwell(world: &mut World, call: &AbilityLuaCall) -> Result<(), MountError> {
    let (uid, player) = caller(world, call)?;
    let source = call
        .src
        .and_then(|src| entity_by_id(world, call.scene, src.entity_id))
        .ok_or(MountError::NotASaurian)?;
    let (gadget_id, returns_after) = match totem_vehicle(world, source) {
        Some(vehicle) => (vehicle, SPIRITSCONCE_RETURNS_AFTER),
        None => living_saurian_vehicle(world, source)
            .map(|vehicle| (vehicle, SAURIAN_RETURNS_AFTER))
            .ok_or(MountError::NotASaurian)?,
    };
    let at = *world
        .get::<Transform>(source)
        .ok_or(MountError::NotASaurian)?;

    mount(world, call.scene, (uid, player), gadget_id, at)?;

    let from = world.get::<FromGroup>(source).copied();
    remove_member(world, source, RemoveMode::Silent);
    if let Some(from) = from {
        return_later(world, from, returns_after);
    }

    Ok(())
}

fn mount_moth(world: &mut World, call: &AbilityLuaCall) -> Result<(), MountError> {
    let (uid, player) = caller(world, call)?;
    let avatar = current_avatar(world, player)
        .filter(|&avatar| {
            world
                .get::<InScene>(avatar)
                .is_some_and(|at| at.scene == call.scene)
        })
        .ok_or(MountError::NoAvatar)?;
    let at = *world.get::<Transform>(avatar).ok_or(MountError::NoAvatar)?;

    mount(world, call.scene, (uid, player), MOTH_SPIRIT, at)
}

fn caller(world: &World, call: &AbilityLuaCall) -> Result<(Uid, Entity), MountError> {
    let uid = call.uid.ok_or(MountError::NoPlayer)?;
    let player = world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(MountError::NoPlayer)?;

    Ok((uid, player))
}

/// A refused seat takes the vehicle away again.
fn mount(
    world: &mut World,
    scene: Entity,
    (uid, player): (Uid, Entity),
    gadget_id: GadgetId,
    at: Transform,
) -> Result<(), MountError> {
    let spawn = VehicleSpawn {
        scene,
        owner: uid,
        gadget_id,
        pos: at.pos,
        rot: at.rot,
    };
    let vehicle = create_player_vehicle(world, spawn)?;

    enter(world, vehicle, player, DRIVER_SEAT).map_err(|retcode| {
        destroy(world, vehicle, HpReason::AttackByRecycle);
        MountError::Refused(retcode)
    })
}

/// A boarded Spiritsconce is its rider's, whoever left it, and its group grows another in place.
pub(super) fn on_boarded(world: &mut World, vehicle: Entity, uid: Uid, gadget_id: GadgetId) {
    if !SAURIANS.iter().any(|species| species.vehicle == gadget_id) {
        return;
    }

    let from = release_member(world, vehicle);
    if let Some(mut held) = world.get_mut::<Vehicle>(vehicle) {
        held.owner = Some(uid);
    }

    replace_older(world, vehicle, uid, gadget_id);
    if let Some(from) = from {
        return_later(world, from, SPIRITSCONCE_RETURNS_AFTER);
    }
}

/// A killed saurian leaves its killer a Spiritsconce.
pub(crate) fn on_monster_died(world: &mut World, died: &MonsterDied) {
    let in_open_world = world
        .get::<SceneRoot>(died.scene)
        .is_some_and(|root| root.kind == SceneKind::BigWorld);
    let Some(owner) = died.killer.filter(|_| in_open_world) else {
        return;
    };
    let Some(gadget_id) = entity_by_id(world, died.scene, died.entity_id)
        .and_then(|saurian| vehicle_of(world, saurian))
    else {
        return;
    };

    // The new one would replace the saurian of that species the killer sits in.
    let rides_one = riding(world, owner).is_some_and(|(vehicle, _)| {
        world
            .get::<Gadget>(vehicle)
            .is_some_and(|gadget| gadget.gadget_id == gadget_id)
    });
    if rides_one {
        return;
    }

    let spawn = VehicleSpawn {
        scene: died.scene,
        owner,
        gadget_id,
        pos: died.pos,
        rot: died.rot,
    };
    if let Err(error) = create_player_vehicle(world, spawn) {
        debug!(
            "saurian {} leaves no Spiritsconce: {error}",
            died.monster_id
        );
    }
}

/// `None` for a totem its group has switched off.
fn totem_vehicle(world: &World, totem: Entity) -> Option<GadgetId> {
    let gadget_id = world.get::<Gadget>(totem)?.gadget_id;
    let is_ready = world.get::<GadgetStateComp>(totem)?.0 == 0;

    TOTEMS
        .iter()
        .find(|(totem, _)| is_ready && *totem == gadget_id)
        .map(|&(_, vehicle)| vehicle)
}

fn living_saurian_vehicle(world: &World, saurian: Entity) -> Option<GadgetId> {
    is_alive(world, saurian)
        .then(|| vehicle_of(world, saurian))
        .flatten()
}

/// `None` for a boss too: they carry the species tag and nobody indwells them.
fn vehicle_of(world: &World, saurian: Entity) -> Option<GadgetId> {
    if world.get::<Monster>(saurian)?.kind == MonsterKind::Boss {
        return None;
    }

    let tags = world.get::<FeatureTags>(saurian)?;
    SAURIANS
        .iter()
        .find(|species| tags.0.contains(&species.tag))
        .map(|species| species.vehicle)
}

/// An unloaded group needs no timer: its next load spawns the member, as it holds no death.
fn return_later(world: &mut World, from: FromGroup, delay: Duration) {
    let timer = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: from.group,
        callback: on_return,
        payload: from.config_id.0.into(),
    };
    if let Err(error) = schedule(world, timer) {
        warn!(
            "{} of group {} stays away until a reload: {error}",
            from.config_id, from.group_id
        );
    }
}

fn on_return(world: &mut World, fired: Fired) {
    let (Some(group), Ok(config)) = (
        world.get::<Group>(fired.owner),
        u32::try_from(fired.payload).map(ConfigId),
    ) else {
        return;
    };

    let monsters = &group.script.monsters;
    let kind = if monsters.iter().any(|monster| monster.config_id == config) {
        MemberKind::Monster
    } else {
        MemberKind::Gadget
    };
    if let Err(error) = spawn_by_config(world, fired.owner, kind, config) {
        debug!("a boarded {config} does not return: {error}");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_resources::{Area, LuaCallType, PackDir, ResourcePack, ResourcesConfig};
    use open_shen_types::{EntityId, Vec3};
    use open_shen_world_ability::exec::lua::LuaCallSrc;

    use super::*;
    use crate::monster::death::kill_monster;
    use crate::testing::{GUEST, HILI, Harness, OWNER, SAURIAN, SAURIAN_TOTEM, SKIFF};
    use crate::vehicle::PhlogistonVehicles;

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const TEPETLISAURUS: u32 = 30011;

    struct Stage {
        harness: Harness,
        scene: Entity,
        group: Entity,
        saurian: Entity,
        saurian_id: EntityId,
    }

    /// `OWNER` beside monster 1 of group 7, which carries `tags`.
    fn stage(tags: &[u32]) -> Stage {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}"
        );
        let mut harness = Harness::new(&[(7, AT, &source)]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.load(scene, 7);
        let saurian = harness.monster(group, 1).unwrap();
        let tags = FeatureTags(tags.iter().copied().collect());
        harness.world.entity_mut(saurian).insert(tags);

        let saurian_id = harness.entity_id(saurian);

        Stage { harness, scene, group, saurian, saurian_id }
    }

    impl Stage {
        fn call(&mut self, function: &str) {
            let source_id = self.saurian_id;
            let src = LuaCallSrc {
                entity_id: source_id,
                config: None,
                gadget_id: None,
                owner_uid: None,
            };
            let call = AbilityLuaCall {
                call_type: LuaCallType::FromGroup,
                scene: self.scene,
                src: Some(src),
                source_id,
                target_id: Some(EntityId::from_raw(1)),
                ability: None,
                source_group: None,
                function: function.to_owned(),
                params: [0.0; 3],
                param_num: 0,
                call_param_list: Vec::new(),
                uid: Some(OWNER),
            };

            emit(&mut self.harness.world, UnscriptedLuaCall(call));
            self.harness.settle();
        }

        /// Puts the caller's avatar `distance_m` from the saurian.
        fn stand_off(&mut self, distance_m: f32) -> Entity {
            let world = &mut self.harness.world;
            let player = world.resource::<PlayerIndex>().get(OWNER).unwrap();
            let avatar = current_avatar(world, player).unwrap();
            world.get_mut::<Transform>(avatar).unwrap().pos = AT + Vec3::new(distance_m, 0.0, 0.0);

            avatar
        }

        fn ridden(&self) -> Option<GadgetId> {
            let (vehicle, _) = riding(&self.harness.world, OWNER)?;
            let gadget = self.harness.world.get::<crate::Gadget>(vehicle)?;

            Some(gadget.gadget_id)
        }
    }

    #[test]
    fn indwelling_a_saurian_seats_the_caller_in_its_species_vehicle_where_it_stood() {
        let mut stage = stage(&[TEPETLISAURUS]);

        stage.call(TRANSFER);

        assert_eq!(stage.ridden(), Some(SAURIAN));
        let (vehicle, _) = riding(&stage.harness.world, OWNER).unwrap();
        let world = &stage.harness.world;
        assert_eq!(world.get::<Transform>(vehicle).unwrap().pos, AT);
        assert_eq!(world.get::<Vehicle>(vehicle).unwrap().owner, Some(OWNER));
    }

    #[test]
    fn an_indwelt_saurian_leaves_alive_and_returns_after_a_minute() {
        let mut stage = stage(&[TEPETLISAURUS]);

        stage.call(TRANSFER);
        assert_eq!(stage.harness.monster(stage.group, 1), None);
        assert!(stage.harness.log().is_empty());

        stage.harness.advance(SAURIAN_RETURNS_AFTER);
        assert!(stage.harness.monster(stage.group, 1).is_some());
    }

    #[test]
    fn a_monster_of_no_saurian_species_is_not_indwelt() {
        let mut stage = stage(&[1051]);

        stage.call(TRANSFER);

        assert_eq!(stage.ridden(), None);
        assert!(stage.harness.monster(stage.group, 1).is_some());
    }

    #[test]
    fn a_refused_transfer_enters_the_scene_again_to_show_the_avatar() {
        let mut stage = stage(&[]);
        stage.harness.sent_kinds();

        stage.call(TRANSFER);

        let sent = stage.harness.sent_kinds();
        assert!(sent.contains(&MessageKind::PlayerEnterSceneNotify));
    }

    #[test]
    fn a_player_named_from_afar_or_by_no_mount_stays_undisturbed() {
        let mut stage = stage(&[TEPETLISAURUS]);
        stage.stand_off(20.0);
        stage.harness.sent_kinds();

        stage.call(TRANSFER);
        assert_eq!(stage.ridden(), None);

        let avatar = stage.stand_off(0.0);
        stage.saurian_id = stage.harness.entity_id(avatar);
        stage.call(TRANSFER);
        assert_eq!(stage.ridden(), None);

        let sent = stage.harness.sent_kinds();
        assert!(!sent.contains(&MessageKind::PlayerEnterSceneNotify));
    }

    #[test]
    fn a_saurian_seats_a_caller_from_as_far_as_the_client_asks_but_no_farther() {
        for (distance_m, ridden) in [(14.0, Some(SAURIAN)), (19.0, Some(SAURIAN)), (20.0, None)] {
            let mut stage = stage(&[TEPETLISAURUS]);
            stage.stand_off(distance_m);

            stage.call(TRANSFER);

            assert_eq!(stage.ridden(), ridden, "{distance_m} m");
        }
    }

    #[test]
    fn a_moth_ring_seats_a_caller_from_its_scan_distance_but_no_farther() {
        for (distance_m, ridden) in [(25.0, Some(MOTH_SPIRIT)), (60.0, None)] {
            let mut stage = stage(&[TEPETLISAURUS]);
            stage.stand_off(distance_m);

            stage.call(TRY_ON_MOTH);

            assert_eq!(stage.ridden(), ridden, "{distance_m} m");
        }
    }

    #[test]
    fn a_repeated_transfer_leaves_the_rider_seated() {
        let mut stage = stage(&[TEPETLISAURUS]);
        stage.call(TRANSFER);
        stage.harness.sent_kinds();

        stage.call(TRANSFER);

        assert_eq!(stage.ridden(), Some(SAURIAN));
        let sent = stage.harness.sent_kinds();
        assert!(!sent.contains(&MessageKind::PlayerEnterSceneNotify));
    }

    #[test]
    fn a_boarded_spiritsconce_is_its_riders_and_grows_again_in_place() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {SAURIAN}, \
               pos = {{ x = 150, y = 0, z = 150 }} }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}"
        );
        let mut harness = Harness::new(&[(7, AT, &source)]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let player = harness.player(OWNER);
        let group = harness.load(scene, 7);
        let ridden = harness.gadget(group, 1).unwrap();

        enter(&mut harness.world, ridden, player, DRIVER_SEAT).unwrap();
        harness.settle();
        assert_eq!(harness.gadget(group, 1), None);
        let held = harness.world.get::<Vehicle>(ridden).unwrap();
        assert_eq!(held.owner, Some(OWNER));

        harness.advance(SPIRITSCONCE_RETURNS_AFTER);
        assert_ne!(harness.gadget(group, 1), None);
        assert_eq!(riding(&harness.world, OWNER).unwrap().0, ridden);
    }

    #[test]
    fn a_boarded_spiritsconce_is_no_longer_its_killers() {
        let mut stage = stage(&[TEPETLISAURUS]);
        kill_monster(&mut stage.harness.world, stage.saurian, Some(OWNER));
        stage.harness.settle();
        stage.harness.add_guest();
        stage.harness.enter(GUEST, stage.scene, AT);
        let guest = stage.harness.player(GUEST);
        let mut vehicles = stage
            .harness
            .world
            .query_filtered::<Entity, With<Vehicle>>();
        let left = vehicles.single(&stage.harness.world).unwrap();
        enter(&mut stage.harness.world, left, guest, DRIVER_SEAT).unwrap();

        let another = VehicleSpawn {
            scene: stage.scene,
            owner: OWNER,
            gadget_id: SAURIAN,
            pos: AT,
            rot: Vec3::ZERO,
        };
        create_player_vehicle(&mut stage.harness.world, another).unwrap();
        stage.harness.settle();

        assert_eq!(riding(&stage.harness.world, GUEST).unwrap().0, left);
    }

    #[test]
    fn a_killed_saurian_leaves_its_killer_one_spiritsconce() {
        for (tag, left) in [(TEPETLISAURUS, 1), (1051, 0)] {
            let mut stage = stage(&[tag]);

            kill_monster(&mut stage.harness.world, stage.saurian, Some(OWNER));
            stage.harness.settle();

            let mut vehicles = stage.harness.world.query::<&Vehicle>();
            let owners: Vec<_> = vehicles
                .iter(&stage.harness.world)
                .map(|vehicle| vehicle.owner)
                .collect();
            assert_eq!(owners, vec![Some(OWNER); left]);
        }
    }

    #[test]
    fn a_ready_totem_turns_the_caller_into_its_saurian_and_grows_back() {
        for (state, ridden) in [(0, Some(SAURIAN)), (201, None)] {
            let source = format!(
                "gadgets = {{ {{ config_id = 1, gadget_id = {SAURIAN_TOTEM}, state = {state}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
                 init_config = {{ suite = 1 }}\n\
                 suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}"
            );
            let mut harness = Harness::new(&[(7, AT, &source)]);
            let scene = harness.big_world();
            harness.enter(OWNER, scene, AT);
            let group = harness.load(scene, 7);
            let saurian = harness.gadget(group, 1).unwrap();
            let saurian_id = harness.entity_id(saurian);
            let mut stage = Stage { harness, scene, group, saurian, saurian_id };

            stage.call(TRANSFER);

            assert_eq!(stage.ridden(), ridden, "state {state}");
            assert_eq!(stage.harness.gadget(group, 1).is_none(), ridden.is_some());
            stage.harness.advance(SPIRITSCONCE_RETURNS_AFTER);
            assert!(stage.harness.gadget(group, 1).is_some());
        }
    }

    #[test]
    fn a_boss_saurian_is_not_indwelt() {
        let mut stage = stage(&[TEPETLISAURUS]);
        let mut monster = stage.harness.world.get_mut::<Monster>(stage.saurian);
        monster.as_mut().unwrap().kind = MonsterKind::Boss;

        stage.call(TRANSFER);

        assert_eq!(stage.ridden(), None);
    }

    #[test]
    fn every_species_vehicle_carries_its_species_tag_in_the_real_pack() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: path.into() }).unwrap();
        let data = ResourcePack::load_from(&pack, &[Area::Gadget, Area::Ability]).unwrap();

        for species in SAURIANS {
            let row = data.gadget().vehicles.get(species.vehicle).unwrap();
            let tags = data.ability().feature_tags.tags(row.feature_tag_group_id);
            assert!(tags.contains(&species.tag), "{}", species.vehicle);
        }

        for (totem, vehicle) in TOTEMS {
            assert!(data.gadget().gadgets.contains(totem), "{totem}");
            assert!(data.gadget().vehicles.contains(vehicle), "{vehicle}");
        }
    }

    #[test]
    fn every_saurian_holds_its_own_phlogiston_and_the_skiff_does_not() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: path.into() }).unwrap();
        let data = ResourcePack::load_from(&pack, &[Area::Gadget, Area::Ability]).unwrap();
        let holders = PhlogistonVehicles::from_pack(&data);

        for species in SAURIANS {
            assert!(holders.holds(species.vehicle), "{}", species.vehicle);
        }

        assert!(!holders.holds(SKIFF));
    }
}
