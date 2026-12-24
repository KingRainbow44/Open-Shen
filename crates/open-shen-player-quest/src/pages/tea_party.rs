//! Sandrone's Tea Party: invitations that each start a quest, once and then again from the notes.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_protobuf::Message;
use open_shen_resources::TeaPartyRow;
use open_shen_types::{MainQuestId, Retcode, UnixMillis};
use tracing::debug;

use crate::event::ParentQuestStateChanged;
use crate::gate::Gate;
use crate::lifecycle::check_restart;
use crate::proto::TeaPartiesBin;
use crate::state::ParentQuestState;
use crate::{api, notify, tables};

pub const TEA_PARTIES: PersistEntry = PersistEntry {
    tag: "player-quest/tea-parties",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<TeaParties>(cx),
    save,
    load,
};

const HOUR: Duration = Duration::from_secs(3600);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct TeaParties {
    held: BTreeSet<u32>,
    /// The first invitation under way.
    invited: Option<u32>,
    /// The repeat under way.
    repeated: Option<u32>,
    next_invite: UnixMillis,
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let parties = cx.root().get::<TeaParties>().cloned().unwrap_or_default();
    let bin = TeaPartiesBin {
        held: parties.held.into_iter().collect(),
        invited: parties.invited.unwrap_or_default(),
        repeated_id: parties.repeated.unwrap_or_default(),
        next_invite_ms: parties.next_invite.0,
        ..Default::default()
    };
    bin.encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = TeaPartiesBin::decode(bytes)?;
    let some = |id: u32| (id != 0).then_some(id);
    let parties = TeaParties {
        held: bin.held.into_iter().collect(),
        invited: some(bin.invited),
        repeated: some(bin.repeated_id),
        next_invite: UnixMillis(bin.next_invite_ms),
    };
    let root = cx.root();
    cx.world().entity_mut(root).insert(parties);

    Ok(())
}

