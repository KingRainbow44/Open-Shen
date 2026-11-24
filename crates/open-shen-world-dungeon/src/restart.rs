//! Official `startRestartInviteFlow` and `onRestartGuestReply`: a co-op restart waits for everyone.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonRestartInviteNotify, DungeonRestartInviteReplyNotify, DungeonRestartResultNotify,
};
use open_shen_types::{DungeonId, Uid};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::scene::scene_entity;
use tracing::warn;

use crate::enter::{RestartReason, check_restart, restart};
use crate::error::DungeonError;
use crate::instance::{DungeonScene, dungeon_of};

const VALID_TIME_PARAM: &str = "CONST_VALUE_DUNGEON_RESTART_INVITE_VAILD_TIME_SEC";

/// Official accepts replies this long past the countdown the client shows.
const REPLY_GRACE_S: u32 = 5;

/// On the dungeon scene while the owner's restart waits; official `RestartInviteInfo`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct RestartInvite {
    pub dungeon_id: DungeonId,
    /// Unix seconds; a reply after it is refused.
    pub deadline_s: u32,
    /// Everyone in the run when the owner asked, who must all agree.
    pub players: Vec<Uid>,
    pub agreed: Vec<Uid>,
}

/// Official `onDungeonRestartReq`: alone the run restarts at once, with others they are asked.
pub(crate) fn request(world: &mut World, player: Entity) -> Result<(), DungeonError> {
    let scene = check_restart(world, player, RestartReason::DailyRestart)?;
    let alone = world
        .get::<DungeonScene>(scene)
        .is_none_or(|instance| instance.players.len() <= 1);
    if alone {
        return restart(world, player, RestartReason::DailyRestart).map(|_| ());
    }

    start_invite(world, scene, player);
    Ok(())
}

/// Official `startRestartInviteFlow`: everyone is asked, the owner has agreed.
fn start_invite(world: &mut World, scene: Entity, owner: Entity) {
    let Some(owner_uid) = world.get::<PlayerUid>(owner).map(|uid| uid.0) else {
        return;
    };
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let cd = world
        .resource::<GameData>()
        .0
        .item()
        .const_values
        .u32_at(VALID_TIME_PARAM, 0)
        .unwrap_or_default();
    let notify = DungeonRestartInviteNotify {
        player_uid: owner_uid.0,
        point_id: instance.entry_point.map_or(0, |(_, point)| point.0),
        dungeon_id: instance.def.id.0,
        cd,
        ..DungeonRestartInviteNotify::default()
    };
    let invite = RestartInvite {
        dungeon_id: instance.def.id,
        deadline_s: now_s(world).saturating_add(cd + REPLY_GRACE_S),
        players: instance.players.clone(),
        agreed: vec![owner_uid],
    };

    let players = invite.players.clone();
    send(world, Recipient::Players(players), notify);
    world.entity_mut(scene).insert(invite);
    tell_reply(world, scene, owner_uid, true);
}

/// Official `onRestartGuestReply`: all agreed restarts the run, a no ends the invite.
pub(crate) fn reply(
    world: &mut World,
    player: Entity,
    is_accept: bool,
) -> Result<(), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let guest = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let open = open_invite(world, scene, guest)?;
    if open.agreed.contains(&guest) {
        return Err(DungeonError::Rejected("one restart reply per player"));
    }

    tell_reply(world, scene, guest, is_accept);
    if !is_accept {
        end_invite(world, scene, false);
        return Ok(());
    }

    let mut agreed = open.agreed;
    agreed.push(guest);
    if agreed.len() < open.players.len() {
        if let Some(mut invite) = world.get_mut::<RestartInvite>(scene) {
            invite.agreed = agreed;
        }
        return Ok(());
    }

    let owner = world
        .resource::<PlayerIndex>()
        .get(world.resource::<WorldOwner>().uid);
    let Some(owner) = owner else {
        end_invite(world, scene, false);
        return Ok(());
    };
    let may = check_restart(world, owner, RestartReason::DailyRestart).is_ok();
    end_invite(world, scene, may);
    if may && let Err(error) = restart(world, owner, RestartReason::DailyRestart) {
        warn!("the agreed restart failed: {error}");
    }
    Ok(())
}

