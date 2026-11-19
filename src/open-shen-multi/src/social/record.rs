use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::{Retcode, Uid, UnixMillis};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SocialRecord {
    pub(crate) friends: BTreeMap<Uid, Friendship>,
    /// Who asked this player, and when.
    pub(crate) asks_in: BTreeMap<Uid, UnixMillis>,
    pub(crate) blacklist: BTreeSet<Uid>,
    pub(crate) chat_peers: BTreeSet<Uid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Friendship {
    pub(crate) since: UnixMillis,
    pub(crate) remark: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SocialLimits {
    pub(crate) max_friends: usize,
    pub(crate) max_asks: usize,
    pub(crate) max_blacklist: usize,
    pub(crate) friend_caps_at_ask: bool,
}

/// One record's part of a pair operation; a resend goes through `apply_resent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Half {
    /// The asker: checks only.
    Ask,
    /// The target keeps the ask.
    Asked {
        at: UnixMillis,
    },
    /// The target says yes.
    Accept {
        at: UnixMillis,
    },
    /// The asker hears yes.
    Accepted {
        at: UnixMillis,
    },
    Reject,
    Delete,
    Deleted,
    Block,
    Blocked,
    ChatPeer,
}

/// What a half did to its record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    Unchanged,
    Changed,
    /// Changed, and a friendship was among what went.
    Unfriended,
}

#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum SocialError {
    #[error("cannot target yourself")]
    SelfTarget,
    #[error("no such player")]
    NoSuchPlayer,
    #[error("already friends")]
    AlreadyFriends,
    #[error("target is in your blacklist")]
    TargetBlocked,
    #[error("you are in the target's blacklist")]
    BlockedByTarget,
    #[error("already asked that player")]
    AlreadyAsked,
    #[error("your friend list is full")]
    OwnListFull,
    #[error("target's friend list is full")]
    TargetListFull,
    #[error("target has too many pending requests")]
    TargetAsksFull,
    #[error("no request from that player")]
    NoRequest,
    #[error("not friends")]
    NotFriends,
    #[error("your blacklist is full")]
    BlacklistFull,
    #[error("already in your blacklist")]
    AlreadyBlocked,
}

impl SocialError {
    const ALL: [Self; 13] = [
        Self::SelfTarget,
        Self::NoSuchPlayer,
        Self::AlreadyFriends,
        Self::TargetBlocked,
        Self::BlockedByTarget,
        Self::AlreadyAsked,
        Self::OwnListFull,
        Self::TargetListFull,
        Self::TargetAsksFull,
        Self::NoRequest,
        Self::NotFriends,
        Self::BlacklistFull,
        Self::AlreadyBlocked,
    ];

    /// 066's table; the game hands it to the client as is.
    pub(crate) const fn retcode(self) -> Retcode {
        match self {
            Self::SelfTarget => Retcode::CANNOT_ADD_SELF_FRIEND,
            Self::NoSuchPlayer => Retcode::PLAYER_NOT_EXIST,
            Self::AlreadyFriends => Retcode::PLAYER_ALREADY_IS_FRIEND,
            Self::TargetBlocked => Retcode::BLACKLIST_PLAYER_CANNOT_ADD_FRIEND,
            Self::BlockedByTarget => Retcode::IN_TARGET_BLACKLIST,
            Self::AlreadyAsked => Retcode::ALREADY_SENT_ADD_REQUEST,
            Self::OwnListFull => Retcode::FRIEND_COUNT_EXCEEDED,
            Self::TargetListFull => Retcode::TARGET_FRIEND_COUNT_EXCEED,
            Self::TargetAsksFull => Retcode::ASK_FRIEND_LIST_FULL,
            Self::NoRequest => Retcode::PLAYER_NOT_ASK_FRIEND,
            Self::NotFriends => Retcode::NOT_FRIEND,
            Self::BlacklistFull => Retcode::PLAYER_BLACKLIST_FULL,
            Self::AlreadyBlocked => Retcode::ALREADY_IN_BLACKLIST,
        }
    }

    pub(crate) fn from_retcode(retcode: Retcode) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|error| error.retcode() == retcode)
    }
}

