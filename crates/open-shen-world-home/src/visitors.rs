//! Roles, permissions, admission and kicking, as official `HomeWorld`.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::other_player_enter_home_notify::Reason;
use open_shen_proto::game::player_quit_from_home_notify::QuitReason;
use open_shen_proto::game::{OtherPlayerEnterHomeNotify, PlayerQuitFromHomeNotify};
use open_shen_types::{Retcode, Uid};
use open_shen_world_scene::enter::{Entering, Origin};
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::world::notify_world_players;

use crate::edit::{EditMode, EditState};
use crate::error::HomeError;
use crate::events::{HomeOwnerLeft, HomeVisitorEntered, HomeVisitorKicked, HomeVisitorLeft};
use crate::root::{HomeOwnerCard, home_root};
use crate::scenes::LiveScenes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeRole {
    Owner,
    Visitor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeAction {
    Edit,
    ChangeModule,
    ChangeBgm,
    Sow,
    Weed,
    Harvest,
    PlaceFish,
    EditFrames,
    Kick,
    StartHomeGallery,
    Jump,
    Transfer,
    ClearGroupRecord,
}

/// Official `HomeWorld::getMaxPlayerCount`.
pub const MAX_PLAYERS: usize = 4;

pub fn role(world: &World, uid: Uid) -> HomeRole {
    if world.resource::<WorldOwner>().uid == uid {
        HomeRole::Owner
    } else {
        HomeRole::Visitor
    }
}

/// Visitors move, teleport and start home galleries; official `interactCheck` keeps harvest too.
pub const fn allowed(role: HomeRole, action: HomeAction) -> bool {
    match role {
        HomeRole::Owner => true,
        HomeRole::Visitor => matches!(
            action,
            HomeAction::Jump | HomeAction::Transfer | HomeAction::StartHomeGallery
        ),
    }
}

pub fn require(world: &World, uid: Uid, action: HomeAction) -> Result<(), HomeError> {
    let role = role(world, uid);
    if allowed(role, action) {
        Ok(())
    } else {
        Err(HomeError::Forbidden { role, action })
    }
}

/// Every player in this home world but the owner, entering ones included.
pub fn visitors(world: &World) -> Vec<Uid> {
    let owner = world.resource::<WorldOwner>().uid;
    let mut uids: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .filter(|uid| *uid != owner)
        .collect();
    uids.sort_unstable();
    uids
}

/// World side of official `canTryEnter` for 033; `allowed` is the uids its `AllowedGuests` holds.
pub fn admission(world: &World, uid: Uid, allowed: &BTreeSet<Uid>) -> Result<(), Retcode> {
    let owner = world.resource::<WorldOwner>().uid;
    if uid != owner && !allowed.contains(&uid) {
        let mut present: BTreeSet<Uid> = world
            .resource::<PlayerIndex>()
            .iter()
            .map(|(uid, _)| uid)
            .collect();
        present.extend(allowed);
        // An absent owner keeps a slot: they can always come home.
        let limit = if present.contains(&owner) {
            MAX_PLAYERS
        } else {
            MAX_PLAYERS - 1
        };
        if present.len() >= limit {
            return Err(Retcode::HOME_PLAYER_FULL);
        }
    }
    if uid == owner {
        return Ok(());
    }
    let editing = home_root(world)
        .and_then(|root| world.get::<EditState>(root))
        .is_some_and(|state| state.mode != EditMode::Normal);
    if editing {
        return Err(Retcode::HOME_CANT_ENTER_BY_IN_EDIT_MODE);
    }
    if home_gallery_running(world) {
        return Err(Retcode::HOME_ANY_HOME_GALLERY_STARTED);
    }
    Ok(())
}

/// `HomeKickPlayerReq` for one visitor: the quit notify to it, then 033 moves it out.
pub fn kick(world: &mut World, target: Uid) -> Result<(), HomeError> {
    let owner = world.resource::<WorldOwner>().uid;
    if target == owner {
        return Err(HomeError::Refused(Retcode::FAIL));
    }
    if world.resource::<PlayerIndex>().get(target).is_none() {
        return Err(HomeError::Refused(Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD));
    }
    send(
        world,
        Recipient::Player(target),
        quit_notify(QuitReason::KICK_BY_HOST),
    );
    emit(world, HomeVisitorKicked { owner, uid: target });
    Ok(())
}

/// Official `Home::onOwnerPlayerLeave`: edit mode ends, the card refreshes, nobody is sent home.
pub fn on_owner_leave(world: &mut World, nickname: Option<String>) {
    crate::edit::end_edit_mode(world);
    let card = home_root(world).and_then(|root| world.get_mut::<HomeOwnerCard>(root));
    if let (Some(mut card), Some(nickname)) = (card, nickname) {
        card.nickname = nickname;
    }

    let owner = world.resource::<WorldOwner>().uid;
    emit(world, HomeOwnerLeft { owner });
}

/// On a visitor whose arrival the owner has been told about.
#[derive(Component)]
pub(crate) struct Announced;

/// A visitor's first home scene, not each move between the exterior and the room.
pub(crate) fn on_entered_scene(world: &mut World, entered: &EnteredScene) {
    let home_scene = matches!(entered.kind, SceneKind::HomeWorld | SceneKind::HomeRoom);
    let owner = world.resource::<WorldOwner>().uid;
    if home_root(world).is_none() || !home_scene || entered.uid == owner {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(entered.uid) else {
        return;
    };
    if world.get::<Announced>(player).is_some() {
        return;
    }

    world.entity_mut(player).insert(Announced);
    emit(
        world,
        HomeVisitorEntered {
            owner,
            uid: entered.uid,
        },
    );
    tell_owner(world, player, Reason::ENTER);
}

/// Official `HomeWorld::playerEnter`'s `notifyAllPlayerInfo`; the owner's guest list reads it.
pub(crate) fn on_world_enter(world: &mut World, player: Entity) {
    let world_enter = world
        .get::<Entering>(player)
        .is_some_and(|entering| !matches!(entering.origin, Origin::InWorld { .. }));
    if !world_enter {
        return;
    }

    notify_world_players(world, Recipient::World { except: None });
}

/// `PlayerPhase::Leaving`: official `HomeWorld::playerLeave`.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    if home_root(world).is_none() {
        return;
    }
    let owner = world.resource::<WorldOwner>().uid;
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if uid == owner {
        let nickname = world
            .get::<PlayerCard>(player)
            .map(|card| card.0.nickname.clone());
        on_owner_leave(world, nickname);
        return;
    }
    if world.get::<Announced>(player).is_none() {
        return;
    }

    emit(world, HomeVisitorLeft { owner, uid });
    tell_owner(world, player, Reason::LEAVE);
}

