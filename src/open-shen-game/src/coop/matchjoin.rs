//! Matched joins: the host's world told who may come and switched to multiplayer up front.

use open_shen_ecs::prelude::{Entity, PlayerIndex, Registrar, WallClock, World};
use open_shen_feature_match::join::{
    JoinHostWorld, PreApproveGuests, SetWorldMpMode, agreed_result,
};
use open_shen_feature_match::match_state::MatchState;
use open_shen_player_core::basic::prop;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_proto::game::MatchType;
use open_shen_proto::game::player_match_agreed_result_notify::Reason;
use open_shen_transport::Context;
use open_shen_transport::catalogue::game;
use open_shen_transport::proto::{MpMatchJoinReq, MpMatchJoinRsp};
use open_shen_types::{Retcode, Uid, UnixMillis};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::{debug, warn};

use super::Target;
use super::admit::{AllowedGuests, to_multi};
use super::apply::{APPLY_TIMEOUT, locate, times};
use super::judge::{InFlight, MAX_WORLD_PLAYERS, guest_can_apply};
use crate::multi::mp::enterable;
use crate::runtime::{RuntimeEnv, defer};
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

/// Official `onGuestUnitAgreedResultNotify`: the guest's apply checks, then its host is asked.
fn join_host_world(world: &mut World, intent: JoinHostWorld) {
    let JoinHostWorld {
        uid,
        host,
        match_type,
    } = intent;
    let Some(guest) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("matched {uid} left before joining {host}");
        return;
    };
    if let Err(retcode) = guest_can_apply(world, guest, host, InFlight::Ignored) {
        debug!("matched {uid} may not join {host} ({retcode:?}), stays home");
        agreed_result(world, intent, Reason::SELF_MP_UNAVAILABLE);
        return;
    }

    let req = MpMatchJoinReq {
        guest_uid: uid.0,
        host_uid: host.0,
        match_type: match_type.0,
        guest_world_level: world_level(world, guest),
        ..MpMatchJoinReq::default()
    };
    defer(world, move |cx| {
        let env = cx.env().clone();
        cx.env()
            .login
            .spawn(async move { ask_host(&env, intent, req).await });
    });
}

async fn ask_host(env: &RuntimeEnv, join: JoinHostWorld, req: MpMatchJoinReq) {
    let reason = host_answer(env, &req).await;
    let Some(world) = env.login.locator.world_of(join.uid) else {
        debug!("matched {} left before {} answered", join.uid, join.host);
        return;
    };
    if let Err(error) = world.run(move |cx| answered(cx.world, join, reason)).await {
        debug!("match join answer for {} not delivered: {error}", join.uid);
    }
}

/// Agent: official answers nothing when the host is gone; this guest hears the refusal.
async fn host_answer(env: &RuntimeEnv, req: &MpMatchJoinReq) -> Reason {
    let (guest, host) = (Uid(req.guest_uid), Uid(req.host_uid));
    let context = Context::for_player(guest);
    let Some(game) = locate(env, host, &context).await else {
        return Reason::TARGET_SCENE_CANNOT_ENTER;
    };
    let route = env.broker.route_to(&game::MP_MATCH_JOIN, game);
    let asked = env
        .broker
        .request_with_timeout(&route, req, &context, APPLY_TIMEOUT)
        .await;

    match asked {
        Ok(rsp) => Reason(rsp.reason),
        Err(error) => {
            warn!("match join of {guest} to {host} on game {game:?} failed: {error}");
            Reason::TARGET_SCENE_CANNOT_ENTER
        }
    }
}

/// Why the host refused a matched guest, in official check order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostRefusal {
    NotInOwnWorld,
    NotMatching,
    OtherMatchType,
    NotEnterable(Retcode),
    AllowancesFull,
    GuestWorldLevelLower,
}

/// On the host's game: the world holding the host answers.
pub(super) async fn serve_match_join(env: &RuntimeEnv, req: MpMatchJoinReq) -> MpMatchJoinRsp {
    let host = Uid(req.host_uid);
    let reason = match env.login.locator.world_of(host) {
        Some(world) => world
            .run(move |cx| host_answers(cx.world, &req))
            .await
            .unwrap_or_else(|error| {
                debug!("match join to {host} not answered: {error}");
                Reason::TARGET_SCENE_CANNOT_ENTER
            }),
        None => Reason::TARGET_SCENE_CANNOT_ENTER,
    };

    MpMatchJoinRsp {
        reason: reason.0,
        ..MpMatchJoinRsp::default()
    }
}

