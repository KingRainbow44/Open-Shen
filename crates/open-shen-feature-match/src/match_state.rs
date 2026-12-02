//! The player's match state, its targets and reasons, the info and stop notifies.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_proto::game::{
    MatchReason, MatchType, MpSettingType, PlayerMatchInfoNotify, PlayerMatchStopNotify,
};
use open_shen_types::{DungeonId, Uid, UnixMillis};
use tracing::debug;

use crate::request::{CancelMatch, MatchPlayer};
use crate::{invite, join, mp_play_battle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MatchTarget {
    Dungeon(DungeonId),
    /// `MatchExcelConfigData` id and the client's first match param, multi's draw once confirmed.
    General {
        match_id: u32,
        param: u32,
    },
    /// `MpPlayMatchExcelConfigData` id.
    MpPlay(u32),
    /// `GCGMatchExcelConfigData` id.
    Gcg {
        match_id: u32,
    },
}

impl MatchTarget {
    pub const fn match_type(self) -> MatchType {
        match self {
            Self::Dungeon(_) => MatchType::DUNGEON,
            Self::General { .. } => MatchType::GENERAL,
            Self::MpPlay(_) => MatchType::MP_PLAY,
            Self::Gcg { .. } => MatchType::GCG,
        }
    }

    /// The general or card game match id; 0 for the others, as official `match_id`.
    pub const fn match_id(self) -> u32 {
        match self {
            Self::General { match_id, .. } | Self::Gcg { match_id } => match_id,
            Self::Dungeon(_) | Self::MpPlay(_) => 0,
        }
    }

    /// `params`: the unit's, as official `match_param_vec` takes them from multi's start notify.
    pub(crate) fn info(self, params: &[u32]) -> PlayerMatchInfoNotify {
        let mut notify = PlayerMatchInfoNotify {
            match_type: self.match_type(),
            match_id: self.match_id(),
            ..PlayerMatchInfoNotify::default()
        };
        match self {
            Self::Dungeon(dungeon) => notify.dungeon_id = dungeon.0,
            Self::MpPlay(id) => notify.mp_play_id = id,
            Self::General { .. } => notify.match_param_list = params.to_vec(),
            Self::Gcg { .. } => {}
        }
        notify
    }
}

/// A player's answer to a confirm prompt or an invite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchReply {
    Agree,
    Refuse,
}

impl MatchReply {
    pub const fn from_agree(agree: bool) -> Self {
        if agree { Self::Agree } else { Self::Refuse }
    }

    pub const fn is_agree(self) -> bool {
        matches!(self, Self::Agree)
    }
}

/// Mirror of multi's `RemoveReason`; the game maps one onto the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveReason {
    Cancelled,
    Logout,
    Interrupted,
    Refused,
    ConfirmTimeout,
    Finished,
    Timeout,
    Failed,
    Transferred,
}

impl RemoveReason {
    /// Official `notifyMatchUnitRemoved`'s reasons; `Transferred` to `MP_UNAVAILABLE` is agent.
    pub const fn match_reason(self) -> MatchReason {
        match self {
            Self::Cancelled => MatchReason::PLAYER_CANCEL,
            Self::Logout | Self::Interrupted => MatchReason::INTERRUPTED,
            Self::Refused => MatchReason::PLAYER_CONFIRM,
            Self::ConfirmTimeout => MatchReason::CONFIRM_TIMEOUT,
            Self::Finished => MatchReason::FINISH,
            Self::Timeout => MatchReason::TIMEOUT,
            Self::Failed => MatchReason::FAILED,
            Self::Transferred => MatchReason::MP_UNAVAILABLE,
        }
    }
}

/// Runtime only: a loaded player is always `Idle`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub enum MatchState {
    #[default]
    Idle,
    /// Answered and sent to multi, its reply pending.
    Starting {
        target: MatchTarget,
        /// The unit's `match_param_list` sent to multi; a hide and seek start's met maps.
        params: Vec<u32>,
    },
    Queued {
        target: MatchTarget,
        params: Vec<u32>,
        begin: UnixMillis,
        estimate: Duration,
    },
    /// Dungeon and mp play: this world hosts; agreed guests are on their way.
    Hosting {
        target: MatchTarget,
        begin: UnixMillis,
        estimate: Duration,
        guests: BTreeSet<Uid>,
    },
    /// A confirm prompt is open: a guest offered to a host, or a general or card game team.
    Confirming(Confirming),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirming {
    pub target: MatchTarget,
    /// The unit's params, kept for the info notify of a rematch.
    pub params: Vec<u32>,
    /// The host a guest was offered to; `None` for a team.
    pub host: Option<Uid>,
    pub deadline: UnixMillis,
    pub reply: Option<MatchReply>,
    /// Team members whose agree was already relayed.
    pub agreed: BTreeSet<Uid>,
    /// Kept for the info notify of a rematch.
    pub estimate: Duration,
    /// A team's profiles from its confirm, host first; empty for a guest offer.
    pub members: Vec<MatchPlayer>,
}

impl MatchState {
    pub fn target(&self) -> Option<MatchTarget> {
        match self {
            Self::Idle => None,
            Self::Starting { target, .. }
            | Self::Queued { target, .. }
            | Self::Hosting { target, .. } => Some(*target),
            Self::Confirming(confirming) => Some(confirming.target),
        }
    }

    pub fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }
}

/// 032's route of 033's `PlayerJoinedWorld`, run in the host's world.
pub fn on_member_joined(world: &mut World, host: Uid, uid: Uid) {
    join::report_member(world, host, uid, true);
}