/// The invite a guest may still answer: the run's own, the guest asked, its deadline not passed.
fn open_invite(world: &World, scene: Entity, guest: Uid) -> Result<RestartInvite, DungeonError> {
    let refuse = |why| Err(DungeonError::Rejected(why));
    if guest == world.resource::<WorldOwner>().uid {
        return refuse("the owner does not answer its own restart");
    }
    let Some(invite) = world.get::<RestartInvite>(scene) else {
        return refuse("no restart is waiting");
    };
    let dungeon_id = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.id);
    if dungeon_id != Some(invite.dungeon_id) || !invite.players.contains(&guest) {
        return refuse("the restart is not this player's");
    }
    if invite.deadline_s < now_s(world) {
        return refuse("the restart invite timed out");
    }
    Ok(invite.clone())
}

/// Not official, which leaves the invite to its deadline: a leaving player ends it at once.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    let Some(scene) = scene_entity(world, left.scene_id) else {
        return;
    };
    let asked = world
        .get::<RestartInvite>(scene)
        .is_some_and(|invite| invite.players.contains(&left.uid));
    if asked {
        end_invite(world, scene, false);
    }
}

/// Official `DungeonRestartInviteReplyNotify`, to everyone but the one who answered.
fn tell_reply(world: &mut World, scene: Entity, uid: Uid, is_accept: bool) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let others: Vec<Uid> = instance
        .players
        .iter()
        .copied()
        .filter(|other| *other != uid)
        .collect();
    let notify = DungeonRestartInviteReplyNotify {
        player_uid: uid.0,
        is_accept,
        ..DungeonRestartInviteReplyNotify::default()
    };
    send(world, Recipient::Players(others), notify);
}

/// Official `DungeonRestartResultNotify` to everyone still in the run; the invite goes.
fn end_invite(world: &mut World, scene: Entity, is_add_accept: bool) {
    world.entity_mut(scene).remove::<RestartInvite>();
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let notify = DungeonRestartResultNotify {
        is_add_accept,
        ..DungeonRestartResultNotify::default()
    };
    send(world, Recipient::Players(instance.players.clone()), notify);
}