/// Official sends this to the owner wherever they are; from here only an owner present hears it.
fn tell_owner(world: &mut World, player: Entity, reason: Reason) {
    let owner = world.resource::<WorldOwner>().uid;
    if world.resource::<PlayerIndex>().get(owner).is_none() {
        return;
    }
    let nickname = world
        .get::<PlayerCard>(player)
        .map(|card| card.0.nickname.clone())
        .unwrap_or_default();
    let notify = OtherPlayerEnterHomeNotify {
        nickname,
        reason,
        ..OtherPlayerEnterHomeNotify::default()
    };
    send(world, Recipient::Player(owner), notify);
}

fn home_gallery_running(world: &World) -> bool {
    let Some(live) = home_root(world).and_then(|root| world.get::<LiveScenes>(root)) else {
        return false;
    };
    [live.exterior, live.room]
        .into_iter()
        .any(|scene| open_shen_world_play::gallery::any_running(world, scene))
}

fn quit_notify(reason: QuitReason) -> PlayerQuitFromHomeNotify {
    PlayerQuitFromHomeNotify {
        reason,
        ..PlayerQuitFromHomeNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{EnterType, OnlinePlayerInfo, VisionType, WorldPlayerInfoNotify};
    use open_shen_types::{PeerId, Vec3};
    use open_shen_world_scene::enter::{
        ArrivalFrom, Destination, EnterState, EnterToken, SameScene, TransferReason,
    };
    use open_shen_world_scene::entity::VisionContext;
    use open_shen_world_scene::peer::Peer;

    use super::*;
    use crate::testing::{EXTERIOR, GUEST, OWNER, drain_events, world};

    fn uids(list: &[u32]) -> BTreeSet<Uid> {
        list.iter().map(|uid| Uid(*uid)).collect()
    }

    fn enter(world: &mut World, uid: u32) {
        spawn_player(world, Uid(uid)).unwrap();
    }

    fn named(world: &mut World, uid: Uid, nickname: &str) -> Entity {
        let player = spawn_player(world, uid).unwrap();
        let card = OnlinePlayerInfo {
            uid: uid.0,
            nickname: nickname.to_owned(),
            ..OnlinePlayerInfo::default()
        };
        world.entity_mut(player).insert(PlayerCard(card));
        player
    }

    fn entered(uid: Uid, kind: SceneKind) -> EnteredScene {
        EnteredScene {
            uid,
            scene_id: EXTERIOR,
            kind,
            owner_uid: OWNER,
            enter_type: EnterType::ENTER_OTHER_HOME,
        }
    }

    fn begin_entry(world: &mut World, player: Entity, origin: Origin) {
        let dest = Destination {
            scene_id: EXTERIOR,
            kind: SceneKind::HomeWorld,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            dungeon: None,
        };
        let entering = Entering {
            token: EnterToken(1000),
            state: EnterState::Initialized,
            dest,
            reason: TransferReason::EnterHome,
            enter_type: EnterType::ENTER_OTHER_HOME,
            origin,
            vision: VisionContext {
                kind: VisionType::MEET,
                param: 0,
            },
        };
        world.entity_mut(player).insert(entering);
    }

    #[test]
    fn visitors_may_not_edit_or_sow() {
        assert!(!allowed(HomeRole::Visitor, HomeAction::Edit));
        assert!(!allowed(HomeRole::Visitor, HomeAction::Sow));
        assert!(allowed(HomeRole::Visitor, HomeAction::Jump));
        assert!(allowed(HomeRole::Owner, HomeAction::Edit));
    }

    #[test]
    fn visitors_may_not_harvest() {
        assert!(!allowed(HomeRole::Visitor, HomeAction::Harvest));

        let world = world();
        assert!(matches!(
            require(&world, GUEST, HomeAction::Harvest),
            Err(HomeError::Forbidden { .. })
        ));
        assert!(require(&world, OWNER, HomeAction::Harvest).is_ok());
    }

    #[test]
    fn admission_refuses_a_fifth_player() {
        let mut world = world();
        for uid in [1, 2, 3, 4] {
            enter(&mut world, uid);
        }

        assert_eq!(
            admission(&world, Uid(5), &BTreeSet::new()),
            Err(Retcode::HOME_PLAYER_FULL)
        );
    }

    #[test]
    fn admission_keeps_a_slot_for_an_absent_owner() {
        let mut away = world();
        let mut home = world();
        for uid in [2, 3, 4] {
            enter(&mut away, uid);
        }
        for uid in [1, 2, 3] {
            enter(&mut home, uid);
        }

        assert_eq!(
            admission(&away, Uid(5), &BTreeSet::new()),
            Err(Retcode::HOME_PLAYER_FULL)
        );
        assert_eq!(admission(&home, Uid(4), &BTreeSet::new()), Ok(()));
    }

    #[test]
    fn the_owner_and_allowed_visitors_always_pass_capacity() {
        let mut world = world();
        for uid in [2, 3, 4] {
            enter(&mut world, uid);
        }

        assert_eq!(admission(&world, OWNER, &BTreeSet::new()), Ok(()));
        assert_eq!(admission(&world, Uid(5), &uids(&[5])), Ok(()));
        assert_eq!(
            admission(&world, Uid(6), &uids(&[5])),
            Err(Retcode::HOME_PLAYER_FULL)
        );
    }

    #[test]
    fn an_entering_player_counts_once_toward_capacity() {
        let mut world = world();
        enter(&mut world, 1);
        enter(&mut world, 2);

        assert_eq!(admission(&world, Uid(4), &uids(&[2, 3])), Ok(()));
        assert_eq!(
            admission(&world, Uid(5), &uids(&[2, 3, 4])),
            Err(Retcode::HOME_PLAYER_FULL)
        );
    }

    #[test]
    fn admission_refuses_entry_during_edit_mode() {
        let mut world = world();
        enter(&mut world, 1);
        let root = home_root(&world).unwrap();
        world.get_mut::<EditState>(root).unwrap().mode = EditMode::Editing;

        assert_eq!(
            admission(&world, GUEST, &BTreeSet::new()),
            Err(Retcode::HOME_CANT_ENTER_BY_IN_EDIT_MODE)
        );
    }

    #[test]
    fn a_kicked_visitor_gets_the_quit_notify() {
        let mut world = world();
        enter(&mut world, 2);

        kick(&mut world, GUEST).unwrap();

        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent[0].to, Recipient::Player(GUEST));
        assert_eq!(
            PlayerQuitFromHomeNotify::try_from(sent[0].packet.clone()).unwrap(),
            quit_notify(QuitReason::KICK_BY_HOST)
        );
        assert!(matches!(
            kick(&mut world, OWNER),
            Err(HomeError::Refused(Retcode::FAIL))
        ));
        assert!(matches!(
            kick(&mut world, Uid(9)),
            Err(HomeError::Refused(Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD))
        ));
    }

    #[test]
    fn visitors_stay_when_the_owner_logs_out() {
        let mut world = world();
        enter(&mut world, 1);
        enter(&mut world, 2);

        on_owner_leave(&mut world, None);

        assert_eq!(visitors(&world), [GUEST]);
        assert!(world.resource::<Outbox>().is_empty());
    }

    #[test]
    fn the_owner_leaving_ends_edit_mode_and_refreshes_the_card() {
        let mut world = world();
        let owner = named(&mut world, OWNER, "Traveler");
        let root = home_root(&world).unwrap();
        world.get_mut::<EditState>(root).unwrap().mode = EditMode::Editing;

        on_leaving(&mut world, owner);

        assert_eq!(world.get::<EditState>(root).unwrap().mode, EditMode::Normal);
        assert_eq!(
            world.get::<HomeOwnerCard>(root).unwrap().nickname,
            "Traveler"
        );
        assert!(drain_events::<HomeVisitorLeft>(&mut world).is_empty());
    }

    #[test]
    fn the_owner_leaving_asks_for_a_save_and_a_visitor_leaving_does_not() {
        let mut world = world();
        let owner = named(&mut world, OWNER, "Traveler");
        let guest = named(&mut world, GUEST, "Friend");

        on_leaving(&mut world, guest);
        let after_guest = drain_events::<HomeOwnerLeft>(&mut world);
        on_leaving(&mut world, owner);

        assert!(after_guest.is_empty());
        assert_eq!(
            drain_events::<HomeOwnerLeft>(&mut world),
            [HomeOwnerLeft { owner: OWNER }]
        );
    }

    #[test]
    fn a_visitors_first_home_scene_is_announced_to_the_owner_once() {
        let mut world = world();
        named(&mut world, OWNER, "Traveler");
        named(&mut world, GUEST, "Friend");

        on_entered_scene(&mut world, &entered(GUEST, SceneKind::HomeWorld));
        on_entered_scene(&mut world, &entered(GUEST, SceneKind::HomeRoom));
        on_entered_scene(&mut world, &entered(OWNER, SceneKind::HomeWorld));

        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, Recipient::Player(OWNER));
        let notify = OtherPlayerEnterHomeNotify::try_from(sent[0].packet.clone()).unwrap();
        assert_eq!(
            (notify.nickname.as_str(), notify.reason),
            ("Friend", Reason::ENTER)
        );
        let events = drain_events::<HomeVisitorEntered>(&mut world);
        assert_eq!(
            events,
            [HomeVisitorEntered {
                owner: OWNER,
                uid: GUEST
            }]
        );
    }

    #[test]
    fn a_visitor_leaving_the_home_is_announced_to_the_owner() {
        let mut world = world();
        named(&mut world, OWNER, "Traveler");
        let guest = named(&mut world, GUEST, "Friend");
        on_entered_scene(&mut world, &entered(GUEST, SceneKind::HomeWorld));
        world.resource_mut::<Outbox>().take();

        on_leaving(&mut world, guest);

        let sent = world.resource_mut::<Outbox>().take();
        let notify = OtherPlayerEnterHomeNotify::try_from(sent[0].packet.clone()).unwrap();
        assert_eq!(notify.reason, Reason::LEAVE);
        let events = drain_events::<HomeVisitorLeft>(&mut world);
        assert_eq!(
            events,
            [HomeVisitorLeft {
                owner: OWNER,
                uid: GUEST
            }]
        );
    }

    #[test]
    fn a_world_enter_tells_everyone_in_the_home_who_is_here_and_a_room_move_does_not() {
        let mut world = world();
        let owner = named(&mut world, OWNER, "Traveler");
        let guest = named(&mut world, GUEST, "Friend");
        world.entity_mut(owner).insert(Peer(PeerId(1)));
        world.entity_mut(guest).insert(Peer(PeerId(2)));
        let room_move = Origin::InWorld {
            scene_id: EXTERIOR,
            pos: Vec3::ZERO,
            same_scene: SameScene::No,
        };

        begin_entry(&mut world, guest, Origin::Arrival(ArrivalFrom::Elsewhere));
        on_world_enter(&mut world, guest);
        let sent = world.resource_mut::<Outbox>().take();
        begin_entry(&mut world, guest, room_move);
        on_world_enter(&mut world, guest);

        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, Recipient::World { except: None });
        let notify = WorldPlayerInfoNotify::try_from(sent[0].packet.clone()).unwrap();
        assert_eq!(notify.player_uid_list, [OWNER.0, GUEST.0]);
        assert!(world.resource::<Outbox>().is_empty());
    }
}
