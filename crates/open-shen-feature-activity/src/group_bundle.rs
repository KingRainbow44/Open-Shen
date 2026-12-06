//! Group link bundles a kind registers with 069's `group_link`, through the game seam.

use open_shen_ecs::prelude::*;
use open_shen_types::{Uid, Vec3};

use crate::ids::ActivityId;

/// Official `registerGroupBundle(bundle_id, activity_id)`; the seam runs 069's `register`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterGroupBundle {
    pub uid: Uid,
    pub bundle_id: u32,
    pub activity_id: u32,
    pub told: BundleTold,
}

impl Intent for RegisterGroupBundle {}

/// The notify official sends only when `registerGroupBundle` answers 0, so the seam sends it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BundleTold {
    #[default]
    Nobody,
    /// `VintageCampGroupBundleRegisterNotify`.
    VintageCamp,
}

/// Official `unregisterGroupBundle(bundle_id, force)`; the seam runs 069's `unregister`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnregisterGroupBundle {
    pub uid: Uid,
    pub bundle_id: u32,
    /// The groups unload at once: Vintage hunting's stop and login, the `UNLOAD_` exec.
    pub force: bool,
}

impl Intent for UnregisterGroupBundle {}

/// Official `unregisterGroupBundleByActivity`; the seam runs 069's `unregister_by_activity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnregisterActivityBundles {
    pub uid: Uid,
    pub activity_id: u32,
    pub schedule_id: u32,
    pub force: bool,
}

impl Intent for UnregisterActivityBundles {}

/// Official `updateBundleMarkShowState(bundle_id, is_show)`; the seam runs 069's `set_mark_shown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowGroupBundleMark {
    pub uid: Uid,
    pub bundle_id: u32,
    pub shown: bool,
}

impl Intent for ShowGroupBundleMark {}

/// Official `activateGroupBundle` or `deactivateGroupBundle`; the seam runs 069's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivateGroupBundle {
    pub uid: Uid,
    pub bundle_id: u32,
    pub activated: bool,
}

impl Intent for ActivateGroupBundle {}

/// 069's answers; until the seam installs them no bundle is held or finished.
#[derive(Resource, Clone, Copy)]
pub struct GroupBundleReads {
    /// A replaced schedule's bundle reads unheld until its queued settle drops it.
    pub is_registered: fn(&World, Entity, u32) -> bool,
    /// Official `isGroupBundleFinish(activity, bundle)`, false for a replaced schedule.
    pub is_finished: fn(&World, Entity, u32, u32) -> bool,
    /// Official `Player::isRelogin`: a held player taken back, its bundles still current.
    pub is_relogin: fn(&World, Entity) -> bool,
    /// Official `findBundleHintGroupPos`: where the bundle's hint group stands.
    pub hint_pos: fn(&World, u32) -> Option<Vec3>,
    /// Official `getPlayerLocation` in the player's scene; None without a world.
    pub player_pos: fn(&World, Entity) -> Option<Vec3>,
    /// Hint group variable in the main scene, loaded as `Scene::findGroup` does; None if not found.
    pub hint_group_var: fn(&mut World, Entity, u32, &str) -> Option<i64>,
    /// Official `unregisterGroupBundle(bundle, true)` run in place, unlike `UnregisterGroupBundle`.
    pub unregister_now: fn(&mut World, Entity, u32) -> bool,
}

impl Default for GroupBundleReads {
    fn default() -> Self {
        Self {
            is_registered: |_, _, _| false,
            is_finished: |_, _, _, _| false,
            is_relogin: |_, _| false,
            hint_pos: |_, _| None,
            player_pos: |_, _| None,
            hint_group_var: |_, _, _, _| None,
            unregister_now: |_, _, _| false,
        }
    }
}

pub(crate) fn reads(world: &World) -> GroupBundleReads {
    world
        .get_resource::<GroupBundleReads>()
        .copied()
        .unwrap_or_default()
}

