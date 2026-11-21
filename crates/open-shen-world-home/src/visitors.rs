//! Roles, permissions, admission and kicking, as official `HomeWorld`.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::PlayerQuitFromHomeNotify;
use open_shen_proto::game::player_quit_from_home_notify::QuitReason;
use open_shen_types::{Retcode, Uid};

use crate::edit::{EditMode, EditState};
use crate::error::HomeError;
use crate::events::HomeVisitorKicked;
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

/// Official `Home::onOwnerPlayerLeave`: edit mode ends and the card refreshes; nobody is sent home.
pub fn on_owner_leave(world: &mut World, nickname: Option<String>) {
    crate::edit::end_edit_mode(world);
    let Some(nickname) = nickname else {
        return;
    };
    if let Some(mut card) = home_root(world).and_then(|root| world.get_mut::<HomeOwnerCard>(root)) {
        card.nickname = nickname;
    }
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
    use super::*;
    use crate::testing::{GUEST, OWNER, world};

    fn uids(list: &[u32]) -> BTreeSet<Uid> {
        list.iter().map(|uid| Uid(*uid)).collect()
    }

    fn enter(world: &mut World, uid: u32) {
        spawn_player(world, Uid(uid)).unwrap();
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
    fn the_owner_leaving_ends_edit_mode_and_saves() {
        let mut world = world();
        enter(&mut world, 1);
        let root = home_root(&world).unwrap();
        world.get_mut::<EditState>(root).unwrap().mode = EditMode::Editing;

        on_owner_leave(&mut world, Some("Traveler".to_owned()));

        assert_eq!(world.get::<EditState>(root).unwrap().mode, EditMode::Normal);
        assert_eq!(
            world.get::<HomeOwnerCard>(root).unwrap().nickname,
            "Traveler"
        );
    }
}
