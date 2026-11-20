//! Trial avatar execs, and the login cleanup of trial avatars whose quest has ended.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::trial::{
    self, DelNotify, GrantMode, TrialAvatar, TrialGrant, TrialId,
};
use open_shen_resources::QuestExec;
use open_shen_types::Retcode;
use tracing::debug;

use super::{ExecCx, ExecError, ExecParams};
use crate::api;
use crate::state::ParentQuestState;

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

    let grant = TrialGrant::Quest(cx.main);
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

/// `Login`: official `checkAndClearInvalidTrialAvatar`, keyed on the granting main quest.
pub(crate) fn clear_ended_trials(world: &mut World, player: Entity) {
    let mut ended: Vec<TrialGrant> = trial::trial_avatars(world, player)
        .into_iter()
        .filter_map(|(_, avatar)| world.get::<TrialAvatar>(avatar).map(|trial| trial.grant))
        .filter(|TrialGrant::Quest(main)| {
            api::parent_state(world, player, *main) != Some(ParentQuestState::None)
        })
        .collect();
    ended.dedup();
    for grant in ended {
        trial::remove_by_grant(world, player, grant, DelNotify::Skip);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::trial::{TrialAvatar, trial_avatars};
    use open_shen_proto::MessageKind;
    use open_shen_types::MainQuestId;

    use super::*;
    use crate::ops::QuestOp;
    use crate::testing::{Harness, MAIN, NEXT, OTHER_TRIAL, QUEST, TRIAL, kinds, run_exec};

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

        let quest = TrialGrant::Quest(MAIN);
        let expected = TrialAvatar {
            trial_id: TRIAL,
            grant: quest,
        };
        assert_eq!(granted, [expected]);
        assert!(added.contains(&MessageKind::AvatarAddNotify));
        assert_eq!(kept, 1);
        assert!(trials(&harness).is_empty());
        let removed = kinds(&harness.sent());
        assert!(removed.contains(&MessageKind::AvatarDelNotify));
    }

    #[test]
    fn a_login_takes_back_the_trial_avatars_of_quests_no_longer_running() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;
        let ended = TrialGrant::Quest(MainQuestId(4242));
        trial::grant(
            &mut harness.world,
            player,
            TRIAL,
            TrialGrant::Quest(MAIN),
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        trial::grant(
            &mut harness.world,
            player,
            OTHER_TRIAL,
            ended,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        harness.settle();
        harness.sent();

        harness.login();
        let after_login = trials(&harness);
        let sent = kinds(&harness.sent());
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });
        harness.login();

        assert_eq!(after_login.len(), 1);
        assert_eq!(after_login[0].trial_id, TRIAL);
        assert!(!sent.contains(&MessageKind::AvatarDelNotify));
        assert!(trials(&harness).is_empty());
    }
}