/// Official kinds check first: a bundle held, or finished under the activity, is skipped (false).
pub(crate) fn register(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    bundle_id: u32,
) -> bool {
    register_telling(world, player, activity, bundle_id, BundleTold::Nobody)
}

/// `register`, with `told` sent once 069 takes the bundle.
pub(crate) fn register_telling(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    bundle_id: u32,
    told: BundleTold,
) -> bool {
    let reads = reads(world);
    let held = (reads.is_registered)(world, player, bundle_id);
    if held || (reads.is_finished)(world, player, activity.0, bundle_id) {
        return false;
    }

    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return false;
    };
    let register = RegisterGroupBundle {
        uid,
        bundle_id,
        activity_id: activity.0,
        told,
    };
    request(world, register);

    true
}

pub(crate) fn unregister(world: &mut World, player: Entity, bundle_id: u32) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let unregister = UnregisterGroupBundle {
        uid,
        bundle_id,
        force: false,
    };
    request(world, unregister);
}

pub(crate) fn show_mark(world: &mut World, player: Entity, bundle_id: u32, shown: bool) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let show = ShowGroupBundleMark {
        uid,
        bundle_id,
        shown,
    };
    request(world, show);
}

pub(crate) fn activate(world: &mut World, player: Entity, bundle_id: u32, activated: bool) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let activate = ActivateGroupBundle {
        uid,
        bundle_id,
        activated,
    };
    request(world, activate);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityCondStateChangeNotify;

    use super::*;
    use crate::record::CondState;
    use crate::testing::*;

    /// No row needs it; `register` asks only the reads.
    const BUNDLE: u32 = 50_490_401;

    fn register_banner(harness: &mut Harness) {
        let player = harness.player;
        register(&mut harness.world, player, ActivityId(BANNER), BUNDLE);
        harness.settle();
    }

    #[test]
    fn a_held_or_finished_bundle_is_not_registered_again() {
        let mut harness = Harness::open(BANNER);

        register_banner(&mut harness);
        register_banner(&mut harness);
        harness.finish_bundle(BANNER, BUNDLE);
        register_banner(&mut harness);

        let registered = RegisterGroupBundle {
            uid: UID,
            bundle_id: BUNDLE,
            activity_id: BANNER,
            told: BundleTold::Nobody,
        };
        assert_eq!(harness.caught().bundles, [registered]);
    }

    #[test]
    fn a_finished_bundle_meets_its_cond_through_the_refresh() {
        let mut harness = Harness::open(VINTAGE);
        let met = |harness: &Harness| harness.record(VINTAGE).conds_in(CondState::Met);
        assert!(!met(&harness).contains(&COND_CAMP_BUNDLE));

        harness.finish_bundle(VINTAGE, VINTAGE_CAMP_BUNDLES[0]);

        assert!(met(&harness).contains(&COND_CAMP_BUNDLE));
        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        let sent = notifies.iter().find(|notify| notify.activity_id == VINTAGE);
        assert!(sent.is_some_and(|notify| notify.meet_cond_list.contains(&COND_CAMP_BUNDLE)));
    }

    #[test]
    fn a_cond_resolved_through_its_group_meets_on_the_bundle_finish() {
        let mut harness = Harness::open(GROUPED_DIG);
        let met = |harness: &Harness| harness.record(GROUPED_DIG).conds_in(CondState::Met);
        assert!(!met(&harness).contains(&COND_DIG_BUNDLE));

        harness.finish_bundle(GROUPED_DIG, DIG_BUNDLE);

        assert_eq!(met(&harness), [COND_DIG_BUNDLE]);
        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        let sent = notifies
            .iter()
            .find(|notify| notify.activity_id == GROUPED_DIG);
        assert!(sent.is_some_and(|notify| notify.meet_cond_list == [COND_DIG_BUNDLE]));
    }
}
