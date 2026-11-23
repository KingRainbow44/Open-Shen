//! Accept conds on feature-activity's records: cond states and schedule ends.

use open_shen_resources::QuestCond;

use crate::cond::CondCx;
use crate::reads::WorldReads;

/// `QUEST_COND_ACTIVITY_COND`'s `params[1]` asking for a met cond.
const MODE_MET: i64 = 1;
/// `QUEST_COND_ACTIVITY_COND`'s `params[1]` asking for an expired cond.
const MODE_EXPIRED: i64 = 2;

/// Official `checkCond`: `params[0]` a cond, `params[1]` the state it must be in.
pub(super) fn activity_cond(cx: &CondCx, cond: &QuestCond) -> bool {
    let [cond_id, mode, ..] = cond.params[..] else {
        return false;
    };
    let Ok(cond_id) = u32::try_from(cond_id) else {
        return false;
    };
    let reads = WorldReads::of(cx.world);
    let read = match mode {
        MODE_MET => reads.activity_cond_met,
        MODE_EXPIRED => reads.activity_cond_expired,
        _ => return false,
    };

    read(cx.world, cx.player, cond_id)
}

/// Official `checkCond`: `params[0]` names a schedule, not an activity.
pub(super) fn activity_end(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&schedule) = cond.params.first() else {
        return false;
    };
    let Ok(schedule) = u32::try_from(schedule) else {
        return false;
    };
    (WorldReads::of(cx.world).activity_schedule_ended)(cx.world, schedule)
}

/// Official `checkCond`: `params[0]` a schedule, `params[1]` a cond of its activity.
pub(super) fn activity_schedule_open_and_cond(cx: &CondCx, cond: &QuestCond) -> bool {
    let [schedule, cond_id, ..] = cond.params[..] else {
        return false;
    };
    let (Ok(schedule), Ok(cond_id)) = (u32::try_from(schedule), u32::try_from(cond_id)) else {
        return false;
    };
    let read = WorldReads::of(cx.world).activity_schedule_cond_met;
    read(cx.world, cx.player, schedule, cond_id)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestCondType, TypeName};

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST};

    fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestCond::default()
        }
    }

    fn holds(harness: &Harness, eval: fn(&CondCx, &QuestCond) -> bool, cond: &QuestCond) -> bool {
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        };
        eval(&cx, cond)
    }

    fn with_reads(reads: WorldReads) -> Harness {
        let mut harness = Harness::new();
        harness.world.insert_resource(reads);
        harness
    }

    #[test]
    fn an_activity_cond_reads_the_state_its_mode_names() {
        let harness = with_reads(WorldReads {
            activity_cond_met: |_, _, cond| cond == 2013003,
            activity_cond_expired: |_, _, cond| cond == 2013001,
            ..WorldReads::default()
        });
        let at = |cond_id, mode| cond(QuestCondType::ActivityCond, &[cond_id, mode, 0, 0, 0]);
        let eval = activity_cond;

        assert!(holds(&harness, eval, &at(2013003, 1)));
        assert!(!holds(&harness, eval, &at(2013003, 2)));
        assert!(holds(&harness, eval, &at(2013001, 2)));
        assert!(!holds(&harness, eval, &at(2013001, 1)));
        assert!(!holds(&harness, eval, &at(2013003, 0)));
        assert!(!holds(&harness, eval, &at(2013003, 3)));
        assert!(!holds(&harness, eval, &at(-1, 1)));
        let short = cond(QuestCondType::ActivityCond, &[2013003]);
        assert!(!holds(&harness, eval, &short));
    }

    #[test]
    fn an_activity_end_asks_whether_its_schedule_has_ended() {
        let harness = with_reads(WorldReads {
            activity_schedule_ended: |_, schedule| schedule == 2013001,
            ..WorldReads::default()
        });
        let end = |schedule| cond(QuestCondType::ActivityEnd, &[schedule, 0, 0, 0, 0]);

        assert!(holds(&harness, activity_end, &end(2013001)));
        assert!(!holds(&harness, activity_end, &end(2005001)));
        assert!(!holds(&harness, activity_end, &end(-1)));
        let bare = cond(QuestCondType::ActivityEnd, &[]);
        assert!(!holds(&harness, activity_end, &bare));
    }

    #[test]
    fn a_schedule_cond_passes_the_schedule_then_the_cond() {
        let harness = with_reads(WorldReads {
            activity_schedule_cond_met: |_, _, schedule, cond| {
                (schedule, cond) == (2005001, 2005005)
            },
            ..WorldReads::default()
        });
        let open_and = |schedule, cond_id| {
            cond(
                QuestCondType::ActivityScheduleOpenAndCond,
                &[schedule, cond_id],
            )
        };
        let eval = activity_schedule_open_and_cond;

        assert!(holds(&harness, eval, &open_and(2005001, 2005005)));
        assert!(!holds(&harness, eval, &open_and(2005005, 2005001)));
        let short = cond(QuestCondType::ActivityScheduleOpenAndCond, &[2005001]);
        assert!(!holds(&harness, eval, &short));
    }

    #[test]
    fn every_activity_cond_is_false_until_the_seam_installs_its_reads() {
        let harness = Harness::new();

        let met = cond(QuestCondType::ActivityCond, &[2013003, 1]);
        let expired = cond(QuestCondType::ActivityCond, &[2013003, 2]);
        assert!(!holds(&harness, activity_cond, &met));
        assert!(!holds(&harness, activity_cond, &expired));
        let end = cond(QuestCondType::ActivityEnd, &[2013001]);
        assert!(!holds(&harness, activity_end, &end));
        let open_and = cond(
            QuestCondType::ActivityScheduleOpenAndCond,
            &[2005001, 2005005],
        );
        assert!(!holds(&harness, activity_schedule_open_and_cond, &open_and));
    }
}
