//! "Owner asks, the world's guests reply before a deadline", as a draft runs both its rounds.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{Retcode, Uid, UnixMillis};

use crate::draft;
use crate::match_state::MatchReply;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteFlow {
    pub owner: Uid,
    /// `None`: not answered yet.
    pub guests: BTreeMap<Uid, Option<MatchReply>>,
    pub deadline: UnixMillis,
    pub timer: Option<TimerId>,
}

/// Settled once every guest answered, as official `onGuestReplyDraftInvite` counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteOutcome {
    Pending,
    AllAgreed,
    /// The first guest that refused.
    Refused(Uid),
    TimedOut,
}

impl InviteFlow {
    pub fn new(owner: Uid, guests: impl IntoIterator<Item = Uid>, deadline: UnixMillis) -> Self {
        Self {
            owner,
            guests: guests.into_iter().map(|guest| (guest, None)).collect(),
            deadline,
            timer: None,
        }
    }

    /// `FAIL` for a uid that is no guest or already answered.
    pub fn reply(&mut self, guest: Uid, reply: MatchReply) -> Result<InviteOutcome, Retcode> {
        let answer = self.guests.get_mut(&guest).ok_or(Retcode::FAIL)?;
        if answer.is_some() {
            return Err(Retcode::FAIL);
        }
        *answer = Some(reply);

        Ok(self.outcome())
    }

    /// A guest leaving refuses, whatever it answered before (agent); `None` for no guest.
    pub fn leave(&mut self, guest: Uid) -> Option<InviteOutcome> {
        *self.guests.get_mut(&guest)? = Some(MatchReply::Refuse);
        Some(self.outcome())
    }

    pub fn expire(&self) -> InviteOutcome {
        match self.outcome() {
            InviteOutcome::Pending => InviteOutcome::TimedOut,
            settled => settled,
        }
    }

    pub fn outcome(&self) -> InviteOutcome {
        let mut refused = None;
        for (&guest, answer) in &self.guests {
            match answer {
                None => return InviteOutcome::Pending,
                Some(MatchReply::Refuse) => {
                    refused.get_or_insert(guest);
                }
                Some(MatchReply::Agree) => {}
            }
        }
        refused.map_or(InviteOutcome::AllAgreed, InviteOutcome::Refused)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Invite,
    TwiceConfirm,
}

/// On the owner's entity while a flow runs; runtime only.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct ActiveInvite {
    /// The draft id.
    pub id: u32,
    pub stage: Stage,
    pub flow: InviteFlow,
}

/// Starts `invite` on `owner`, timing it out at its deadline.
pub(crate) fn start(world: &mut World, owner: Entity, mut invite: ActiveInvite) {
    let now = world.resource::<WallClock>().now();
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: invite.flow.deadline.saturating_since(now),
        repeat: Repeat::Once,
        owner,
        callback: on_deadline,
        payload: 0,
    };
    if let Ok(timer) = schedule(world, spec) {
        invite.flow.timer = Some(timer);
    }
    world.entity_mut(owner).insert(invite);
}

/// Ends the owner's flow and its timer.
pub(crate) fn finish(world: &mut World, owner: Entity) -> Option<ActiveInvite> {
    let invite = world.entity_mut(owner).take::<ActiveInvite>()?;
    if let Some(timer) = invite.flow.timer {
        cancel(world, timer);
    }
    Some(invite)
}

/// The owner of the flow a guest of this world answers, through the world's host.
pub(crate) fn owner_of(world: &World, host: Option<Uid>) -> Option<Entity> {
    let owner = world.resource::<PlayerIndex>().get(host?)?;
    world.get::<ActiveInvite>(owner).map(|_| owner)
}

fn on_deadline(world: &mut World, fired: Fired) {
    let Some(invite) = world.get::<ActiveInvite>(fired.owner) else {
        return;
    };
    if invite.flow.timer != Some(fired.id) {
        return;
    }

    let outcome = invite.flow.expire();
    settle(world, fired.owner, outcome);
}

/// A guest leaving the world refuses its open invite.
pub(crate) fn on_guest_left(world: &mut World, host: Uid, guest: Uid) {
    let Some(owner) = owner_of(world, Some(host)) else {
        return;
    };
    let mut invite = world
        .get_mut::<ActiveInvite>(owner)
        .expect("owner_of found the invite");
    let Some(outcome) = invite.flow.leave(guest) else {
        return;
    };

    settle(world, owner, outcome);
}

pub(crate) fn settle(world: &mut World, owner: Entity, outcome: InviteOutcome) {
    if outcome != InviteOutcome::Pending {
        draft::on_outcome(world, owner, outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: Uid = Uid(10001);
    const FIRST: Uid = Uid(20001);
    const SECOND: Uid = Uid(20002);

    fn flow() -> InviteFlow {
        InviteFlow::new(OWNER, [FIRST, SECOND], UnixMillis(1_000))
    }

    #[test]
    fn all_guests_agreeing_completes_the_flow() {
        let mut flow = flow();

        assert_eq!(
            flow.reply(FIRST, MatchReply::Agree),
            Ok(InviteOutcome::Pending)
        );

        assert_eq!(
            flow.reply(SECOND, MatchReply::Agree),
            Ok(InviteOutcome::AllAgreed)
        );
    }

    #[test]
    fn one_refusal_fails_the_flow_once_every_guest_answered() {
        let mut flow = flow();

        assert_eq!(
            flow.reply(FIRST, MatchReply::Refuse),
            Ok(InviteOutcome::Pending)
        );

        assert_eq!(
            flow.reply(SECOND, MatchReply::Agree),
            Ok(InviteOutcome::Refused(FIRST))
        );
    }

    #[test]
    fn a_reply_from_a_non_guest_or_a_second_reply_is_refused() {
        let mut flow = flow();
        flow.reply(FIRST, MatchReply::Agree).unwrap();

        assert_eq!(flow.reply(OWNER, MatchReply::Agree), Err(Retcode::FAIL));
        assert_eq!(flow.reply(FIRST, MatchReply::Refuse), Err(Retcode::FAIL));
    }

    #[test]
    fn a_guest_leaving_after_agreeing_turns_its_answer_into_a_refusal() {
        let mut flow = flow();
        flow.reply(FIRST, MatchReply::Agree).unwrap();
        flow.reply(SECOND, MatchReply::Agree).unwrap();

        assert_eq!(flow.leave(FIRST), Some(InviteOutcome::Refused(FIRST)));
        assert_eq!(flow.leave(OWNER), None);
    }

    #[test]
    fn the_deadline_times_the_flow_out() {
        let mut flow = flow();
        flow.reply(FIRST, MatchReply::Agree).unwrap();

        assert_eq!(flow.expire(), InviteOutcome::TimedOut);
    }

    #[test]
    fn a_flow_with_no_guests_is_agreed_at_once() {
        let flow = InviteFlow::new(OWNER, [], UnixMillis(1_000));

        assert_eq!(flow.outcome(), InviteOutcome::AllAgreed);
    }
}
