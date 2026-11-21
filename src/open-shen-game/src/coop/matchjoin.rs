//! Matched joins: the host's world told who may come and switched to multiplayer up front.

use open_shen_ecs::prelude::{PlayerIndex, Registrar, WallClock, World};
use open_shen_feature_match::join::{
    JoinHostWorld, PreApproveGuests, SetWorldMpMode, agreed_result,
};
use open_shen_proto::game::player_match_agreed_result_notify::Reason;
use open_shen_types::{Retcode, Uid, UnixMillis};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::{debug, warn};

use super::Target;
use super::admit::{AllowedGuests, to_multi};
use super::judge::{InFlight, MAX_WORLD_PLAYERS, guest_can_apply};
use crate::runtime::defer;
use crate::save::{LeaveReason, leave_world};

/// The executors of 071's match join intents.
pub(super) fn register(r: &mut Registrar) {
    r.on_intent(|world, SetWorldMpMode { host }| set_world_mp_mode(world, host));
    r.on_intent(pre_approve_guests);
    r.on_intent(join_host_world);
}

fn pre_approve_guests(world: &mut World, intent: PreApproveGuests) {
    let PreApproveGuests {
        host,
        guests,
        until,
    } = intent;
    if let Err(retcode) = pre_approve(world, host, &guests, until) {
        warn!("matched guests {guests:?} not pre-approved for {host}: {retcode:?}");
    }
}

/// On the guest's world: the apply checks without the in-flight one, the answer, then the move.
fn join_host_world(world: &mut World, intent: JoinHostWorld) {
    let JoinHostWorld { uid, host, .. } = intent;
    let Some(guest) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("matched {uid} left before joining {host}");
        return;
    };
    if let Err(retcode) = guest_can_apply(world, guest, host, InFlight::Ignored) {
        debug!("matched {uid} may not join {host} ({retcode:?}), stays home");
        agreed_result(world, intent, Reason::SELF_MP_UNAVAILABLE);
        return;
    }

    agreed_result(world, intent, Reason::SUCC);
    let join = LeaveReason::Transfer(Target::Player(host));
    defer(world, move |cx| leave_world(cx, uid, join));
}

/// An `AllowedGuests` entry per guest until `until`; refused when the world cannot fit them.
pub fn pre_approve(
    world: &mut World,
    host: Uid,
    guests: &[Uid],
    until: UnixMillis,
) -> Result<(), Retcode> {
    if world.resource::<WorldState>().owner != host {
        return Err(Retcode::MP_OWNER_NOT_ENTER);
    }
    let now = world.resource::<WallClock>().now();
    let players = world.resource::<PlayerIndex>().len();
    let reserved = world
        .get_resource::<AllowedGuests>()
        .map_or(0, |allowed| allowed.reserved(now));
    if players + reserved + guests.len() > MAX_WORLD_PLAYERS {
        return Err(Retcode::MP_ALLOW_ENTER_PLAYER_FULL);
    }

    let mut allowed = world.get_resource_or_init::<AllowedGuests>();
    for guest in guests {
        allowed.allow(*guest, until);
    }
    Ok(())
}