pub(crate) fn notify(world: &mut World, player: Entity) {
    let Some(uid) = notify::uid(world, player) else {
        return;
    };

    let parties = world.get::<TeaParties>(player).cloned().unwrap_or_default();
    let info = wire::MarionetteTeaPartyInfo {
        finished_id_list: parties.held.into_iter().collect(),
        invited_id: parties.invited.unwrap_or_default(),
        repeated_id: parties.repeated.unwrap_or_default(),
        next_invite_time: u32::try_from(parties.next_invite.0 / 1000).unwrap_or(u32::MAX),
        ..Default::default()
    };
    let notify = wire::MarionetteTeaPartyInfoNotify { info: Some(info), ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

fn change(world: &mut World, player: Entity, change: impl FnOnce(&mut TeaParties)) {
    let mut entity = world.entity_mut(player);
    change(&mut entity.entry::<TeaParties>().or_default().into_mut());

    notify(world, player);
}

pub(crate) fn on_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::MarionetteTeaPartyInviteReq,
) -> wire::MarionetteTeaPartyInviteRsp {
    let invited = invite(world, ctx.player, req.id);
    if let Err(retcode) = invited {
        debug!("{}: tea party {} refused: {retcode}", ctx.uid, req.id);
    }

    wire::MarionetteTeaPartyInviteRsp {
        id: req.id,
        retcode: invited.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

fn invite(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let quests = data.quest();
    let row = quests.tea_parties.get(id).ok_or(Retcode::QUEST_NOT_EXIST)?;
    let parties = world.get::<TeaParties>(player).cloned().unwrap_or_default();
    let now = world.resource::<WallClock>().now();

    if row.repeats == 0 {
        check_first_invite(world, player, row, &parties, now)?;
    } else if !parties.held.contains(&row.repeats) {
        return Err(Retcode::FAIL);
    } else {
        check_restart(world, player, row.start_quest_id).map_err(|error| {
            debug!("tea party {id}: its first step was refused: {error:?}");
            Retcode::FAIL
        })?;
        // The client asked first: a new repeat ends the one under way.
        let under_way = parties.repeated.and_then(|id| quests.tea_parties.get(id));
        if let Some(other) = under_way {
            api::clear_parent(world, player, other.parent_quest_id)?;
        }
        api::clear_parent(world, player, row.parent_quest_id)?;
    }

    api::force_accept(world, player, row.start_quest_id, Gate::Honour).map_err(|error| {
        debug!("tea party {id}: its first step was refused: {error:?}");
        Retcode::FAIL
    })?;

    let cooldown = HOUR * quests.tea_party_rules.cd_time;
    let next = now.0 + u64::try_from(cooldown.as_millis()).unwrap_or(u64::MAX);
    change(world, player, |parties| {
        if row.repeats == 0 {
            parties.invited = Some(id);
            parties.next_invite = UnixMillis(next);
        } else {
            parties.repeated = Some(id);
        }
    });

    Ok(())
}

fn check_first_invite(
    world: &World,
    player: Entity,
    row: &TeaPartyRow,
    parties: &TeaParties,
    now: UnixMillis,
) -> Result<(), Retcode> {
    let busy = parties.invited.is_some() || now.0 < parties.next_invite.0;
    let quest_done = row.pre_quest.0 == 0 || api::is_quest_finished(world, player, row.pre_quest);
    let open = quest_done && row.pre_parties.iter().all(|id| parties.held.contains(id));
    if busy || !open || parties.held.contains(&row.id) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

pub(crate) fn on_cancel(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::MarionetteTeaPartyCancelReq,
) -> wire::MarionetteTeaPartyCancelRsp {
    let cancelled = cancel(world, ctx.player, req.id);
    if let Err(retcode) = cancelled {
        debug!("{}: tea party {} not cancelled: {retcode}", ctx.uid, req.id);
    }

    wire::MarionetteTeaPartyCancelRsp {
        id: req.id,
        retcode: cancelled.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

/// The wait for the next first invitation keeps running, as the dialog warns.
fn cancel(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    let parties = world.get::<TeaParties>(player);
    let under_way =
        parties.is_some_and(|parties| [parties.invited, parties.repeated].contains(&Some(id)));
    if !under_way {
        return Err(Retcode::FAIL);
    }

    let data = tables(world);
    let row = data
        .quest()
        .tea_parties
        .get(id)
        .ok_or(Retcode::QUEST_NOT_EXIST)?;
    api::clear_parent(world, player, row.parent_quest_id)?;
    end(world, player, id, Held::No);

    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Yes,
    No,
}

fn end(world: &mut World, player: Entity, id: u32, held: Held) {
    change(world, player, |parties| {
        if parties.invited == Some(id) {
            parties.invited = None;
            if held == Held::Yes {
                parties.held.insert(id);
            }
        }
        if parties.repeated == Some(id) {
            parties.repeated = None;
        }
    });
}

/// A party's quest finished, so its guests may be invited again.
pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    if let Some(id) = under_way_as(world, player, event.main_id) {
        end(world, player, id, Held::Yes);
    }
}

fn under_way_as(world: &World, player: Entity, main: MainQuestId) -> Option<u32> {
    let parties = world.get::<TeaParties>(player)?;
    let data = tables(world);
    let rows = &data.quest().tea_parties;
    let mut under_way = [parties.invited, parties.repeated].into_iter().flatten();

    under_way.find(|id| rows.get(*id).is_some_and(|row| row.parent_quest_id == main))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::QuestOp;
    use crate::testing::{Harness, PAGE_NEXT, PAGE_QUEST, PAGE_STORY, TEA_PARTY, TEA_REPEAT, of};

    fn invite(harness: &mut Harness, id: u32) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::MarionetteTeaPartyInviteReq { id, ..Default::default() };
        let rsp = on_invite(&mut harness.world, &ctx, req);
        harness.settle();

        Retcode(rsp.retcode)
    }

    fn cancel(harness: &mut Harness, id: u32) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::MarionetteTeaPartyCancelReq { id, ..Default::default() };
        let rsp = on_cancel(&mut harness.world, &ctx, req);
        harness.settle();

        Retcode(rsp.retcode)
    }

    fn last_info(harness: &mut Harness) -> wire::MarionetteTeaPartyInfo {
        let mut sent: Vec<wire::MarionetteTeaPartyInfoNotify> = of(&harness.sent());
        sent.pop().unwrap().info.unwrap()
    }

    fn hold(harness: &mut Harness) {
        assert_eq!(invite(harness, TEA_PARTY), Retcode::SUCC);
        harness.push(QuestOp::Finish { quest: PAGE_QUEST });
        harness.push(QuestOp::Finish { quest: PAGE_NEXT });
    }

    #[test]
    fn an_invitation_starts_its_quest_and_the_wait_for_the_next() {
        let mut harness = Harness::new();

        assert_eq!(invite(&mut harness, TEA_PARTY), Retcode::SUCC);

        assert!(harness.book().quest(PAGE_QUEST).is_some());
        let info = last_info(&mut harness);
        let now = harness.world.resource::<WallClock>().now();
        assert_eq!(info.invited_id, TEA_PARTY);
        assert_eq!(u64::from(info.next_invite_time), now.0 / 1000 + 20 * 3600);
        assert_eq!(invite(&mut harness, TEA_PARTY), Retcode::FAIL);
    }

    #[test]
    fn a_party_held_is_listed_and_can_be_held_again_only_then() {
        let mut harness = Harness::new();
        let early = invite(&mut harness, TEA_REPEAT);
        hold(&mut harness);
        let info = last_info(&mut harness);

        assert_eq!(early, Retcode::FAIL);
        assert_eq!(
            (info.finished_id_list, info.invited_id),
            (vec![TEA_PARTY], 0)
        );
        assert_eq!(invite(&mut harness, TEA_REPEAT), Retcode::SUCC);
        assert_eq!(last_info(&mut harness).repeated_id, TEA_REPEAT);
        assert!(harness.book().quest(PAGE_STORY).is_some());
    }

    #[test]
    fn a_refused_repeat_leaves_the_one_under_way() {
        let mut harness = Harness::new();
        hold(&mut harness);
        invite(&mut harness, TEA_REPEAT);
        harness.set_players(2);

        assert_eq!(invite(&mut harness, TEA_REPEAT), Retcode::FAIL);

        assert!(harness.book().quest(PAGE_STORY).is_some());
    }

    #[test]
    fn a_cancelled_invitation_drops_its_quest_and_keeps_the_wait() {
        let mut harness = Harness::new();
        invite(&mut harness, TEA_PARTY);

        assert_eq!(cancel(&mut harness, TEA_PARTY), Retcode::SUCC);

        assert!(harness.book().quest(PAGE_QUEST).is_none());
        let info = last_info(&mut harness);
        assert!(info.finished_id_list.is_empty());
        assert_ne!(info.next_invite_time, 0);
        assert_eq!(cancel(&mut harness, TEA_PARTY), Retcode::FAIL);
        assert_eq!(invite(&mut harness, TEA_PARTY), Retcode::FAIL);
    }

    #[test]
    fn a_party_starts_only_from_an_invitation_and_a_relog_keeps_its_step() {
        let mut harness = Harness::new();
        harness.login();
        let uninvited = harness.book().quest(PAGE_QUEST).is_some();
        invite(&mut harness, TEA_PARTY);

        harness.login();

        assert!(!uninvited);
        assert!(harness.book().quest(PAGE_QUEST).is_some());
    }
}
