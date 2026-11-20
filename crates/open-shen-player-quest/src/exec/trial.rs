//! Trial avatar execs, and the cleanup of trial avatars whose quest no longer keeps them.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::trial::{
    self, DelNotify, GrantMode, TrialAvatar, TrialGrant, TrialId,
};
use open_shen_resources::QuestExec;
use open_shen_types::Retcode;
use tracing::debug;

use super::{ExecCx, ExecError, ExecParams};
use crate::api;
use crate::state::{ParentQuestState, QuestState};

/// Official `GRANT_TRIAL_AVATAR`; `params[1]`, `is_force_grant`, may be left out.
pub(super) fn grant_trial_avatar(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let trial_id = TrialId(params.u32(0)?);
    let forced = exec.params.len() > 1 && params.flag(1)?;
    let mode = if forced {
        GrantMode::Force
    } else {
        GrantMode::Compare
    };

    let grant = TrialGrant::Quest {
        main: cx.main,
        quest: cx.quest,
    };
    trial::grant(cx.world, cx.player, trial_id, grant, mode)
        .map_err(|code| ExecError::Refused(Retcode(code.0)))?;
    Ok(())
}

/// Official `REMOVE_TRIAL_AVATAR`: 0 is skipped, and a trial the player lacks is no error.
pub(super) fn remove_trial_avatar(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let trial_id = ExecParams::of(exec).u32(0)?;
    if trial_id == 0 {
        debug!("quest {} removes trial avatar 0, skipped", cx.quest.0);
        return Ok(());
    }

    trial::remove(cx.world, cx.player, TrialId(trial_id), DelNotify::Send);
    Ok(())
}

/// Official `checkAndClearInvalidTrialAvatar`; `Skip` is the login's silent variant.
pub(crate) fn clear_ended_trials(world: &mut World, player: Entity, notify: DelNotify) {
    let mut ended: Vec<TrialGrant> = trial::trial_avatars(world, player)
        .into_iter()
        .filter_map(|(_, avatar)| world.get::<TrialAvatar>(avatar).map(|trial| trial.grant))
        .filter(|grant| !is_kept(world, player, *grant))
        .collect();
    ended.dedup();
    for grant in ended {
        trial::remove_by_grant(world, player, grant, notify);
    }
}

/// `Login`: official `checkAndClearInvalidInformalAvatarOnLogin`, before the quest refresh.
pub(crate) fn clear_ended_trials_on_login(world: &mut World, player: Entity) {
    clear_ended_trials(world, player, DelNotify::Skip);
}

