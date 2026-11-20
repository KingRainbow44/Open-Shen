//! Admission: which world and role a login with a transfer target enters, and the arrival there.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::{
    Entity, PlayerCard, PlayerIndex, PlayerUid, Recipient, Resource, WallClock, World, WorldKind,
    WorldRole, emit, send,
};
use open_shen_proto::game::PlayerPreEnterMpNotify;
use open_shen_proto::game::player_pre_enter_mp_notify::State;
use open_shen_types::{Retcode, Uid, UnixMillis};
use open_shen_world_scene::enter::{
    Arrival, Destination, Entering, ScenePresence, TransferDest, TransferReason, jump_in_place,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::location::{PlayerLocation, SavedPresence};
use open_shen_world_scene::world::{
    WorldMode, WorldState, notify_mp_mode, notify_world_players, set_mode,
};
use tracing::{debug, warn};

use super::chat::{Hint, hint};
use super::judge::{MAX_WORLD_PLAYERS, host_takes_guests};
use super::{CoopTimes, PlayerJoinedWorld, Target};
use crate::runtime::{RuntimeEnv, WorldHandle, WorldKey, defer};

/// Official `setEnterAllowPlayerUid`, plus the arrivals `host_admits` let in.
#[derive(Resource, Debug, Default)]
pub struct AllowedGuests {
    allowed: BTreeMap<Uid, UnixMillis>,
    arriving: BTreeMap<Uid, UnixMillis>,
}

impl AllowedGuests {
    /// Valid while `now` is before `until`, as official `timestamp + 60 > now`.
    pub fn allow(&mut self, uid: Uid, until: UnixMillis) {
        self.allowed.insert(uid, until);
    }

    /// Valid allowances plus arrivals not in yet.
    pub fn reserved(&self, now: UnixMillis) -> usize {
        let allowed = self.allowed.values().filter(|until| now < **until).count();
        allowed + self.arriving(now)
    }

    pub fn arriving(&self, now: UnixMillis) -> usize {
        self.arriving.values().filter(|until| now < **until).count()
    }

    /// Turns `uid`'s valid allowance into an arrival until `until`; false without one.
    pub fn reserve(&mut self, uid: Uid, now: UnixMillis, until: UnixMillis) -> bool {
        self.allowed.retain(|_, allowed| now < *allowed);
        if self.allowed.remove(&uid).is_none() {
            return false;
        }
        self.arriving.insert(uid, until);
        true
    }

    fn has_allowance(&self, uid: Uid, now: UnixMillis) -> bool {
        self.allowed.get(&uid).is_some_and(|until| now < *until)
    }
}

pub(crate) enum Admission {
    /// `arrival` is what the login hands to world-scene's `begin_arrival`.
    Join {
        world: WorldHandle,
        role: WorldRole,
        arrival: Arrival,
    },
    /// The player's own world; the login sends `JoinPlayerFailNotify` with `retcode`.
    Fallback {
        world: WorldHandle,
        retcode: Retcode,
    },
}

/// The match, home and cross-world moves that raise the other variants are not built yet.
#[cfg_attr(not(test), expect(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoopReason {
    Apply,
    MatchJoin,
    Back,
    Kicked,
    HostLeft,
    EnterHome,
    CrossWorld,
}

/// Picks the world for a login with a transfer target; the own world is started on a fallback.
pub(crate) async fn admit(env: &RuntimeEnv, uid: Uid, target: Target) -> Admission {
    let own = || env.directory.get_or_start(big(uid), env);
    let fallback = |retcode| Admission::Fallback {
        world: own(),
        retcode,
    };
    let host = match target {
        Target::Player(host) if host == uid => {
            let arrival = Arrival {
                dest: TransferDest::Resume,
                reason: coop_reason(CoopReason::Back, false, None),
            };
            return Admission::Join {
                world: own(),
                role: WorldRole::Owner,
                arrival,
            };
        }
        Target::Player(host) => host,
        Target::Home(owner) => {
            warn!("{uid} was sent to the home of {owner}, which this game does not host");
            return fallback(Retcode::FAIL);
        }
    };

    let Some(world) = env.directory.get(big(host)) else {
        return fallback(Retcode::MP_OWNER_NOT_ENTER);
    };
    match world.run(move |cx| host_admits(cx.world, uid)).await {
        Ok(Ok(arrival)) => Admission::Join {
            world,
            role: WorldRole::Guest,
            arrival,
        },
        Ok(Err(retcode)) => fallback(retcode),
        Err(error) => {
            debug!("{uid} could not reach the world of {host}: {error}");
            fallback(Retcode::MP_OWNER_NOT_ENTER)
        }
    }
}

