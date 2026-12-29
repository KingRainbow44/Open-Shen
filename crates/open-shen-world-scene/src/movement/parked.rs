//! Vehicles nobody drives, which a client far away lets fall.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_types::{UnixMillis, Vec3};

use crate::aoi::{PlayerView, show_again};
use crate::authority::AuthorityLocked;
use crate::entity::Transform;
use crate::team::current_avatar;

/// Assumed: past about this distance the client drops the floor under a parked vehicle.
const REACH_M: f32 = 60.0;
const SAME_PLACE_M: f32 = 1.0;
const SHOW_EVERY: Duration = Duration::from_secs(1);

/// Only a driver, an operator or a holder nearby moves the entity.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Parkable;

/// On a player: the parked vehicles its client may have elsewhere than we do.
#[derive(Component, Debug, Default)]
struct Misplaced(BTreeMap<Entity, Shown>);

#[derive(Clone, Copy, Debug, Default)]
struct Shown {
    since_away: bool,
    at: Option<UnixMillis>,
}

/// Does nobody drive or operate this vehicle?
pub(super) fn is_parked(world: &World, entity: Entity) -> bool {
    world.get::<Parkable>(entity).is_some() && world.get::<AuthorityLocked>(entity).is_none()
}

/// Does the entity keep its place against its holder's move to `to`?
pub(super) fn stays_parked(
    world: &mut World,
    player: Entity,
    entity: Entity,
    to: Option<Vec3>,
) -> bool {
    if world.get::<Parkable>(entity).is_none() {
        return false;
    }

    if !is_parked(world, entity) {
        forget(world, player, entity);
        return false;
    }

    let is_in_place = place(world, entity)
        .zip(to)
        .is_some_and(|(parked, to)| parked.distance(to) < SAME_PLACE_M);
    if is_in_place {
        forget(world, player, entity);
        return is_away(world, player, entity);
    }

    is_misplaced(world, player, entity)
}

/// Does the player's client have the parked vehicle elsewhere, so its word on it doesn't count?
///
/// A client near enough to notice is shown the vehicle again.
pub fn is_misplaced(world: &mut World, player: Entity, entity: Entity) -> bool {
    if !is_parked(world, entity) {
        return false;
    }

    if is_away(world, player, entity) {
        let mut player = world.entity_mut(player);
        let mut misplaced = player.entry::<Misplaced>().or_default().into_mut();
        misplaced.0.entry(entity).or_default().since_away = false;
        return true;
    }

    let misplaced = world.get::<Misplaced>(player);
    if misplaced.is_none_or(|misplaced| !misplaced.0.contains_key(&entity)) {
        return false;
    }

    show_in_place(world, player, entity);

    true
}

/// Shows a player on its way back each vehicle its client may have let fall.
pub(super) fn show_misplaced(world: &mut World, player: Entity) {
    let Some(misplaced) = world.get::<Misplaced>(player) else {
        return;
    };

    let waiting: Vec<Entity> = misplaced
        .0
        .iter()
        .filter(|(_, shown)| !shown.since_away)
        .map(|(entity, _)| *entity)
        .collect();
    for entity in waiting {
        // The client builds one that comes back into view anew.
        let in_view = world
            .get::<PlayerView>(player)
            .is_some_and(|view| view.visible.contains_key(&entity));
        if !in_view || !is_parked(world, entity) {
            forget(world, player, entity);
        } else if !is_away(world, player, entity) {
            show_in_place(world, player, entity);
        }
    }
}

fn show_in_place(world: &mut World, player: Entity, entity: Entity) {
    let now = world.resource::<WallClock>().now();
    let Some(mut misplaced) = world.get_mut::<Misplaced>(player) else {
        return;
    };

    let shown = misplaced.0.entry(entity).or_default();
    // An admin can set the clock back.
    let is_recent = |at| at <= now && now.saturating_since(at) < SHOW_EVERY;
    if shown.at.is_some_and(is_recent) {
        return;
    }

    *shown = Shown { since_away: true, at: Some(now) };
    show_again(world, player, entity);
}

fn forget(world: &mut World, player: Entity, entity: Entity) {
    if let Some(mut misplaced) = world.get_mut::<Misplaced>(player) {
        misplaced.0.remove(&entity);
    }
}