impl SocialRecord {
    /// Checks `half` against this record, then edits it; `other` is the pair's other uid.
    pub(crate) fn apply(
        &mut self,
        other: Uid,
        half: Half,
        limits: &SocialLimits,
    ) -> Result<Applied, SocialError> {
        match half {
            Half::Ask => self.check_ask(other, limits),
            Half::Asked { at } => self.take_ask(other, at, limits),
            Half::Accept { at } => {
                if self.friends.contains_key(&other) {
                    return Err(SocialError::AlreadyFriends);
                }
                if !self.asks_in.contains_key(&other) {
                    return Err(SocialError::NoRequest);
                }
                self.befriend(other, at, limits, SocialError::OwnListFull)
            }
            Half::Accepted { at } => self.befriend(other, at, limits, SocialError::TargetListFull),
            Half::Reject => match self.asks_in.remove(&other) {
                Some(_) => Ok(Applied::Changed),
                None => Err(SocialError::NoRequest),
            },
            Half::Delete if !self.friends.contains_key(&other) => Err(SocialError::NotFriends),
            Half::Delete | Half::Deleted => Ok(self.drop_pair(other)),
            Half::Block => self.block(other, limits),
            Half::Blocked => Ok(self.drop_pair(other)),
            Half::ChatPeer => Ok(changed(self.chat_peers.insert(other))),
        }
    }

    /// A resent half already in force answers as its applied first try did and edits nothing.
    pub(crate) fn apply_resent(
        &mut self,
        other: Uid,
        half: Half,
        limits: &SocialLimits,
    ) -> Result<Applied, SocialError> {
        let in_force = match half {
            Half::Asked { at } => self.asks_in.get(&other) == Some(&at),
            Half::Accept { at } => self
                .friends
                .get(&other)
                .is_some_and(|friendship| friendship.since == at),
            Half::Reject => !self.asks_in.contains_key(&other),
            Half::Delete => !self.friends.contains_key(&other),
            Half::Block => self.blacklist.contains(&other),
            _ => false,
        };

        match (in_force, half) {
            (false, _) => self.apply(other, half, limits),
            (true, Half::Delete) => Ok(Applied::Unfriended),
            (true, _) => Ok(Applied::Changed),
        }
    }

    pub(crate) fn set_remark(&mut self, other: Uid, remark: String) -> Result<bool, SocialError> {
        let Some(friendship) = self.friends.get_mut(&other) else {
            return Err(SocialError::NotFriends);
        };
        if friendship.remark == remark {
            return Ok(false);
        }

        friendship.remark = remark;

        Ok(true)
    }

    pub(crate) fn unblock(&mut self, other: Uid) -> bool {
        self.blacklist.remove(&other)
    }

    fn check_ask(&self, other: Uid, limits: &SocialLimits) -> Result<Applied, SocialError> {
        if self.friends.contains_key(&other) {
            return Err(SocialError::AlreadyFriends);
        }
        if self.blacklist.contains(&other) {
            return Err(SocialError::TargetBlocked);
        }
        if limits.friend_caps_at_ask && self.friends.len() >= limits.max_friends {
            return Err(SocialError::OwnListFull);
        }

        Ok(Applied::Unchanged)
    }

    /// Official 3.4's order: the target's blacklist, its ask cap, then a repeat ask.
    fn take_ask(
        &mut self,
        other: Uid,
        at: UnixMillis,
        limits: &SocialLimits,
    ) -> Result<Applied, SocialError> {
        if self.blacklist.contains(&other) {
            return Err(SocialError::BlockedByTarget);
        }
        if self.friends.contains_key(&other) {
            return Err(SocialError::AlreadyFriends);
        }
        if limits.friend_caps_at_ask && self.friends.len() >= limits.max_friends {
            return Err(SocialError::TargetListFull);
        }
        if self.asks_in.len() >= limits.max_asks {
            return Err(SocialError::TargetAsksFull);
        }
        if self.asks_in.contains_key(&other) {
            return Err(SocialError::AlreadyAsked);
        }

        self.asks_in.insert(other, at);

        Ok(Applied::Changed)
    }

    /// An existing friendship is a resend of this half, not a refusal.
    fn befriend(
        &mut self,
        other: Uid,
        at: UnixMillis,
        limits: &SocialLimits,
        full: SocialError,
    ) -> Result<Applied, SocialError> {
        if self.friends.contains_key(&other) {
            return Ok(changed(self.asks_in.remove(&other).is_some()));
        }
        if self.friends.len() >= limits.max_friends {
            return Err(full);
        }

        self.asks_in.remove(&other);
        let friendship = Friendship {
            since: at,
            remark: String::new(),
        };
        self.friends.insert(other, friendship);

        Ok(Applied::Changed)
    }