/// On the host's world: consumes the guest's allowance and holds its slot in one step.
pub(crate) fn host_admits(world: &mut World, guest: Uid) -> Result<Arrival, Retcode> {
    let now = world.resource::<WallClock>().now();
    let host = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(host);
    let presence = player.and_then(|player| world.get::<ScenePresence>(player).copied());
    let (Some(player), Some(presence)) = (player, presence) else {
        return Err(Retcode::MP_OWNER_NOT_ENTER);
    };
    host_takes_guests(world, player)?;
    let allowed = world.get_resource_or_init::<AllowedGuests>();
    if !allowed.has_allowance(guest, now) {
        return Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER);
    }
    let players = world.resource::<PlayerIndex>().len();
    if players + world.resource::<AllowedGuests>().arriving(now) >= MAX_WORLD_PLAYERS {
        return Err(Retcode::MP_WORLD_IS_FULL);
    }

    let ttl = world
        .get_resource::<CoopTimes>()
        .copied()
        .unwrap_or_default();
    let until = now.saturating_add(ttl.enter_ttl);
    world
        .resource_mut::<AllowedGuests>()
        .reserve(guest, now, until);

    Ok(Arrival {
        dest: join_dest(world, player, presence),
        reason: coop_reason(CoopReason::Apply, false, None),
    })
}

/// A guest's relogin re-enters its unfinished entry, where it stands, else the host's join.
pub(crate) fn rejoin(world: &mut World, player: Entity) -> Option<Arrival> {
    let owner = world.get_resource::<WorldState>()?.owner;
    if world.get::<PlayerUid>(player)?.0 == owner {
        return None;
    }
    if let Some(entering) = world.get::<Entering>(player).copied() {
        // `begin_arrival` refuses a player mid-entry, so the relogin's arrival replaces it.
        world.entity_mut(player).remove::<Entering>();
        return Some(Arrival {
            dest: dest_of(entering.dest),
            reason: entering.reason,
        });
    }
    if let Some(presence) = world.get::<ScenePresence>(player).copied() {
        let location = world.get::<PlayerLocation>(player).copied();
        let location = location.unwrap_or_default();
        let dest = TransferDest::Pos {
            scene_id: presence.scene_id,
            pos: location.last_valid_pos,
            rot: Some(location.last_valid_rot),
        };
        return Some(Arrival {
            dest,
            reason: TransferReason::Login,
        });
    }

    let host = world.resource::<PlayerIndex>().get(owner)?;
    let presence = world.get::<ScenePresence>(host).copied()?;

    Some(Arrival {
        dest: join_dest(world, host, presence),
        reason: coop_reason(CoopReason::Apply, false, None),
    })
}

fn dest_of(dest: Destination) -> TransferDest {
    match dest.dungeon {
        Some(dungeon_id) => TransferDest::Dungeon {
            scene_id: dest.scene_id,
            dungeon_id,
            at: Some((dest.pos, dest.rot)),
        },
        None => TransferDest::Pos {
            scene_id: dest.scene_id,
            pos: dest.pos,
            rot: Some(dest.rot),
        },
    }
}

/// Official `joinPlayerScene`: a host in a dungeon is joined in the big world it came from.
fn join_dest(world: &World, host: Entity, presence: ScenePresence) -> TransferDest {
    if presence.kind == SceneKind::Dungeon {
        let saved = world
            .get::<SavedPresence>(host)
            .copied()
            .unwrap_or_default();
        let main_scene = world.resource::<WorldState>().main_scene;
        if let Some(scene_id) = saved.prev_scene.or(main_scene) {
            return TransferDest::Pos {
                scene_id,
                pos: saved.prev_pos,
                rot: Some(saved.prev_rot),
            };
        }
    }

    let location = world.get::<PlayerLocation>(host).copied();
    let location = location.unwrap_or_default();

    TransferDest::Pos {
        scene_id: presence.scene_id,
        pos: location.pos,
        rot: Some(location.rot),
    }
}