/// Stands in for the server-only `trialAvatarList`: the granting step finished, its main running.
fn is_kept(world: &World, player: Entity, grant: TrialGrant) -> bool {
    let TrialGrant::Quest { main, quest } = grant;
    api::parent_state(world, player, main) == Some(ParentQuestState::None)
        && api::state(world, player, quest) == QuestState::Finished
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::trial::{TrialAvatar, trial_avatars};
    use open_shen_proto::MessageKind;
    use open_shen_types::{MainQuestId, QuestId};

    use super::*;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{
        Harness, MAIN, NEXT, OTHER_TRIAL, QUEST, REWIND, REWIND_MAIN, TRIAL, kinds, run_exec,
    };

    fn trials(harness: &Harness) -> Vec<TrialAvatar> {
        let world = &harness.world;
        trial_avatars(world, harness.player)
            .into_iter()
            .map(|(_, avatar)| *world.get::<TrialAvatar>(avatar).unwrap())
            .collect()
    }

    #[test]
    fn grant_trial_avatar_reads_its_params_and_passes_refusals_on() {
        let mut harness = Harness::with_live_quest();
        let grant = grant_trial_avatar;

        let missing = run_exec(&mut harness, QUEST, MAIN, grant, &[]);
        let bad = run_exec(&mut harness, QUEST, MAIN, grant, &["one"]);
        let bad_flag = run_exec(&mut harness, QUEST, MAIN, grant, &["1", "2"]);
        let unknown = run_exec(&mut harness, QUEST, MAIN, grant, &["42"]);

        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(
            bad_flag,
            Err(ExecError::BadParam { index: 1, .. })
        ));
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(trials(&harness).is_empty());
    }

    #[test]
    fn the_exec_pair_grants_a_trial_avatar_then_takes_it_back() {
        let mut harness = Harness::with_live_quest();
        let (grant, remove) = (grant_trial_avatar, remove_trial_avatar);

        run_exec(&mut harness, QUEST, MAIN, grant, &["1", "1"]).unwrap();
        let granted = trials(&harness);
        let added = kinds(&harness.sent());
        run_exec(&mut harness, QUEST, MAIN, remove, &["0"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, remove, &["2"]).unwrap();
        let kept = trials(&harness).len();
        harness.sent();
        run_exec(&mut harness, QUEST, MAIN, remove, &["1"]).unwrap();

        let expected = TrialAvatar {
            trial_id: TRIAL,
            grant: TrialGrant::Quest {
                main: MAIN,
                quest: QUEST,
            },
        };
        assert_eq!(granted, [expected]);
        assert!(added.contains(&MessageKind::AvatarAddNotify));
        assert_eq!(kept, 1);
        assert!(trials(&harness).is_empty());
        let removed = kinds(&harness.sent());
        assert!(removed.contains(&MessageKind::AvatarDelNotify));
    }

    fn grant_under(harness: &mut Harness, trial_id: TrialId, main: MainQuestId, quest: QuestId) {
        let grant = TrialGrant::Quest { main, quest };
        let (world, player) = (&mut harness.world, harness.player);
        let guid = trial::grant(world, player, trial_id, grant, GrantMode::Compare);
        assert!(guid.unwrap().is_some());
        harness.settle();
        harness.sent();
    }

    fn accept(quest: QuestId) -> QuestOp {
        QuestOp::Accept {
            quest,
            source: AcceptSource::Cond,
            gate: Gate::Honour,
        }
    }

    #[test]
    fn a_login_silently_takes_back_the_trial_avatars_no_quest_keeps() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        grant_under(&mut harness, TRIAL, MAIN, QUEST);
        grant_under(
            &mut harness,
            OTHER_TRIAL,
            MainQuestId(4242),
            QuestId(424201),
        );

        harness.login();

        let after_login = trials(&harness);
        assert_eq!(after_login.len(), 1);
        assert_eq!(after_login[0].trial_id, TRIAL);
        let sent = kinds(&harness.sent());
        assert!(!sent.contains(&MessageKind::AvatarDelNotify));
    }

    #[test]
    fn a_main_that_ends_takes_its_trial_avatar_back_when_the_drain_ends() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        grant_under(&mut harness, TRIAL, MAIN, QUEST);

        harness.push(QuestOp::Finish { quest: NEXT });

        assert!(trials(&harness).is_empty());
        let sent = kinds(&harness.sent());
        assert!(sent.contains(&MessageKind::AvatarTeamUpdateNotify));
        assert!(sent.contains(&MessageKind::AvatarDelNotify));
    }

    #[test]
    fn a_rollback_to_the_granting_step_takes_the_trial_avatar_back() {
        let mut harness = Harness::new();
        harness.push(accept(REWIND));
        harness.push(QuestOp::Finish { quest: REWIND });
        grant_under(&mut harness, TRIAL, REWIND_MAIN, REWIND);

        harness.push(accept(QUEST));
        let kept = trials(&harness).len();
        harness.sent();
        let rollback = QuestOp::RollbackParent {
            main: REWIND_MAIN,
            to: REWIND,
        };
        harness.push(rollback);

        assert_eq!(kept, 1);
        assert!(trials(&harness).is_empty());
        let sent = kinds(&harness.sent());
        assert!(sent.contains(&MessageKind::AvatarDelNotify));
    }
}