fn now_s(world: &World) -> u32 {
    let now_ms = world.resource::<WallClock>().now().0;
    u32::try_from(now_ms / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        DungeonRestartInviteReplyReq, DungeonRestartInviteReplyRsp, DungeonRestartReq,
        DungeonRestartRsp,
    };
    use open_shen_types::Retcode;

    use super::*;
    use crate::enter::QuitReason;
    use crate::instance::DungeonPhase;
    use crate::settle::DungeonOutcome;
    use crate::testing::{DAILY, ENTRANCE, GUEST, Harness, OWNER, QUEST};
    use crate::{PassInput, pass_input, quit};

    const SETTLED: DungeonPhase = DungeonPhase::Settled(DungeonOutcome::Success);

    /// Both players cleared `DAILY` together; the owner asked to go again.
    fn invited() -> Harness {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.enter_together(&[OWNER, GUEST], DAILY);
        let player = harness.player(OWNER);
        pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.settle();

        let rsp: DungeonRestartRsp = harness.request(OWNER, DungeonRestartReq::default());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        harness
    }

    fn answer(harness: &mut Harness, uid: Uid, is_accept: bool) -> i32 {
        let req = DungeonRestartInviteReplyReq {
            is_accept,
            ..DungeonRestartInviteReplyReq::default()
        };
        let rsp: DungeonRestartInviteReplyRsp = harness.request(uid, req);
        rsp.retcode
    }

    fn reply_notify(uid: Uid, is_accept: bool) -> DungeonRestartInviteReplyNotify {
        DungeonRestartInviteReplyNotify {
            player_uid: uid.0,
            is_accept,
            ..DungeonRestartInviteReplyNotify::default()
        }
    }

    fn result(is_add_accept: bool) -> DungeonRestartResultNotify {
        DungeonRestartResultNotify {
            is_add_accept,
            ..DungeonRestartResultNotify::default()
        }
    }

    fn invite(harness: &Harness) -> Option<&RestartInvite> {
        let scene = harness.dungeon_scene()?;
        harness.world.get::<RestartInvite>(scene)
    }

    #[test]
    fn a_co_op_restart_asks_everyone_and_waits_with_the_owner_agreed() {
        let mut harness = invited();

        let invites = harness.sent::<DungeonRestartInviteNotify>();
        let asked = DungeonRestartInviteNotify {
            player_uid: OWNER.0,
            point_id: ENTRANCE.0,
            dungeon_id: DAILY.0,
            cd: 10,
            ..DungeonRestartInviteNotify::default()
        };
        assert_eq!(invites, [(Recipient::Players(vec![OWNER, GUEST]), asked)]);
        let replies = harness.sent::<DungeonRestartInviteReplyNotify>();
        let owner_agreed = reply_notify(OWNER, true);
        assert_eq!(replies, [(Recipient::Players(vec![GUEST]), owner_agreed)]);
        assert_eq!(harness.instance().phase, SETTLED);
        assert_eq!(
            invite(&harness).map(|invite| &invite.agreed),
            Some(&vec![OWNER])
        );
    }

    #[test]
    fn the_run_restarts_once_every_player_agreed() {
        let mut harness = invited();
        harness.sent::<DungeonRestartInviteReplyNotify>();

        assert_eq!(answer(&mut harness, GUEST, true), Retcode::SUCC.0);

        let replies = harness.sent::<DungeonRestartInviteReplyNotify>();
        let guest_agreed = reply_notify(GUEST, true);
        assert_eq!(replies, [(Recipient::Players(vec![OWNER]), guest_agreed)]);
        let results = harness.sent::<DungeonRestartResultNotify>();
        assert_eq!(
            results,
            [(Recipient::Players(vec![OWNER, GUEST]), result(true))]
        );
        assert_eq!(harness.instance().phase, DungeonPhase::Created);
        assert!(harness.entering(OWNER).is_some());
        assert!(harness.entering(GUEST).is_some());
        assert_eq!(invite(&harness), None);
    }

    #[test]
    fn a_no_ends_the_invite_without_a_restart() {
        let mut harness = invited();
        harness.sent::<DungeonRestartInviteReplyNotify>();

        assert_eq!(answer(&mut harness, GUEST, false), Retcode::SUCC.0);

        let replies = harness.sent::<DungeonRestartInviteReplyNotify>();
        let declined = reply_notify(GUEST, false);
        assert_eq!(replies, [(Recipient::Players(vec![OWNER]), declined)]);
        let results = harness.sent::<DungeonRestartResultNotify>();
        assert_eq!(
            results,
            [(Recipient::Players(vec![OWNER, GUEST]), result(false))]
        );
        assert_eq!(harness.instance().phase, SETTLED);
        assert_eq!(invite(&harness), None);
        assert_eq!(answer(&mut harness, GUEST, true), Retcode::FAIL.0);
    }

    #[test]
    fn a_player_leaving_ends_the_invite() {
        let mut harness = invited();
        let guest = harness.player(GUEST);

        quit(&mut harness.world, guest, QuitReason::Client).unwrap();
        harness.arrive(GUEST);

        let results = harness.sent::<DungeonRestartResultNotify>();
        assert_eq!(results, [(Recipient::Players(vec![OWNER]), result(false))]);
        assert_eq!(invite(&harness), None);
        assert_eq!(harness.instance().phase, SETTLED);
    }

    #[test]
    fn a_late_or_the_owners_own_reply_is_refused() {
        let mut harness = invited();

        assert_eq!(answer(&mut harness, OWNER, true), Retcode::FAIL.0);
        let scene = harness.dungeon_scene().unwrap();
        let mut invite = harness.world.get_mut::<RestartInvite>(scene).unwrap();
        invite.deadline_s = 0;
        assert_eq!(answer(&mut harness, GUEST, true), Retcode::FAIL.0);
        assert_eq!(harness.instance().phase, SETTLED);
    }

    #[test]
    fn a_lone_restart_needs_no_invite() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);
        let player = harness.player(OWNER);
        pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.settle();

        let rsp: DungeonRestartRsp = harness.request(OWNER, DungeonRestartReq::default());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(harness.sent::<DungeonRestartInviteNotify>().is_empty());
        assert_eq!(harness.instance().phase, DungeonPhase::Created);
    }
}
