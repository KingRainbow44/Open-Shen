use std::time::Instant;

use open_shen_transport::ServerId;
use open_shen_transport::proto::{
    MatchAgreed, MatchDismissed, MatchGuestAgreed, MatchGuestOffered, MatchHost, MatchKindBin,
    MatchPlayerInfo, MatchRemoveReason, MatchRemoved, MatchRequeued, MatchResultNotify,
    MatchTeamConfirm, MatchTeamFormed, match_result_notify,
};
use open_shen_types::{DungeonId, Uid, UnixMillis};

use super::pool::{MatchEffect, RemoveReason};
use super::unit::{MatchKind, MatchPlayer};

impl MatchKind {
    pub(super) fn from_bin(kind: MatchKindBin, target: u32) -> Option<Self> {
        let kind = match kind {
            MatchKindBin::DUNGEON => Self::Dungeon(DungeonId(target)),
            MatchKindBin::MP_PLAY => Self::MpPlay(target),
            MatchKindBin::GENERAL => Self::General(target),
            MatchKindBin::GCG => Self::Gcg(target),
            _ => return None,
        };

        Some(kind)
    }
}

impl RemoveReason {
    pub(super) fn from_bin(reason: MatchRemoveReason) -> Option<Self> {
        let reason = match reason {
            MatchRemoveReason::CANCELLED => Self::Cancelled,
            MatchRemoveReason::LOGOUT => Self::Logout,
            MatchRemoveReason::INTERRUPTED => Self::Interrupted,
            MatchRemoveReason::REFUSED => Self::Refused,
            MatchRemoveReason::CONFIRM_TIMEOUT => Self::ConfirmTimeout,
            MatchRemoveReason::FINISHED => Self::Finished,
            MatchRemoveReason::TIMEOUT => Self::Timeout,
            MatchRemoveReason::FAILED => Self::Failed,
            MatchRemoveReason::TRANSFERRED => Self::Transferred,
            _ => return None,
        };

        Some(reason)
    }

    fn to_bin(self) -> MatchRemoveReason {
        match self {
            Self::Cancelled => MatchRemoveReason::CANCELLED,
            Self::Logout => MatchRemoveReason::LOGOUT,
            Self::Interrupted => MatchRemoveReason::INTERRUPTED,
            Self::Refused => MatchRemoveReason::REFUSED,
            Self::ConfirmTimeout => MatchRemoveReason::CONFIRM_TIMEOUT,
            Self::Finished => MatchRemoveReason::FINISHED,
            Self::Timeout => MatchRemoveReason::TIMEOUT,
            Self::Failed => MatchRemoveReason::FAILED,
            Self::Transferred => MatchRemoveReason::TRANSFERRED,
        }
    }
}

impl MatchPlayer {
    /// `game` is the envelope sender, the game the player is on.
    pub(super) fn from_bin(info: MatchPlayerInfo, game: ServerId) -> Self {
        Self {
            uid: Uid(info.uid),
            game,
            nickname: info.nickname,
            level: info.level,
            world_level: info.world_level,
            name_card_id: info.name_card_id,
            signature: info.signature,
            head_avatar_id: info.head_avatar_id,
            head_costume_id: info.head_costume_id,
            blacklist: info.blacklist.into_iter().map(Uid).collect(),
            hider_count: info.hide_and_seek_hider_count,
        }
    }

    /// For the confirm prompt's player list; the blacklist stays in multi.
    fn to_bin(&self) -> MatchPlayerInfo {
        MatchPlayerInfo {
            uid: self.uid.0,
            nickname: self.nickname.clone(),
            level: self.level,
            world_level: self.world_level,
            name_card_id: self.name_card_id,
            signature: self.signature.clone(),
            head_avatar_id: self.head_avatar_id,
            head_costume_id: self.head_costume_id,
            hide_and_seek_hider_count: self.hider_count,
            ..MatchPlayerInfo::default()
        }
    }
}

/// The wall clock reading of `at`, for the client's confirm deadlines.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clock {
    pub(super) now: Instant,
    pub(super) unix: UnixMillis,
}

impl Clock {
    fn unix_ms(self, at: Instant) -> u64 {
        let ahead = at.saturating_duration_since(self.now);
        self.unix.saturating_add(ahead).0
    }
}