/// Official `onPlayerApplyEnterMpAfterMatchAgreedNotify`; a pass lets the guest in for `enter_ttl`.
fn host_answers(world: &mut World, req: &MpMatchJoinReq) -> Reason {
    let (guest, host) = (Uid(req.guest_uid), Uid(req.host_uid));
    if let Err(refusal) = host_refusal(world, req) {
        debug!("matched {guest} refused by {host}: {refusal:?}");
        return Reason::TARGET_SCENE_CANNOT_ENTER;
    }

    let until = world
        .resource::<WallClock>()
        .now()
        .saturating_add(times(world).enter_ttl);
    world
        .get_resource_or_init::<AllowedGuests>()
        .allow(guest, until);
    set_world_mp_mode(world, host);

    Reason::SUCC
}

/// Not checked: the match server id (one multi) and the data version (official config, off).
fn host_refusal(world: &World, req: &MpMatchJoinReq) -> Result<(), HostRefusal> {
    let host = Uid(req.host_uid);
    let owner = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(host);
    let Some(player) = player.filter(|_| owner == host) else {
        return Err(HostRefusal::NotInOwnWorld);
    };
    let target = world.get::<MatchState>(player).and_then(MatchState::target);
    let Some(target) = target else {
        return Err(HostRefusal::NotMatching);
    };
    if target.match_type() != MatchType(req.match_type) {
        return Err(HostRefusal::OtherMatchType);
    }
    enterable(world, player).map_err(HostRefusal::NotEnterable)?;

    let now = world.resource::<WallClock>().now();
    let players = world.resource::<PlayerIndex>().len();
    let allowed = world
        .get_resource::<AllowedGuests>()
        .map_or(0, |allowed| allowed.reserved(now));
    if players + allowed >= MAX_WORLD_PLAYERS {
        return Err(HostRefusal::AllowancesFull);
    }
    if world_level(world, player) > req.guest_world_level {
        return Err(HostRefusal::GuestWorldLevelLower);
    }

    Ok(())
}

/// The host's answer on the guest's world, rechecked as an agreed apply is; a success moves it.
fn answered(world: &mut World, join: JoinHostWorld, mut reason: Reason) {
    let JoinHostWorld { uid, host, .. } = join;
    let Some(guest) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("matched {uid} left before {host} answered");
        return;
    };
    if reason == Reason::SUCC
        && let Err(retcode) = guest_can_apply(world, guest, host, InFlight::Ignored)
    {
        debug!("matched {uid} may no longer join {host} ({retcode:?}), stays home");
        reason = Reason::SELF_MP_UNAVAILABLE;
    }

    agreed_result(world, join, reason);
    if reason == Reason::SUCC {
        let to_host = LeaveReason::Transfer(Target::Player(host));
        defer(world, move |cx| leave_world(cx, uid, to_host));
    }
}

