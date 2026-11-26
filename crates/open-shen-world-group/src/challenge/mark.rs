//! Official `LuaMarkedChallengeEvent`: a marked challenge's time or gather count for activities.

use open_shen_ecs::prelude::*;
use open_shen_types::{GroupId, Uid};
use tracing::debug;

use crate::challenge::cond::Cond;
use crate::challenge::{Challenge, FinishReason, group_id, left_time_s, scene_ms};
use crate::consts::EventType;

/// Official `data::ChallengeEventMarkType`, the codes of the Lua `ChallengeEventMarkType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventMark {
    FlightTime,
    FlightGatherPoint,
    SprintBoatTime,
    SprintBoatGatherPoint,
}

impl EventMark {
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::FlightTime),
            2 => Some(Self::FlightGatherPoint),
            3 => Some(Self::SprintBoatTime),
            4 => Some(Self::SprintBoatGatherPoint),
            _ => None,
        }
    }

    const fn is_time(self) -> bool {
        matches!(self, Self::FlightTime | Self::SprintBoatTime)
    }
}

/// To the world owner's activities; official flight and sprint boat listen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChallengeMarked {
    pub owner: Uid,
    pub group_id: GroupId,
    pub mark: EventMark,
    pub value: u32,
    pub limit: u32,
    pub success: bool,
    pub reason: FinishReason,
}

impl Event for ChallengeMarked {}

/// What raised the marked event; only a finish carries a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MarkedBy {
    /// `SetChallengeEventMark`, where official skips the time marks.
    Init,
    Trigger,
    Finish {
        success: bool,
        reason: FinishReason,
    },
}

/// Official `tryTriggerMarkedEvent`; nothing for mark 0, an unknown mark or a missing owner.
pub(super) fn raise(world: &mut World, group: Entity, challenge: &Challenge, by: MarkedBy) {
    let Some(mark) = EventMark::from_code(challenge.event_mark) else {
        return;
    };
    if by == MarkedBy::Init && mark.is_time() {
        return;
    }
    let Some(group_id) = group_id(world, group) else {
        return;
    };
    let owner = world.resource::<WorldOwner>().uid;
    if world.resource::<PlayerIndex>().get(owner).is_none() {
        debug!(
            "marked challenge {} of group {group}: no owner",
            challenge.index.0
        );
        return;
    }

    let left_s = left_time_s(world, group, challenge, scene_ms(world, group));
    let (value, limit) = values(mark, &challenge.conds, left_s);
    let (success, reason) = match by {
        MarkedBy::Finish { success, reason } => (success, reason),
        MarkedBy::Init | MarkedBy::Trigger => (false, FinishReason::None),
    };
    let marked = ChallengeMarked {
        owner,
        group_id,
        mark,
        value,
        limit,
        success,
        reason,
    };
    emit(world, marked);
}

/// The event's value and limit: the seconds left for a time mark, else the gather trigger's count.
fn values(mark: EventMark, conds: &[Cond], left_s: u32) -> (u32, u32) {
    if mark.is_time() {
        return (left_s, 0);
    }
    let gathered = EventType::AnyGadgetDie.code();
    conds
        .iter()
        .rev()
        .find_map(|cond| cond.fire_count_and_limit(gathered))
        .unwrap_or((0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::challenge::cond::InitCx;
    use crate::challenge::kind::{CondKind, CondSpec};
    use crate::consts::CHALLENGE_EVENT_MARK_TYPE;

    fn trigger(event: EventType, limit: u32, fired: u32) -> Cond {
        let spec = CondSpec {
            kind: CondKind::Trigger,
            param_index: 1,
            params: vec![event.code(), 0, limit, 1, fired],
        };
        let cx = InitCx {
            now_ms: 0,
            is_child: false,
            guarded_hp: None,
        };
        Cond::new(&spec, cx).unwrap()
    }

    #[test]
    fn marks_match_the_lua_table_codes() {
        let named: Vec<(u32, Option<EventMark>)> = CHALLENGE_EVENT_MARK_TYPE
            .members
            .iter()
            .map(|(_, code)| {
                let code = u32::try_from(*code).unwrap();
                (code, EventMark::from_code(code))
            })
            .collect();

        assert_eq!(
            named,
            [
                (0, None),
                (1, Some(EventMark::FlightTime)),
                (2, Some(EventMark::FlightGatherPoint)),
                (3, Some(EventMark::SprintBoatTime)),
                (4, Some(EventMark::SprintBoatGatherPoint)),
            ]
        );
        assert_eq!(EventMark::from_code(5), None);
    }

    #[test]
    fn a_time_mark_carries_the_seconds_left_and_no_limit() {
        let conds = [trigger(EventType::AnyGadgetDie, 5, 2)];

        assert_eq!(values(EventMark::FlightTime, &conds, 42), (42, 0));
        assert_eq!(values(EventMark::SprintBoatTime, &conds, 7), (7, 0));
    }

    #[test]
    fn a_gather_mark_carries_the_last_gadget_die_trigger_count_and_limit() {
        let conds = [
            trigger(EventType::AnyGadgetDie, 5, 2),
            trigger(EventType::AnyMonsterDie, 9, 3),
            trigger(EventType::AnyGadgetDie, 8, 4),
        ];

        assert_eq!(values(EventMark::FlightGatherPoint, &conds, 42), (4, 8));
        assert_eq!(
            values(EventMark::SprintBoatGatherPoint, &conds[1..2], 42),
            (0, 0)
        );
    }
}