/// One notify per player the effect concerns; `Started` answers the add instead.
pub(super) fn notifies(
    effect: &MatchEffect,
    kind: MatchKind,
    clock: Clock,
) -> Vec<MatchResultNotify> {
    use match_result_notify::Event;

    let each = |uids: &[Uid], event: Event| -> Vec<(Uid, Event)> {
        uids.iter().map(|&uid| (uid, event.clone())).collect()
    };
    let addressed = match effect {
        MatchEffect::Started { .. } => Vec::new(),
        MatchEffect::Host { host } => vec![(*host, Event::Host(MatchHost::default()))],
        MatchEffect::GuestOffered {
            guest,
            host,
            deadline,
        } => {
            let offered = MatchGuestOffered {
                host_uid: host.0,
                deadline_ms: clock.unix_ms(*deadline),
                ..MatchGuestOffered::default()
            };
            vec![(*guest, Event::Offered(offered))]
        }
        MatchEffect::GuestAgreed { guest, host } => {
            let agreed = MatchGuestAgreed {
                host_uid: host.0,
                guest_uid: guest.0,
                ..MatchGuestAgreed::default()
            };
            each(&[*guest, *host], Event::GuestAgreed(agreed))
        }
        MatchEffect::TeamConfirm {
            team,
            members,
            deadline,
            param,
            ai_seat,
        } => {
            let confirm = MatchTeamConfirm {
                team_id: team.0.get(),
                match_id: kind.target(),
                deadline_ms: clock.unix_ms(*deadline),
                members: members.iter().map(MatchPlayer::to_bin).collect(),
                param: *param,
                ai_seat: *ai_seat,
                ..MatchTeamConfirm::default()
            };
            let uids: Vec<Uid> = members.iter().map(|member| member.uid).collect();
            each(&uids, Event::TeamConfirm(confirm))
        }
        MatchEffect::Agreed { team, uids, agreed } => {
            let agreed = MatchAgreed {
                team_id: team.0.get(),
                agreed: agreed.iter().map(|uid| uid.0).collect(),
                ..MatchAgreed::default()
            };
            each(uids, Event::Agreed(agreed))
        }
        MatchEffect::Dismissed {
            team,
            uids,
            reason,
            requeued,
        } => {
            let dismissed = |requeued| MatchDismissed {
                team_id: team.0.get(),
                reason: reason.to_bin(),
                uids: uids.iter().map(|uid| uid.0).collect(),
                requeued,
                ..MatchDismissed::default()
            };
            let mut addressed = each(uids, Event::Dismissed(dismissed(false)));
            addressed.extend(each(requeued, Event::Dismissed(dismissed(true))));
            addressed
        }
        MatchEffect::TeamFormed { team, members, .. } => {
            let formed = MatchTeamFormed {
                team_id: team.0.get(),
                members: members.iter().map(|uid| uid.0).collect(),
                ..MatchTeamFormed::default()
            };
            each(members, Event::Formed(formed))
        }
        MatchEffect::Removed { uids, reason } => {
            let removed = MatchRemoved {
                reason: reason.to_bin(),
                ..MatchRemoved::default()
            };
            each(uids, Event::Removed(removed))
        }
        MatchEffect::Requeued { uids } => each(uids, Event::Requeued(MatchRequeued::default())),
    };

    let notify = |(uid, event): (Uid, Event)| MatchResultNotify {
        uid: uid.0,
        event: Some(event),
        ..MatchResultNotify::default()
    };
    addressed.into_iter().map(notify).collect()
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;
    use crate::matching::pool::TeamId;

    #[test]
    fn a_card_game_ai_team_confirm_carries_the_ai_seat_on_the_wire() {
        let now = Instant::now();
        let player = MatchPlayer {
            uid: Uid(1),
            game: ServerId::new(4).unwrap(),
            nickname: "p1".to_owned(),
            level: 40,
            world_level: 5,
            name_card_id: 210001,
            signature: String::new(),
            head_avatar_id: 10000007,
            head_costume_id: 0,
            blacklist: Vec::new(),
            hider_count: 0,
        };
        let effect = MatchEffect::TeamConfirm {
            team: TeamId(NonZeroU32::new(3).unwrap()),
            members: vec![player],
            deadline: now,
            param: 0,
            ai_seat: true,
        };
        let clock = Clock {
            now,
            unix: UnixMillis(1_700_000_000_000),
        };

        let sent = notifies(&effect, MatchKind::Gcg(104), clock);

        let Some(match_result_notify::Event::TeamConfirm(confirm)) = &sent[0].event else {
            panic!("expected a team confirm, got {sent:?}");
        };
        assert!(confirm.ai_seat);
        assert_eq!(confirm.match_id, 104);
    }
}