/// Is the player's avatar too far off for its client to hold the vehicle up?
fn is_away(world: &World, player: Entity, entity: Entity) -> bool {
    let avatar = current_avatar(world, player).and_then(|avatar| place(world, avatar));

    avatar
        .zip(place(world, entity))
        .is_some_and(|(avatar, parked)| avatar.xz().distance(parked.xz()) > REACH_M)
}

fn place(world: &World, entity: Entity) -> Option<Vec3> {
    world.get::<Transform>(entity).map(|at| at.pos)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        CombatInvocationsNotify, CombatInvokeEntry, EntityForceSyncReq, EvtSyncTransform,
        ForwardType, MotionInfo, MotionState, Retcode, SceneEntityAppearNotify,
        SceneEntityDisappearNotify,
    };
    use open_shen_types::{EntityCategory, SceneId, Uid};

    use super::*;
    use crate::ids::InScene;
    use crate::movement::on_entity_force_sync;
    use crate::testing::{self, Harness};

    const GUEST: Uid = Uid(20);
    const FAR_OFF_M: f32 = 100.0;
    const COMING_BACK_M: f32 = 50.0;

    struct Stage {
        harness: Harness,
        scene: Entity,
        avatar: Entity,
        vehicle: Entity,
    }

    /// The owner's avatar `away_m` from a vehicle it holds at the origin.
    fn stage(away_m: f32) -> Stage {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let vehicle = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        harness.world.entity_mut(vehicle).insert(Parkable);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos.x = away_m;
        harness.clear_sent();

        Stage { harness, scene, avatar, vehicle }
    }

    impl Stage {
        /// Where the vehicle stands after its holder's client let it fall to `y`.
        fn fall_to(&mut self, y: f32) -> f32 {
            let to = Vec3::new(0.0, y, 0.0);
            let owner = self.harness.owner;
            self.harness
                .walk(owner, self.vehicle, to, MotionState::VEHICLE_DROP);

            self.height()
        }

        fn height(&self) -> f32 {
            let world = &self.harness.world;
            world.get::<Transform>(self.vehicle).unwrap().pos.y
        }

        fn walk_to(&mut self, away_m: f32) {
            let to = Vec3::new(away_m, 0.0, 0.0);
            let owner = self.harness.owner;
            self.harness.walk(owner, self.avatar, to, MotionState::RUN);
        }

        fn wait(&mut self, time: Duration) {
            let mut clock = self.harness.world.resource_mut::<WallClock>();
            let later = clock.now().saturating_add(time);
            clock.set(later);
        }

        /// Whom the vehicle was taken from and shown to, so far.
        fn shown_again(&mut self) -> Vec<Recipient> {
            let gone = self.harness.sent::<SceneEntityDisappearNotify>();
            let shown = self.harness.sent::<SceneEntityAppearNotify>();
            let to: Vec<Recipient> = shown.into_iter().map(|(to, _)| to).collect();
            let from: Vec<Recipient> = gone.into_iter().map(|(from, _)| from).collect();
            assert_eq!(from, to);

            to
        }

        fn owner(&self) -> Recipient {
            Recipient::Player(self.harness.owner)
        }

        fn vehicle_id(&self) -> u32 {
            let world = &self.harness.world;
            world.get::<InScene>(self.vehicle).unwrap().id.raw()
        }
    }

    #[test]
    fn a_parked_vehicle_falls_for_a_player_beside_it_but_not_for_one_far_away() {
        let mut stage = stage(0.0);
        assert_eq!(stage.fall_to(-5.0), -5.0);

        stage.walk_to(FAR_OFF_M);
        assert_eq!(stage.fall_to(-20.0), -5.0);

        let vehicle = stage.vehicle;
        stage
            .harness
            .world
            .entity_mut(vehicle)
            .insert(AuthorityLocked);
        assert_eq!(stage.fall_to(-20.0), -20.0);
    }

    #[test]
    fn a_vehicle_that_fell_unseen_is_shown_as_its_player_comes_back() {
        let mut stage = stage(FAR_OFF_M);
        stage.fall_to(-20.0);
        stage.walk_to(FAR_OFF_M);
        assert_eq!(stage.shown_again(), []);

        // The vehicle came to rest, so no move of its own follows.
        stage.walk_to(COMING_BACK_M);
        assert_eq!(stage.shown_again(), [stage.owner()]);

        stage.wait(SHOW_EVERY);
        stage.walk_to(0.0);
        assert_eq!(stage.shown_again(), []);
    }

    #[test]
    fn a_vehicle_that_rests_in_its_place_from_afar_never_blinks() {
        let mut stage = stage(FAR_OFF_M);
        assert_eq!(stage.fall_to(-0.5), 0.0);

        stage.walk_to(0.0);

        assert_eq!(stage.shown_again(), []);
    }

    #[test]
    fn late_moves_count_only_once_the_client_has_the_vehicle_in_its_place() {
        let mut stage = stage(FAR_OFF_M);
        stage.fall_to(-20.0);
        stage.walk_to(0.0);

        assert_eq!(stage.fall_to(-21.0), 0.0);
        assert_eq!(stage.fall_to(-22.0), 0.0);

        assert_eq!(stage.fall_to(-0.5), -0.5);
        assert_eq!(stage.fall_to(-5.0), -5.0);
    }

    #[test]
    fn a_vehicle_that_keeps_falling_is_shown_at_most_once_a_second() {
        let mut stage = stage(FAR_OFF_M);
        stage.fall_to(-20.0);
        stage.walk_to(0.0);
        stage.fall_to(-21.0);
        stage.fall_to(-22.0);
        assert_eq!(stage.shown_again(), [stage.owner()]);

        stage.wait(SHOW_EVERY);
        stage.fall_to(-23.0);
        stage.fall_to(-24.0);
        assert_eq!(stage.shown_again(), [stage.owner()]);
    }

    #[test]
    fn a_vehicle_that_fell_out_of_the_world_is_shown_again_too() {
        let mut stage = stage(FAR_OFF_M);
        stage.harness.set_layout(SceneId(3), testing::layout());
        stage.fall_to(-5_000.0);

        stage.walk_to(0.0);

        assert_eq!(stage.shown_again(), [stage.owner()]);
        assert_eq!(stage.height(), 0.0);
    }

    #[test]
    fn a_ride_ends_the_doubt_about_where_the_vehicle_stands() {
        let mut stage = stage(FAR_OFF_M);
        let (avatar, vehicle) = (stage.avatar, stage.vehicle);
        stage.fall_to(-20.0);

        let world = &mut stage.harness.world;
        world.get_mut::<Transform>(avatar).unwrap().pos.x = 0.0;
        world.entity_mut(vehicle).insert(AuthorityLocked);
        stage.fall_to(30.0);

        stage
            .harness
            .world
            .entity_mut(vehicle)
            .remove::<AuthorityLocked>();
        assert_eq!(stage.fall_to(25.0), 25.0);
        assert_eq!(stage.shown_again(), []);
    }

    #[test]
    fn a_guest_beside_the_vehicle_never_sees_it_blink() {
        let mut stage = stage(FAR_OFF_M);
        stage.harness.add_player(GUEST);
        stage.harness.field_avatar(GUEST, stage.scene, Vec3::ZERO);
        stage.fall_to(-20.0);
        stage.harness.clear_sent();

        stage.walk_to(0.0);

        assert_eq!(stage.shown_again(), [stage.owner()]);
    }

    #[test]
    fn no_other_kind_of_move_shifts_a_parked_vehicle_from_afar() {
        let mut stage = stage(FAR_OFF_M);
        let fallen = to_vector(Vec3::new(0.0, -20.0, 0.0));
        let entity_id = stage.vehicle_id();
        let entry = CombatInvokeEntry {
            combat_data: CombatData::SyncTransform(EvtSyncTransform {
                entity_pos: Some(fallen.clone()),
                entity_id,
                ..EvtSyncTransform::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };
        let sync = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };
        stage.harness.invoke(stage.harness.owner, sync);
        assert_eq!(stage.height(), 0.0);

        let ctx = stage.harness.ctx(stage.harness.owner);
        let forced = EntityForceSyncReq {
            motion_info: Some(MotionInfo { pos: Some(fallen), ..MotionInfo::default() }),
            entity_id,
            ..EntityForceSyncReq::default()
        };
        let rsp = on_entity_force_sync(&mut stage.harness.world, &ctx, forced);
        assert_eq!((rsp.retcode, stage.height()), (Retcode::FAIL.0, 0.0));
    }
}