/// The enter reason of a co-op move; `started` is what a cross-world move began with.
pub(crate) fn coop_reason(
    reason: CoopReason,
    from_home: bool,
    started: Option<TransferReason>,
) -> TransferReason {
    match reason {
        CoopReason::EnterHome => TransferReason::EnterHome,
        _ if from_home => TransferReason::ExitHome,
        CoopReason::Apply | CoopReason::MatchJoin => TransferReason::TeamJoin,
        CoopReason::Back | CoopReason::Kicked | CoopReason::HostLeft => TransferReason::TeamBack,
        CoopReason::CrossWorld => started.unwrap_or(TransferReason::TransPoint),
    }
}

/// A guest entered: its slot is filled, and the first one turns the world multiplayer.
pub(crate) fn arrived(world: &mut World, guest: Uid) {
    if let Some(mut allowed) = world.get_resource_mut::<AllowedGuests>() {
        allowed.arriving.remove(&guest);
    }

    // Not to the guest: it is not attached yet, and its own burst carries the same facts.
    let others = Recipient::World {
        except: Some(guest),
    };
    let pre_enter = pre_enter(world, guest);
    send(world, others.clone(), pre_enter);
    notify_world_players(world, others.clone());

    let entered = hint(world, guest, Hint::EnterWorld);
    send(world, others, entered.clone());
    // Official tells the guest too; deferred, it lands after the guest's `PlayerLoginRsp`.
    defer(world, move |cx| {
        send(cx.world, Recipient::Player(guest), entered)
    });

    let host = world.resource::<WorldState>().owner;
    if world.resource::<WorldState>().mode == WorldMode::Single {
        to_multi(world, host, Some(guest));
    }

    emit(world, PlayerJoinedWorld { host, uid: guest });
}

/// Official `playerPreEnter`'s START notify; no `TIMEOUT`, admission and entry share a login.
fn pre_enter(world: &World, guest: Uid) -> PlayerPreEnterMpNotify {
    let nickname = world
        .resource::<PlayerIndex>()
        .get(guest)
        .and_then(|player| world.get::<PlayerCard>(player))
        .map(|card| card.0.nickname.clone())
        .unwrap_or_default();
    PlayerPreEnterMpNotify {
        uid: guest.0,
        nickname,
        state: State::START,
        ..PlayerPreEnterMpNotify::default()
    }
}

/// Official `setIsInMpMode` then `jumpInplace` (skipped mid-entry); `arriving` isn't told.
pub(crate) fn to_multi(world: &mut World, host: Uid, arriving: Option<Uid>) {
    set_mode(world, WorldMode::Multi);
    notify_mp_mode(world, Recipient::World { except: arriving });
    let Some(player) = world.resource::<PlayerIndex>().get(host) else {
        return;
    };
    if let Err(retcode) = jump_in_place(world, player) {
        warn!("{host} could not jump in place for multiplayer: {retcode:?}");
    }
}