    /// A full blacklist is checked before a repeat block, as official 3.4 does.
    fn block(&mut self, other: Uid, limits: &SocialLimits) -> Result<Applied, SocialError> {
        if self.blacklist.len() >= limits.max_blacklist {
            return Err(SocialError::BlacklistFull);
        }
        if self.blacklist.contains(&other) {
            return Err(SocialError::AlreadyBlocked);
        }

        let applied = self.drop_pair(other);
        self.blacklist.insert(other);

        Ok(match applied {
            Applied::Unfriended => Applied::Unfriended,
            _ => Applied::Changed,
        })
    }

    /// Drops the friendship and the ask from `other`.
    fn drop_pair(&mut self, other: Uid) -> Applied {
        let unfriended = self.friends.remove(&other).is_some();
        let unasked = self.asks_in.remove(&other).is_some();
        match (unfriended, unasked) {
            (true, _) => Applied::Unfriended,
            (false, true) => Applied::Changed,
            (false, false) => Applied::Unchanged,
        }
    }
}

fn changed(changed: bool) -> Applied {
    if changed {
        Applied::Changed
    } else {
        Applied::Unchanged
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: SocialLimits = SocialLimits {
        max_friends: 2,
        max_asks: 2,
        max_blacklist: 2,
        friend_caps_at_ask: false,
    };
    const AT: UnixMillis = UnixMillis(1000);
    const A: Uid = Uid(1);
    const B: Uid = Uid(2);

    fn friends_with(uids: &[u32]) -> SocialRecord {
        let mut record = SocialRecord::default();
        for &uid in uids {
            let friendship = Friendship {
                since: AT,
                remark: String::new(),
            };
            record.friends.insert(Uid(uid), friendship);
        }
        record
    }

    /// Runs both halves as the service does: the first, then the second, nothing on a refusal.
    fn pair(
        (first, first_half): (&mut SocialRecord, Half),
        (second, second_half): (&mut SocialRecord, Half),
        (first_uid, second_uid): (Uid, Uid),
    ) -> Result<(Applied, Applied), SocialError> {
        let (mut first_copy, mut second_copy) = (first.clone(), second.clone());
        let first_applied = first_copy.apply(second_uid, first_half, &LIMITS)?;
        let second_applied = second_copy.apply(first_uid, second_half, &LIMITS)?;
        (*first, *second) = (first_copy, second_copy);
        Ok((first_applied, second_applied))
    }

    #[test]
    fn every_social_error_maps_to_a_distinct_retcode_and_back() {
        for error in SocialError::ALL {
            assert_eq!(SocialError::from_retcode(error.retcode()), Some(error));
        }
        assert_eq!(SocialError::from_retcode(Retcode::SUCC), None);
    }

    #[test]
    fn an_ask_is_kept_by_the_target_only() {
        let (mut asker, mut target) = (SocialRecord::default(), SocialRecord::default());
        let applied = pair(
            (&mut asker, Half::Ask),
            (&mut target, Half::Asked { at: AT }),
            (A, B),
        );
        assert_eq!(applied, Ok((Applied::Unchanged, Applied::Changed)));
        assert_eq!(asker, SocialRecord::default());
        assert_eq!(target.asks_in, BTreeMap::from([(A, AT)]));
    }

    #[test]
    fn friend_caps_refuse_an_ask_only_when_checked_at_ask() {
        let full = friends_with(&[5, 6]);
        let asked = Half::Asked { at: AT };
        assert_eq!(
            full.clone().apply(B, Half::Ask, &LIMITS),
            Ok(Applied::Unchanged)
        );
        assert_eq!(full.clone().apply(A, asked, &LIMITS), Ok(Applied::Changed));

        let caps = SocialLimits {
            friend_caps_at_ask: true,
            ..LIMITS
        };
        let own = full.clone().apply(B, Half::Ask, &caps);
        assert_eq!(own, Err(SocialError::OwnListFull));
        let target = full.clone().apply(A, asked, &caps);
        assert_eq!(target, Err(SocialError::TargetListFull));
    }

    #[test]
    fn asking_a_target_with_too_many_asks_fails_with_target_asks_full() {
        let mut target = SocialRecord::default();
        target.asks_in.extend([(Uid(5), AT), (Uid(6), AT)]);
        let refused = target.apply(A, Half::Asked { at: AT }, &LIMITS);
        assert_eq!(refused, Err(SocialError::TargetAsksFull));
    }

    #[test]
    fn asking_a_blocked_target_or_a_friend_is_refused() {
        let mut blocking = SocialRecord::default();
        blocking.blacklist.insert(B);
        let blocked = blocking.apply(B, Half::Ask, &LIMITS);
        assert_eq!(blocked, Err(SocialError::TargetBlocked));
        let friend = friends_with(&[2]).apply(B, Half::Ask, &LIMITS);
        assert_eq!(friend, Err(SocialError::AlreadyFriends));
    }

    #[test]
    fn asking_someone_who_blocked_you_is_refused_and_stores_nothing() {
        let mut target = SocialRecord::default();
        target.blacklist.insert(A);
        let before = target.clone();
        let refused = target.apply(A, Half::Asked { at: AT }, &LIMITS);
        assert_eq!(refused, Err(SocialError::BlockedByTarget));
        assert_eq!(target, before);
    }

    #[test]
    fn asking_twice_is_refused_after_the_ask_cap() {
        let mut target = SocialRecord::default();
        target.asks_in.insert(A, AT);
        let again = Half::Asked {
            at: UnixMillis(2000),
        };
        assert_eq!(
            target.apply(A, again, &LIMITS),
            Err(SocialError::AlreadyAsked)
        );

        target.asks_in.insert(Uid(5), AT);
        assert_eq!(
            target.apply(A, again, &LIMITS),
            Err(SocialError::TargetAsksFull)
        );
        assert_eq!(target.asks_in[&A], AT);
    }

    #[test]
    fn accepting_without_a_request_fails_with_no_request() {
        let (mut accepter, mut asker) = (SocialRecord::default(), SocialRecord::default());
        let refused = pair(
            (&mut accepter, Half::Accept { at: AT }),
            (&mut asker, Half::Accepted { at: AT }),
            (B, A),
        );
        assert_eq!(refused, Err(SocialError::NoRequest));
        let rejected = accepter.apply(A, Half::Reject, &LIMITS);
        assert_eq!(rejected, Err(SocialError::NoRequest));
    }

    #[test]
    fn accepting_befriends_both_sides_and_drops_asks_both_ways() {
        let (mut accepter, mut asker) = (SocialRecord::default(), SocialRecord::default());
        accepter.asks_in.insert(A, UnixMillis(1));
        asker.asks_in.insert(B, UnixMillis(2));
        let applied = pair(
            (&mut accepter, Half::Accept { at: AT }),
            (&mut asker, Half::Accepted { at: AT }),
            (B, A),
        );
        assert_eq!(applied, Ok((Applied::Changed, Applied::Changed)));
        assert_eq!(accepter, friends_with(&[1]));
        assert_eq!(asker, friends_with(&[2]));

        let again = asker.apply(B, Half::Accepted { at: AT }, &LIMITS);
        assert_eq!(again, Ok(Applied::Unchanged));
    }

    #[test]
    fn accepting_into_a_full_list_is_refused_on_the_full_side() {
        let mut accepter = friends_with(&[5, 6]);
        accepter.asks_in.insert(A, AT);
        let own = accepter.apply(A, Half::Accept { at: AT }, &LIMITS);
        assert_eq!(own, Err(SocialError::OwnListFull));
        let target = friends_with(&[5, 6]).apply(B, Half::Accepted { at: AT }, &LIMITS);
        assert_eq!(target, Err(SocialError::TargetListFull));
    }

    #[test]
    fn rejecting_drops_only_the_ask() {
        let mut accepter = SocialRecord::default();
        accepter.asks_in.insert(A, AT);
        assert_eq!(
            accepter.apply(A, Half::Reject, &LIMITS),
            Ok(Applied::Changed)
        );
        assert_eq!(accepter, SocialRecord::default());
    }

    #[test]
    fn deleting_needs_a_friendship_and_removes_both_sides() {
        let (mut a, mut b) = (friends_with(&[2]), friends_with(&[1]));
        let applied = pair((&mut a, Half::Delete), (&mut b, Half::Deleted), (A, B));
        assert_eq!(applied, Ok((Applied::Unfriended, Applied::Unfriended)));
        assert!(a.friends.is_empty() && b.friends.is_empty());

        let again = pair((&mut a, Half::Delete), (&mut b, Half::Deleted), (A, B));
        assert_eq!(again, Err(SocialError::NotFriends));
        assert_eq!(b.apply(A, Half::Deleted, &LIMITS), Ok(Applied::Unchanged));
    }

    #[test]
    fn blocking_a_friend_removes_the_friendship_on_both_sides() {
        let (mut blocker, mut blocked) = (friends_with(&[2]), friends_with(&[1]));
        blocker.asks_in.insert(B, AT);
        blocked.asks_in.insert(A, AT);
        let applied = pair(
            (&mut blocker, Half::Block),
            (&mut blocked, Half::Blocked),
            (A, B),
        );
        assert_eq!(applied, Ok((Applied::Unfriended, Applied::Unfriended)));
        assert!(blocker.friends.is_empty() && blocker.asks_in.is_empty());
        assert_eq!(blocker.blacklist, BTreeSet::from([B]));
        assert_eq!(blocked, SocialRecord::default());

        let again = pair(
            (&mut blocker, Half::Block),
            (&mut blocked, Half::Blocked),
            (A, B),
        );
        assert_eq!(again, Err(SocialError::AlreadyBlocked));
    }

    #[test]
    fn a_full_blacklist_refuses_another_block() {
        let mut blocker = SocialRecord::default();
        blocker.blacklist.extend([Uid(5), Uid(6)]);
        let refused = blocker.apply(B, Half::Block, &LIMITS);
        assert_eq!(refused, Err(SocialError::BlacklistFull));
        assert_eq!(
            blocker.apply(Uid(5), Half::Block, &LIMITS),
            Err(SocialError::BlacklistFull)
        );
    }

    #[test]
    fn a_resent_half_whose_first_try_applied_answers_as_that_try_did() {
        let mut record = SocialRecord::default();
        record.asks_in.insert(B, AT);
        let halves = [
            (A, Half::Asked { at: AT }),
            (A, Half::Accept { at: AT }),
            (A, Half::Delete),
            (B, Half::Reject),
            (B, Half::Block),
        ];
        for (other, half) in halves {
            let first = record.apply(other, half, &LIMITS);
            assert!(first.is_ok(), "{half:?} applies first");

            let before = record.clone();
            assert_eq!(record.apply_resent(other, half, &LIMITS), first);
            assert_eq!(record, before, "a resent {half:?} edits nothing");
        }
    }

    #[test]
    fn a_resent_half_not_in_force_is_checked_as_a_first_try() {
        let mut record = SocialRecord::default();
        record.asks_in.insert(A, AT);
        let later = Half::Asked {
            at: UnixMillis(2000),
        };
        let asked = record.apply_resent(A, later, &LIMITS);
        assert_eq!(asked, Err(SocialError::AlreadyAsked));

        let accepted = record.apply_resent(A, Half::Accept { at: AT }, &LIMITS);
        assert_eq!(accepted, Ok(Applied::Changed));
        let stale = Half::Accept {
            at: UnixMillis(2000),
        };
        let again = record.apply_resent(A, stale, &LIMITS);
        assert_eq!(again, Err(SocialError::AlreadyFriends));
    }

    #[test]
    fn a_chat_peer_is_added_once() {
        let mut record = SocialRecord::default();
        assert_eq!(
            record.apply(B, Half::ChatPeer, &LIMITS),
            Ok(Applied::Changed)
        );
        assert_eq!(
            record.apply(B, Half::ChatPeer, &LIMITS),
            Ok(Applied::Unchanged)
        );
        assert_eq!(record.chat_peers, BTreeSet::from([B]));
    }

    #[test]
    fn a_remark_needs_a_friendship_and_unblocking_reports_a_change() {
        let mut record = friends_with(&[2]);
        assert_eq!(record.set_remark(B, "b".into()), Ok(true));
        assert_eq!(record.set_remark(B, "b".into()), Ok(false));
        assert_eq!(record.friends[&B].remark, "b");
        let refused = record.set_remark(Uid(3), "c".into());
        assert_eq!(refused, Err(SocialError::NotFriends));

        record.blacklist.insert(Uid(3));
        assert!(record.unblock(Uid(3)));
        assert!(!record.unblock(Uid(3)));
    }
}