/// 032's route of 033's `PlayerLeftWorld`; a guest leaving also refuses its open invite.
pub fn on_member_left(world: &mut World, host: Uid, uid: Uid) {
    join::report_member(world, host, uid, false);
    invite::on_guest_left(world, host, uid);
}

/// Official `onDungeonCandidateTeamInviteReq`: the inviting player's match is interrupted.
pub fn on_team_started(world: &mut World, host: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(host) else {
        debug!("candidate team of {host}, who is not in this world");
        return;
    };
    let idle = world
        .get::<MatchState>(player)
        .is_none_or(MatchState::is_idle);
    if idle {
        return;
    }

    request(
        world,
        CancelMatch {
            uid: host,
            reason: RemoveReason::Interrupted,
        },
    );
}

/// Official `broadcastPlayerMatchInfoNotify`, to every player of the world.
pub(crate) fn broadcast_info(world: &mut World, player: Entity) {
    let Some(notify) = info_notify(world, player) else {
        return;
    };
    send(world, Recipient::World { except: None }, notify);
}

fn info_notify(world: &World, player: Entity) -> Option<PlayerMatchInfoNotify> {
    let (target, params, begin, estimate, host) = match world.get::<MatchState>(player)? {
        MatchState::Idle | MatchState::Starting { .. } | MatchState::Confirming(_) => return None,
        MatchState::Queued {
            target,
            params,
            begin,
            estimate,
        } => (*target, params.as_slice(), *begin, *estimate, None),
        MatchState::Hosting {
            target,
            begin,
            estimate,
            ..
        } => (
            *target,
            &[][..],
            *begin,
            *estimate,
            world.get::<PlayerUid>(player),
        ),
    };

    Some(PlayerMatchInfoNotify {
        host_uid: host.map_or(0, |uid| uid.0.0),
        match_begin_time: secs(begin),
        estimate_match_cost_time: estimate.as_secs() as u32,
        ..target.info(params)
    })
}

/// Official `clearMatchInfo`: `Idle`, the stop to the others of the world, enter after apply.
pub(crate) fn stop(world: &mut World, player: Entity, reason: MatchReason) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let Some(mut state) = world.get_mut::<MatchState>(player) else {
        return;
    };
    if state.is_idle() {
        return;
    }
    let target = state.target();
    *state = MatchState::Idle;

    join::stop_sync(world, player);
    let notify = PlayerMatchStopNotify {
        reason,
        host_uid: uid.0,
        ..PlayerMatchStopNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);
    set_enter_setting(world, player, MpSettingType::ENTER_AFTER_APPLY);
    if let Some(MatchTarget::MpPlay(play_id)) = target
        && reason != MatchReason::FINISH
    {
        mp_play_battle::revert_middle_state(world, player, play_id);
    }
}

/// A match ended by a join or a formed general team: `Idle`, no stop, closed again.
pub(crate) fn finish_matched(world: &mut World, player: Entity) {
    join::stop_sync(world, player);
    world.entity_mut(player).insert(MatchState::Idle);
    set_enter_setting(world, player, MpSettingType::ENTER_AFTER_APPLY);
}

pub(crate) fn set_enter_setting(world: &mut World, player: Entity, setting: MpSettingType) {
    set_prop(
        world,
        player,
        PlayerProp::MpSettingType,
        i64::from(setting.0),
    );
}

pub(crate) fn secs(at: UnixMillis) -> u32 {
    (at.0 / 1000) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn removed_maps_every_remove_reason_to_its_match_reason() {
        let pairs = [
            (RemoveReason::Cancelled, MatchReason::PLAYER_CANCEL),
            (RemoveReason::Logout, MatchReason::INTERRUPTED),
            (RemoveReason::Interrupted, MatchReason::INTERRUPTED),
            (RemoveReason::Refused, MatchReason::PLAYER_CONFIRM),
            (RemoveReason::ConfirmTimeout, MatchReason::CONFIRM_TIMEOUT),
            (RemoveReason::Finished, MatchReason::FINISH),
            (RemoveReason::Timeout, MatchReason::TIMEOUT),
            (RemoveReason::Failed, MatchReason::FAILED),
            (RemoveReason::Transferred, MatchReason::MP_UNAVAILABLE),
        ];

        for (reason, expected) in pairs {
            assert_eq!(reason.match_reason(), expected, "{reason:?}");
        }
    }

    #[test]
    fn a_target_fills_its_own_id_field_of_the_info_notify() {
        let dungeon = MatchTarget::Dungeon(DungeonId(5101)).info(&[]);
        let general = MatchTarget::General {
            match_id: 7,
            param: 3,
        }
        .info(&[1_001_039, 1_001_040]);

        assert_eq!((dungeon.dungeon_id, dungeon.match_id), (5101, 0));
        assert_eq!(dungeon.match_type, MatchType::DUNGEON);
        let params = vec![1_001_039, 1_001_040];
        assert_eq!((general.match_id, general.match_param_list), (7, params));
    }

    #[test]
    fn a_stop_tells_the_world_and_sets_enter_after_apply() {
        let mut harness = Harness::host_with_guest();
        harness.set_state(queued(DUNGEON));

        stop(&mut harness.world, harness.host, MatchReason::FINISH);
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let stops = harness.sent_of::<PlayerMatchStopNotify>();
        assert_eq!(stops.len(), 1);
        assert_eq!(
            (stops[0].reason, stops[0].host_uid),
            (MatchReason::FINISH, HOST.0)
        );
        assert_eq!(harness.enter_setting(), MpSettingType::ENTER_AFTER_APPLY);
    }
}