pub(crate) fn big(owner: Uid) -> WorldKey {
    WorldKey {
        kind: WorldKind::Big,
        owner,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{Entity, Registry};
    use open_shen_proto::game::{MpSettingType, PlayerApplyEnterMpReq};
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_types::{SceneId, Vec3};
    use open_shen_world_scene::enter::{LeavingWorld, set_return_location};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST, NOW};

    fn host_world() -> (Arc<Registry>, World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        (registry, world, host)
    }

    fn allow(world: &mut World, uid: Uid, until_ms: u64) {
        world
            .get_resource_or_init::<AllowedGuests>()
            .allow(uid, UnixMillis(until_ms));
    }

    fn advance(world: &mut World, by_ms: u64) {
        let now = world.resource::<WallClock>().now();
        world.insert_resource(WallClock::new(UnixMillis(now.0 + by_ms)));
    }

    #[test]
    fn coop_reason_maps_joins_to_team_join_and_returns_to_team_back() {
        use CoopReason::*;
        for reason in [Apply, MatchJoin] {
            assert_eq!(coop_reason(reason, false, None), TransferReason::TeamJoin);
        }
        for reason in [Back, Kicked, HostLeft] {
            assert_eq!(coop_reason(reason, false, None), TransferReason::TeamBack);
        }
        let started = Some(TransferReason::Lua);
        assert_eq!(coop_reason(CrossWorld, false, started), TransferReason::Lua);
        assert_eq!(
            coop_reason(CrossWorld, false, None),
            TransferReason::TransPoint
        );
    }

    #[test]
    fn coop_reason_uses_enter_home_and_exit_home_for_homes() {
        use CoopReason::*;
        assert_eq!(
            coop_reason(EnterHome, false, None),
            TransferReason::EnterHome
        );
        for reason in [Back, Kicked, CrossWorld] {
            let started = Some(TransferReason::TransPoint);
            assert_eq!(coop_reason(reason, true, started), TransferReason::ExitHome);
        }
    }

    #[test]
    fn a_host_target_arrives_at_the_hosts_position() {
        let (_, mut world, host) = host_world();
        let mut location = world.get_mut::<PlayerLocation>(host).unwrap();
        location.pos = Vec3::new(1.0, 2.0, 3.0);
        location.rot = Vec3::new(0.0, 90.0, 0.0);
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        let dest = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Some(Vec3::new(0.0, 90.0, 0.0)),
        };
        assert_eq!(arrival.dest, dest);
        assert_eq!(arrival.reason, TransferReason::TeamJoin);
    }

    #[test]
    fn a_host_leaving_or_alone_in_a_dungeon_fails_the_join() {
        let (_, mut world, host) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::Dungeon;
        let in_dungeon = host_admits(&mut world, GUEST);
        assert_eq!(in_dungeon, Err(Retcode::MP_PLAYER_IN_DUNGEON));
        world.get_mut::<ScenePresence>(host).unwrap().kind = SceneKind::BigWorld;
        world.entity_mut(host).insert(LeavingWorld);
        let leaving = host_admits(&mut world, GUEST);
        assert_eq!(leaving, Err(Retcode::MP_TARGET_ENTERING_OTHER));
        world.entity_mut(host).remove::<LeavingWorld>();
        assert!(host_admits(&mut world, GUEST).is_ok());
    }

    #[test]
    fn a_host_in_a_dungeon_with_guests_is_joined_where_it_left_the_big_world() {
        let (_, mut world, host) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        let (pos, rot) = (Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.0, 45.0, 0.0));
        set_return_location(&mut world, host, SceneId(3), pos, rot);
        let mut presence = world.get_mut::<ScenePresence>(host).unwrap();
        (presence.scene_id, presence.kind) = (SceneId(1001), SceneKind::Dungeon);
        allow(&mut world, GUEST, NOW.0 + 60_000);
        let arrival = host_admits(&mut world, GUEST).unwrap();
        let dest = TransferDest::Pos {
            scene_id: SceneId(3),
            pos,
            rot: Some(rot),
        };
        assert_eq!(arrival.dest, dest);
    }

    #[test]
    fn an_allowed_guest_is_admitted_once() {
        let (_, mut world, _) = host_world();
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
        allow(&mut world, GUEST, NOW.0 + 60_000);
        assert!(host_admits(&mut world, GUEST).is_ok());
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
    }

    #[test]
    fn the_allowance_is_valid_for_sixty_seconds() {
        let (_, mut world, _) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        advance(&mut world, 59_999);
        assert!(host_admits(&mut world, GUEST).is_ok());
    }

    #[test]
    fn the_allowance_expires_after_the_enter_ttl() {
        let (_, mut world, _) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        advance(&mut world, 60_000);
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_PLAYER_NOT_ALLOW_ENTER)
        );
    }

    #[test]
    fn two_guests_for_the_last_slot_admit_only_one() {
        let (registry, mut world, _) = host_world();
        for uid in [30002, 30003] {
            testing::player(&mut world, &registry, Uid(uid), SceneKind::BigWorld);
        }
        allow(&mut world, GUEST, NOW.0 + 60_000);
        allow(&mut world, Uid(30004), NOW.0 + 60_000);
        assert!(host_admits(&mut world, GUEST).is_ok());
        assert_eq!(
            host_admits(&mut world, Uid(30004)),
            Err(Retcode::MP_WORLD_IS_FULL)
        );
    }

    #[test]
    fn an_arrival_that_never_comes_frees_its_slot_after_the_enter_ttl() {
        let mut allowed = AllowedGuests::default();
        allowed.allow(GUEST, UnixMillis(NOW.0 + 60_000));
        assert!(allowed.reserve(GUEST, NOW, UnixMillis(NOW.0 + 60_000)));
        assert_eq!(allowed.arriving(NOW), 1);
        assert_eq!(allowed.reserved(NOW), 1);
        assert_eq!(allowed.arriving(UnixMillis(NOW.0 + 60_000)), 0);
    }

    #[test]
    fn a_missing_host_is_owner_not_enter() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        allow(&mut world, GUEST, NOW.0 + 60_000);
        assert_eq!(
            host_admits(&mut world, GUEST),
            Err(Retcode::MP_OWNER_NOT_ENTER)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_host_falls_back_to_the_own_world() {
        let env = testing::env();
        let admission = admit(&env, GUEST, Target::Player(HOST)).await;
        let Admission::Fallback { world, retcode } = admission else {
            panic!("a host with no world here is a fallback");
        };
        assert_eq!(world.key(), big(GUEST));
        assert_eq!(retcode, Retcode::MP_OWNER_NOT_ENTER);
    }

    #[tokio::test(start_paused = true)]
    async fn a_transfer_to_the_own_uid_is_the_own_world_as_owner() {
        let env = testing::env();
        let admission = admit(&env, GUEST, Target::Player(GUEST)).await;
        let Admission::Join {
            world,
            role,
            arrival,
        } = admission
        else {
            panic!("the own world always admits");
        };
        assert_eq!((world.key(), role), (big(GUEST), WorldRole::Owner));
        assert_eq!(arrival.dest, TransferDest::Resume);
        assert_eq!(arrival.reason, TransferReason::TeamBack);
    }

    #[tokio::test(start_paused = true)]
    async fn an_allowed_guest_joins_the_hosts_world_as_a_guest() {
        let env = testing::env();
        let host_world = env.directory.get_or_start(big(HOST), &env);
        let registry = env.registry.clone();
        host_world
            .run(move |cx| {
                testing::player(cx.world, &registry, HOST, SceneKind::BigWorld);
                let now = cx.world.resource::<WallClock>().now();
                allow(cx.world, GUEST, now.0 + 60_000);
            })
            .await
            .unwrap();
        let admission = admit(&env, GUEST, Target::Player(HOST)).await;
        let Admission::Join { world, role, .. } = admission else {
            panic!("an allowed guest joins");
        };
        assert_eq!((world.key(), role), (big(HOST), WorldRole::Guest));
    }

    #[test]
    fn the_first_guest_switches_the_world_to_multi_and_jumps_the_host_in_place() {
        let (registry, mut world, _) = host_world();
        allow(&mut world, GUEST, NOW.0 + 60_000);
        host_admits(&mut world, GUEST).unwrap();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        arrived(&mut world, GUEST);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
        assert_eq!(world.resource::<AllowedGuests>().arriving(NOW), 0);
        let jumped = testing::host_entering(&world);
        assert_eq!(jumped, Some(TransferReason::HostFromSingleToMp));
    }

    #[test]
    fn the_host_is_not_jumped_while_entering_a_scene() {
        let (registry, mut world, host) = host_world();
        world
            .entity_mut(host)
            .insert(open_shen_world_scene::enter::LeavingWorld);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        arrived(&mut world, GUEST);
        assert_eq!(world.resource::<WorldState>().mode, WorldMode::Multi);
        assert_eq!(testing::host_entering(&world), None);
    }

    #[test]
    fn the_first_guest_is_announced_before_the_mode_switch_and_the_host_jump() {
        let (registry, mut world, _) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        testing::sent(&mut world);

        arrived(&mut world, GUEST);

        let sent = testing::sent(&mut world);
        let others = Recipient::World {
            except: Some(GUEST),
        };
        assert_eq!(testing::mp_flags(&sent), [(others, Some(1))]);

        let watched = [
            MessageKind::PlayerPreEnterMpNotify,
            MessageKind::WorldPlayerInfoNotify,
            MessageKind::PlayerChatNotify,
            MessageKind::WorldDataNotify,
            MessageKind::PlayerEnterSceneNotify,
        ];
        let order: Vec<MessageKind> = sent
            .iter()
            .map(|(_, packet)| packet.kind())
            .filter(|kind| watched.contains(kind))
            .collect();
        assert_eq!(order, watched);
    }

    #[test]
    fn every_arrival_tells_the_others_who_is_entering_and_who_is_here() {
        let (registry, mut world, _) = host_world();
        set_mode(&mut world, WorldMode::Multi);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        let second = Uid(30002);
        let player = testing::player(&mut world, &registry, second, SceneKind::BigWorld);
        world.get_mut::<PlayerCard>(player).unwrap().0.nickname = "Second".into();
        testing::sent(&mut world);

        arrived(&mut world, second);

        let sent = testing::sent(&mut world);
        let others = Recipient::World {
            except: Some(second),
        };
        let [
            (pre_to, Packet::PlayerPreEnterMpNotify(pre)),
            (info_to, Packet::WorldPlayerInfoNotify(info)),
            (chat_to, Packet::PlayerChatNotify(chat)),
        ] = sent.as_slice()
        else {
            panic!("a second arrival sends the pre-enter, the player list and the chat: {sent:?}");
        };
        assert_eq!((pre_to, info_to, chat_to), (&others, &others, &others));
        assert_eq!((pre.uid, pre.nickname.as_str()), (second.0, "Second"));
        assert_eq!(pre.state, State::START);
        assert_eq!(info.player_uid_list, [HOST.0, GUEST.0, second.0]);
        assert_eq!(**chat, hint(&world, second, Hint::EnterWorld));
    }

    #[tokio::test(start_paused = true)]
    async fn the_guest_reads_its_own_enter_line_after_its_login_response() {
        let mut coop = testing::Coop::pair(MpSettingType::ENTER_FREELY).await;
        let apply = PlayerApplyEnterMpReq {
            target_uid: HOST.0,
            ..PlayerApplyEnterMpReq::default()
        };
        coop.request(8, apply.into(), MessageKind::PlayerApplyEnterMpRsp)
            .await;
        let (target, blob, version) = coop.transferred(8, GUEST).await;

        let packets = coop.arrive(9, GUEST, target, (blob, version)).await;

        let kinds: Vec<MessageKind> = packets.iter().map(Packet::kind).collect();
        assert!(kinds.contains(&MessageKind::PlayerLoginRsp));
        assert!(!kinds.contains(&MessageKind::PlayerChatNotify));
        let Packet::PlayerChatNotify(line) = coop.next(9, MessageKind::PlayerChatNotify).await
        else {
            unreachable!("`next` returns the kind asked for");
        };
        let content = line.chat_info.and_then(|info| info.content);
        let enter = open_shen_proto::game::chat_info::SystemHint {
            r#type: 1,
            ..Default::default()
        };
        assert_eq!(
            content,
            Some(open_shen_proto::game::chat_info::Content::SystemHint(enter))
        );
        coop.shutdown().await;
    }

    #[test]
    fn every_arrival_raises_player_joined_world() {
        let (registry, mut world, _) = host_world();
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        arrived(&mut world, GUEST);
        let joined = testing::emitted::<PlayerJoinedWorld>(&mut world, &registry);
        assert_eq!(
            joined,
            [PlayerJoinedWorld {
                host: HOST,
                uid: GUEST
            }]
        );
    }
}