/// Official `onHostUnitMatchSucc`: a single world of its host turns multiplayer, the host jumps.
pub fn set_world_mp_mode(world: &mut World, host: Uid) {
    let state = world.resource::<WorldState>();
    let present = world.resource::<PlayerIndex>().get(host).is_some();
    if state.owner != host || !present {
        warn!("{host} matched while not in its own world, the world stays as it is");
        return;
    }
    if state.mode == WorldMode::Single {
        to_multi(world, host);
        crate::seam::refresh_facts(world);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{Entity, Recipient, Registry};
    use open_shen_proto::Packet;
    use open_shen_proto::game::MatchType;
    use open_shen_proto::game::player_match_agreed_result_notify::Reason;
    use open_shen_world_scene::enter::{Entering, TransferReason};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::{WorldMode, WorldState};

    use super::*;
    use crate::coop::admit::{arrived, entered, host_admits};
    use crate::coop::testing::{self, GUEST, HOST, NOW};

    const UNTIL: UnixMillis = UnixMillis(NOW.0 + 360_000);

    /// `HOST` matched into `GUEST`'s world, run on `HOST`'s own world.
    fn matched_join() -> JoinHostWorld {
        JoinHostWorld {
            uid: HOST,
            host: GUEST,
            match_type: MatchType::DUNGEON,
        }
    }

    fn host_world() -> (Arc<Registry>, World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        (registry, world, host)
    }

    fn mode(world: &World) -> WorldMode {
        world.resource::<WorldState>().mode
    }

    #[test]
    fn pre_approved_guests_are_admitted_without_an_apply() {
        let (_, mut world, _) = host_world();
        pre_approve(&mut world, HOST, &[GUEST, Uid(30002)], UNTIL).unwrap();
        assert!(host_admits(&mut world, GUEST).is_ok());
        assert!(host_admits(&mut world, Uid(30002)).is_ok());
    }

    #[test]
    fn pre_approval_past_the_free_slots_is_refused() {
        let (_, mut world, _) = host_world();
        let guests = [GUEST, Uid(30002), Uid(30003), Uid(30004)];
        assert_eq!(
            pre_approve(&mut world, HOST, &guests, UNTIL),
            Err(Retcode::MP_ALLOW_ENTER_PLAYER_FULL)
        );
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
        assert_eq!(pre_approve(&mut world, HOST, &guests[..3], UNTIL), Ok(()));
        assert_eq!(
            pre_approve(&mut world, Uid(40001), &[Uid(30005)], UNTIL),
            Err(Retcode::MP_OWNER_NOT_ENTER)
        );
    }

    #[test]
    fn a_pre_approval_lasts_until_its_until() {
        let (_, mut world, _) = host_world();
        pre_approve(&mut world, HOST, &[GUEST, Uid(30002)], UNTIL).unwrap();
        world.insert_resource(open_shen_ecs::prelude::WallClock::new(UnixMillis(
            UNTIL.0 - 1,
        )));
        assert!(host_admits(&mut world, GUEST).is_ok());
        world.insert_resource(open_shen_ecs::prelude::WallClock::new(UNTIL));
        assert_eq!(
            host_admits(&mut world, Uid(30002)),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
    }

    fn agreed_results(world: &mut World) -> Vec<(Recipient, Reason, u32)> {
        testing::sent(world)
            .into_iter()
            .filter_map(|(to, packet)| match packet {
                Packet::PlayerMatchAgreedResultNotify(notify) => {
                    Some((to, notify.reason, notify.target_uid))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_matched_guest_free_to_leave_is_told_its_join_succeeded() {
        let (_, mut world, _) = host_world();
        testing::sent(&mut world);

        join_host_world(&mut world, matched_join());

        let to = Recipient::Player(HOST);
        assert_eq!(agreed_results(&mut world), [(to, Reason::SUCC, GUEST.0)]);
    }

    #[test]
    fn a_matched_guest_that_may_not_leave_is_told_its_mp_is_unavailable() {
        let (_, mut world, _) = host_world();
        open_shen_world_scene::world::set_mode(&mut world, WorldMode::Multi);
        testing::sent(&mut world);

        join_host_world(&mut world, matched_join());

        let to = Recipient::Player(HOST);
        let unavailable = (to, Reason::SELF_MP_UNAVAILABLE, GUEST.0);
        assert_eq!(agreed_results(&mut world), [unavailable]);
    }

    #[test]
    fn set_world_mp_mode_switches_a_single_world_and_jumps_the_host_in_place() {
        let (_, mut world, _) = host_world();
        set_world_mp_mode(&mut world, HOST);
        assert_eq!(mode(&world), WorldMode::Multi);
        assert_eq!(
            testing::host_entering(&world),
            Some(TransferReason::HostFromSingleToMp)
        );
    }

    #[test]
    fn set_world_mp_mode_tells_the_whole_world_the_mode() {
        let (_, mut world, _) = host_world();
        testing::sent(&mut world);

        set_world_mp_mode(&mut world, HOST);

        let sent = testing::sent(&mut world);
        let everyone = open_shen_ecs::prelude::Recipient::World { except: None };
        assert_eq!(testing::mp_flags(&sent), [(everyone, Some(1))]);
    }

    #[test]
    fn set_world_mp_mode_leaves_a_multiplayer_world_alone() {
        let (_, mut world, _) = host_world();
        open_shen_world_scene::world::set_mode(&mut world, WorldMode::Multi);
        set_world_mp_mode(&mut world, HOST);
        assert_eq!(testing::host_entering(&world), None);
    }

    #[test]
    fn set_world_mp_mode_outside_the_own_world_does_nothing() {
        let (registry, mut world, _) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        set_world_mp_mode(&mut world, GUEST);
        assert_eq!(mode(&world), WorldMode::Single);
        let registry = testing::registry();
        let mut empty = testing::world(&registry, HOST);
        set_world_mp_mode(&mut empty, HOST);
        assert_eq!(mode(&empty), WorldMode::Single);
    }

    #[test]
    fn a_guest_after_set_world_mp_mode_does_not_jump_the_host_again() {
        let (registry, mut world, host) = host_world();
        set_world_mp_mode(&mut world, HOST);
        world.entity_mut(host).remove::<Entering>();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        arrived(&mut world, GUEST);
        entered(&mut world, guest);
        assert_eq!(mode(&world), WorldMode::Multi);
        assert_eq!(testing::host_entering(&world), None);
    }
}