fn world_level(world: &World, player: Entity) -> u32 {
    u32::try_from(prop(world, player, PlayerProp::WorldLevel)).unwrap_or_default()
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
    use std::time::Duration;

    use open_shen_ecs::prelude::{Recipient, Registry, SignalQueue};
    use open_shen_feature_match::match_state::{MatchState, MatchTarget};
    use open_shen_player_core::basic::set_prop;
    use open_shen_proto::game::player_match_agreed_result_notify::Reason;
    use open_shen_proto::game::{MatchType, MpSettingType};
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_types::DungeonId;
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::enter::{Entering, TransferReason};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::{WorldMode, WorldState};

    use super::*;
    use crate::coop::admit::{arrived, big, entered, host_admits};
    use crate::coop::testing::{self, Coop, GUEST, HOST, NOW, THERE};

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
    fn a_matched_guest_free_to_leave_asks_its_host_before_any_answer() {
        let (_, mut world, _) = host_world();
        testing::sent(&mut world);

        join_host_world(&mut world, matched_join());

        assert_eq!(agreed_results(&mut world), []);
    }

    #[test]
    fn the_hosts_success_reaches_the_guest_before_its_move() {
        let (_, mut world, _) = host_world();
        testing::sent(&mut world);

        answered(&mut world, matched_join(), Reason::SUCC);

        let to = Recipient::Player(HOST);
        assert_eq!(agreed_results(&mut world), [(to, Reason::SUCC, GUEST.0)]);
    }

    #[test]
    fn the_hosts_refusal_reaches_the_guest_who_stays() {
        let (_, mut world, _) = host_world();
        testing::sent(&mut world);

        answered(
            &mut world,
            matched_join(),
            Reason::TARGET_SCENE_CANNOT_ENTER,
        );

        let to = Recipient::Player(HOST);
        let refused = (to, Reason::TARGET_SCENE_CANNOT_ENTER, GUEST.0);
        assert_eq!(agreed_results(&mut world), [refused]);
    }

    #[test]
    fn a_success_for_a_guest_that_may_no_longer_leave_becomes_mp_unavailable() {
        let (_, mut world, _) = host_world();
        open_shen_world_scene::world::set_mode(&mut world, WorldMode::Multi);
        testing::sent(&mut world);

        answered(&mut world, matched_join(), Reason::SUCC);

        let to = Recipient::Player(HOST);
        let unavailable = (to, Reason::SELF_MP_UNAVAILABLE, GUEST.0);
        assert_eq!(agreed_results(&mut world), [unavailable]);
    }

    /// `GUEST` at world level 0 asking `HOST`, who hosts a domain match.
    fn ask() -> MpMatchJoinReq {
        MpMatchJoinReq {
            guest_uid: GUEST.0,
            host_uid: HOST.0,
            match_type: MatchType::DUNGEON.0,
            ..MpMatchJoinReq::default()
        }
    }

    fn hosting(world: &mut World, host: Entity) {
        let hosting = MatchState::Hosting {
            target: MatchTarget::Dungeon(DungeonId(1)),
            begin: NOW,
            estimate: Duration::ZERO,
            guests: [GUEST].into(),
        };
        world.entity_mut(host).insert(hosting);
    }

    fn hosting_world() -> (Arc<Registry>, World, Entity) {
        let (registry, mut world, host) = host_world();
        hosting(&mut world, host);
        (registry, world, host)
    }

    #[test]
    fn a_matching_host_lets_the_guest_in_and_turns_multiplayer() {
        let (_, mut world, _) = hosting_world();

        assert_eq!(host_answers(&mut world, &ask()), Reason::SUCC);

        assert!(host_admits(&mut world, GUEST).is_ok());
        assert_eq!(mode(&world), WorldMode::Multi);
    }

    #[test]
    fn a_host_outside_its_own_world_refuses_a_matched_guest() {
        let (registry, mut world, _) = hosting_world();
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        hosting(&mut world, guest);
        let req = MpMatchJoinReq {
            guest_uid: 30002,
            host_uid: GUEST.0,
            ..ask()
        };
        assert_eq!(host_refusal(&world, &req), Err(HostRefusal::NotInOwnWorld));
        let absent = MpMatchJoinReq {
            host_uid: 40001,
            ..ask()
        };
        assert_eq!(
            host_refusal(&world, &absent),
            Err(HostRefusal::NotInOwnWorld)
        );
    }

    #[test]
    fn a_host_not_matching_or_matching_another_type_refuses() {
        let (_, mut world, host) = host_world();
        assert_eq!(host_refusal(&world, &ask()), Err(HostRefusal::NotMatching));

        hosting(&mut world, host);
        let general = MpMatchJoinReq {
            match_type: MatchType::GENERAL.0,
            ..ask()
        };
        assert_eq!(
            host_refusal(&world, &general),
            Err(HostRefusal::OtherMatchType)
        );
        assert_eq!(host_refusal(&world, &ask()), Ok(()));
    }

    #[test]
    fn a_host_whose_world_cannot_be_entered_refuses() {
        let (_, mut world, host) = hosting_world();
        testing::into_dungeon(&mut world, host, DungeonKind::Fight);
        let refusal = HostRefusal::NotEnterable(Retcode::MP_PLAYER_IN_DUNGEON);
        assert_eq!(host_refusal(&world, &ask()), Err(refusal));
    }

    #[test]
    fn a_host_whose_allowances_fill_the_free_slots_refuses() {
        let (_, mut world, _) = hosting_world();
        pre_approve(&mut world, HOST, &[Uid(30002), Uid(30003)], UNTIL).unwrap();
        assert_eq!(host_refusal(&world, &ask()), Ok(()));

        pre_approve(&mut world, HOST, &[Uid(30004)], UNTIL).unwrap();
        assert_eq!(
            host_refusal(&world, &ask()),
            Err(HostRefusal::AllowancesFull)
        );
    }

    #[test]
    fn a_host_above_the_guests_world_level_refuses() {
        let (_, mut world, host) = hosting_world();
        set_prop(&mut world, host, PlayerProp::WorldLevel, 3);
        let level = |guest_world_level| MpMatchJoinReq {
            guest_world_level,
            ..ask()
        };
        assert_eq!(
            host_refusal(&world, &level(2)),
            Err(HostRefusal::GuestWorldLevelLower)
        );
        assert_eq!(host_refusal(&world, &level(3)), Ok(()));
    }

    #[test]
    fn a_refused_matched_guest_gets_no_allowance() {
        let (_, mut world, _) = host_world();

        let reason = host_answers(&mut world, &ask());

        assert_eq!(reason, Reason::TARGET_SCENE_CANNOT_ENTER);
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
        assert_eq!(mode(&world), WorldMode::Single);
    }

    fn join(host: Uid) -> JoinHostWorld {
        JoinHostWorld {
            uid: GUEST,
            host,
            match_type: MatchType::DUNGEON,
        }
    }

    /// Pushes `GUEST`'s join of `host`, then its agreed result's reason.
    async fn matched(coop: &mut Coop, host: Uid) -> Reason {
        coop.on(GUEST, move |world| {
            world.resource_mut::<SignalQueue>().intent(join(host));
        })
        .await;
        let kind = MessageKind::PlayerMatchAgreedResultNotify;
        let Packet::PlayerMatchAgreedResultNotify(notify) = coop.next(8, kind).await else {
            unreachable!("next stops at the kind");
        };
        assert_eq!(notify.target_uid, host.0);
        notify.reason
    }

    async fn host_hosts(coop: &Coop) {
        coop.on(HOST, |world| {
            let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
            hosting(world, host);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_matched_guest_on_another_game_joins_once_its_host_agrees() {
        let mut coop = Coop::apart().await;
        coop.born(THERE + 7, HOST).await;
        coop.born(8, GUEST).await;
        coop.mp_setting(HOST, MpSettingType::ENTER_AFTER_APPLY)
            .await;
        host_hosts(&coop).await;

        assert_eq!(matched(&mut coop, HOST).await, Reason::SUCC);

        let (target, blob, version) = coop.transferred(8, GUEST).await;
        let packets = coop.arrive(THERE + 8, GUEST, target, (blob, version)).await;
        let login = packets.iter().find_map(|packet| match packet {
            Packet::PlayerLoginRsp(rsp) => Some((rsp.retcode, rsp.target_uid)),
            _ => None,
        });
        assert_eq!(login, Some((Retcode::SUCC.0, HOST.0)));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_matched_guest_whose_host_is_not_matching_stays_home() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;

        let reason = matched(&mut coop, HOST).await;

        assert_eq!(reason, Reason::TARGET_SCENE_CANNOT_ENTER);
        assert_eq!(coop.harness.world(GUEST.0).key(), big(GUEST));
        coop.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_matched_guest_whose_host_is_offline_stays_home() {
        let mut coop = Coop::pair(MpSettingType::ENTER_AFTER_APPLY).await;
        coop.pending.lock().unwrap().insert(HOST.0);

        let reason = matched(&mut coop, HOST).await;

        assert_eq!(reason, Reason::TARGET_SCENE_CANNOT_ENTER);
        assert_eq!(coop.harness.world(GUEST.0).key(), big(GUEST));
        coop.shutdown().await;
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
