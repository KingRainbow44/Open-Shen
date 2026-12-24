//! Trial avatar execs, and the cleanup of trial avatars whose quest no longer keeps them.

pub(crate) mod mirror;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{
    self,
    trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant, TrialId},
};
use open_shen_player_core::team::lock;
use open_shen_resources::{QuestExec, QuestExecType};
use open_shen_types::{AvatarId, Guid, MainQuestId, QuestId, Retcode};
use tracing::debug;

use super::{ExecCx, ExecError, ExecParams};
use crate::state::{ParentQuestState, QuestBook, QuestState};
use crate::{api, tables};

/// Grants a trial avatar to the quest's player.
pub(super) fn grant_trial_avatar(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let trial_id = TrialId(ExecParams::of(exec).u32(0)?);
    let mode = grant_mode(exec, 1)?;

    let grant = TrialGrant::Quest { main: cx.main, quest: cx.quest };
    trial::grant(cx.world, cx.player, trial_id, grant, mode).map_err(refused)?;

    Ok(())
}

/// 0 is skipped, and a trial the player lacks is no error.
pub(super) fn remove_trial_avatar(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let trial_id = ExecParams::of(exec).u32(0)?;
    if trial_id == 0 {
        debug!("quest {} removes trial avatar 0, skipped", cx.quest.0);
        return Ok(());
    }

    trial::remove(cx.world, cx.player, TrialId(trial_id), DelNotify::Send);

    Ok(())
}

/// Every param an avatar id, a blank or unreadable one skipped.
pub(super) fn lock_avatar_team(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    lock_avatar_ids_from(cx, exec, 0)
}

fn lock_avatar_ids_from(cx: &mut ExecCx, exec: &QuestExec, first: usize) -> Result<(), ExecError> {
    let avatar_ids: Vec<AvatarId> = exec
        .params
        .iter()
        .skip(first)
        .filter(|raw| !raw.trim().is_empty())
        .filter_map(|raw| raw.parse().ok())
        .map(AvatarId)
        .collect();
    let locked = lock::lock_avatar_ids(cx.world, cx.player, &avatar_ids);
    // The parent is marked whether or not the lock took.
    mark_parent_lock(cx, true);

    locked.map_err(refused)
}

/// Which only a cancel of the parent reads back.
fn mark_parent_lock(cx: &mut ExecCx, lock_team: bool) {
    set_parent_lock(cx.world, cx.player, cx.main, lock_team);
}

fn set_parent_lock(world: &mut World, player: Entity, main: MainQuestId, lock_team: bool) {
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };
    if let Some(parent) = book.parents.get_mut(&main) {
        parent.lock_team = lock_team;
    }
}

/// No lock held is no error.
pub(super) fn unlock_avatar_team(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    lock::unlock(cx.world, cx.player);
    mark_parent_lock(cx, false);

    Ok(())
}

/// The granted avatar is the whole lock team.
pub(super) fn grant_trial_avatar_and_lock_team(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    grant_and_lock_from(cx, exec, 0)
}

fn grant_and_lock_from(cx: &mut ExecCx, exec: &QuestExec, first: usize) -> Result<(), ExecError> {
    let trial_id = TrialId(ExecParams::of(exec).u32(first)?);
    let mode = grant_mode(exec, first + 1)?;

    let guid = grant_for_lock(cx, trial_id, mode)?;
    lock::lock_guids(cx.world, cx.player, &[guid]).map_err(refused)?;
    mark_parent_lock(cx, true);

    Ok(())
}

/// One grant refused takes the others back.
pub(super) fn grant_trial_avatar_batch_and_lock_team(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    batch_grant_and_lock_from(cx, exec, 0)
}

fn batch_grant_and_lock_from(
    cx: &mut ExecCx,
    exec: &QuestExec,
    first: usize,
) -> Result<(), ExecError> {
    let trial_ids = ExecParams::of(exec).list(first, &[','])?;
    let mode = grant_mode(exec, first + 1)?;

    grant_all_and_lock(cx, trial_ids.into_iter().map(TrialId), mode)?;
    mark_parent_lock(cx, true);

    Ok(())
}

pub(super) fn grant_all_and_lock(
    cx: &mut ExecCx,
    trial_ids: impl IntoIterator<Item = TrialId>,
    mode: GrantMode,
) -> Result<(), ExecError> {
    let mut granted = Vec::new();
    let mut guids = Vec::new();
    for trial_id in trial_ids {
        match grant_for_lock(cx, trial_id, mode) {
            Ok(guid) => {
                granted.push(trial_id);
                guids.push(guid);
            }
            Err(error) => {
                for trial_id in granted {
                    trial::remove(cx.world, cx.player, trial_id, DelNotify::Send);
                }
                return Err(error);
            }
        }
    }

    lock::lock_guids(cx.world, cx.player, &guids).map_err(refused)
}

/// Assumed: `params[0]` unread (1 or 2 in 7.2), the rest `LOCK_AVATAR_TEAM`'s params.
pub(super) fn lock_avatar_team_v2(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    lock_avatar_ids_from(cx, exec, 1)
}

/// Assumed: `params[0]` unread, the rest `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM`'s params.
pub(super) fn grant_trial_avatar_and_lock_team_v2(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    grant_and_lock_from(cx, exec, 1)
}

/// Assumed: `params[0]` unread, the rest `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM`'s params.
pub(super) fn grant_trial_avatar_batch_and_lock_team_v2(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    batch_grant_and_lock_from(cx, exec, 1)
}

/// `params[index]`, `is_force_grant`, may be left out.
fn grant_mode(exec: &QuestExec, index: usize) -> Result<GrantMode, ExecError> {
    let forced = exec.params.len() > index && ExecParams::of(exec).flag(index)?;
    Ok(if forced {
        GrantMode::Force
    } else {
        GrantMode::Compare
    })
}

/// The granted trial avatar, or the formal one a `Compare` grant kept.
///
/// A step started again after a relog still has its own, which another grant would refuse.
fn grant_for_lock(cx: &mut ExecCx, trial_id: TrialId, mode: GrantMode) -> Result<Guid, ExecError> {
    if let Some(guid) = lent_already(cx, trial_id) {
        return Ok(guid);
    }

    let grant = TrialGrant::Quest { main: cx.main, quest: cx.quest };
    if let Some(guid) = trial::grant(cx.world, cx.player, trial_id, grant, mode).map_err(refused)? {
        return Ok(guid);
    }

    let data = tables(cx.world);
    let formal = data
        .avatar()
        .trials
        .get(trial_id.0)
        .and_then(|row| avatar::by_id(cx.world, cx.player, row.avatar_id()))
        .and_then(|formal| cx.world.get::<ObjectGuid>(formal));

    formal
        .map(|guid| guid.0)
        .ok_or(ExecError::Refused(Retcode::FAIL))
}

fn lent_already(cx: &ExecCx, trial_id: TrialId) -> Option<Guid> {
    let own = TrialAvatar {
        trial_id,
        grant: TrialGrant::Quest { main: cx.main, quest: cx.quest },
    };

    trial::trial_avatars(cx.world, cx.player)
        .into_iter()
        .find(|(_, avatar)| cx.world.get::<TrialAvatar>(*avatar) == Some(&own))
        .map(|(guid, _)| guid)
}

fn refused(retcode: open_shen_proto::game::Retcode) -> ExecError {
    ExecError::Refused(Retcode(retcode.0))
}

/// `Skip` is the login's silent variant.
pub(crate) fn clear_ended_trials(world: &mut World, player: Entity, notify: DelNotify) {
    mirror::end_loan_of_ended_main(world, player, notify);

    let ended: Vec<(Guid, TrialAvatar)> = trial::trial_avatars(world, player)
        .into_iter()
        .filter_map(|(guid, avatar)| Some((guid, *world.get::<TrialAvatar>(avatar)?)))
        .filter(|(_, trial)| !is_kept(world, player, *trial))
        .collect();

    // Not every step that lends a locked team unlocks it as it fails.
    let locked = lock::locked_guids(world, player).unwrap_or_default();
    let locking = ended
        .iter()
        .find(|(guid, trial)| locked.contains(guid) && lent_by(world, *trial, lends_locked));
    let locked_by = locking.map(|(_, trial)| trial.grant);

    let mut grants: Vec<TrialGrant> = ended.iter().map(|(_, trial)| trial.grant).collect();
    grants.dedup();
    for grant in grants {
        trial::remove_by_grant(world, player, grant, notify);
    }

    if let Some(TrialGrant::Quest { main, .. }) = locked_by {
        mirror::forget_loan(world, player);
        lock::unlock(world, player);
        set_parent_lock(world, player, main, false);
    }
}

/// `Login`: clears the ended informal avatars, before the quest refresh.
pub(crate) fn clear_ended_trials_on_login(world: &mut World, player: Entity) {
    mirror::clear_loan_on_login(world, player);
    clear_ended_trials(world, player, DelNotify::Skip);
}

/// Whether the trial avatar stays: the step's grant has run and its main runs.
fn is_kept(world: &World, player: Entity, trial: TrialAvatar) -> bool {
    let TrialGrant::Quest { main, quest } = trial.grant else {
        return true;
    };

    if api::parent_state(world, player, main) != Some(ParentQuestState::None) {
        return false;
    }

    match api::state(world, player, quest) {
        QuestState::Finished => true,
        QuestState::Unfinished => lends_at_start(world, quest, trial.trial_id),
        _ => false,
    }
}

/// Whether a begin exec of the step lends the trial avatar.
fn lends_at_start(world: &World, quest: QuestId, trial_id: TrialId) -> bool {
    let data = tables(world);
    let begin = data
        .quest()
        .subs
        .get(quest)
        .and_then(|row| row.accept.as_ref())
        .map_or(&[][..], |accept| &accept.begin_exec);

    begin.iter().any(|exec| lends(exec, trial_id))
}

/// Whether any exec of the granting step that `lends` accepts names the trial.
fn lent_by(world: &World, trial: TrialAvatar, lends: impl Fn(&QuestExec, TrialId) -> bool) -> bool {
    let Some(quest) = trial.grant.quest() else {
        return false;
    };

    let data = tables(world);
    let Some(row) = data.quest().subs.get(quest) else {
        return false;
    };

    let begin = row.accept.iter().flat_map(|accept| &accept.begin_exec);
    let mut execs = begin.chain(&row.finish_exec).chain(&row.fail_exec);

    execs.any(|exec| lends(exec, trial.trial_id))
}

/// The exec lends the trial avatar and locks the team to it.
fn lends_locked(exec: &QuestExec, trial_id: TrialId) -> bool {
    exec.kind.known() != Some(QuestExecType::GrantTrialAvatar) && lends(exec, trial_id)
}

fn lends(exec: &QuestExec, trial_id: TrialId) -> bool {
    use QuestExecType as Kind;

    let listed = |index| {
        let list = ExecParams::of(exec).list(index, &[',']);
        list.is_ok_and(|trials| trials.contains(&trial_id.0))
    };

    match exec.kind.known() {
        Some(
            Kind::GrantTrialAvatar
            | Kind::GrantTrialAvatarAndLockTeam
            | Kind::GrantTrialAvatarBatchAndLockTeam,
        ) => listed(0),
        Some(Kind::GrantTrialAvatarAndLockTeamV2 | Kind::GrantTrialAvatarBatchAndLockTeamV2) => {
            listed(1)
        }
        _ => mirror::lends(exec, trial_id),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::trial::{TrialAvatar, trial_avatars};
    use open_shen_proto::MessageKind;
    use open_shen_types::{DungeonId, MainQuestId, QuestId};

    use super::*;
    use crate::gate::Gate;
    use crate::gate::handler::Handlers;
    use crate::ops::{AcceptSource, QuestOp, RemoveKind, RewindMove, Tell, push_all};
    use crate::reads::WorldReads;
    use crate::testing::{
        BEFORE_LENDING, BEGIN_TRIAL, BEGIN_TRIAL_END, Harness, LENDERS, LENDING_DUNGEON,
        LENDING_MAIN, MAIN, NEXT, OTHER_TRIAL, QUEST, REWIND, REWIND_MAIN, SINGLE, SINGLE_QUEST,
        TRIAL, kinds, lending_step, run_exec,
    };

    fn trials(harness: &Harness) -> Vec<TrialAvatar> {
        let world = &harness.world;
        trial_avatars(world, harness.player)
            .into_iter()
            .map(|(_, avatar)| *world.get::<TrialAvatar>(avatar).unwrap())
            .collect()
    }

    #[test]
    fn unlock_avatar_team_without_a_lock_changes_nothing() {
        let mut harness = Harness::with_live_quest();
        harness.sent();

        let unlocked = run_exec(&mut harness, QUEST, MAIN, unlock_avatar_team, &[]);

        assert!(unlocked.is_ok());
        assert!(harness.sent().is_empty());
        assert!(harness.intents().is_empty());
    }

    fn trial_guids(harness: &Harness) -> Vec<Guid> {
        let world = &harness.world;
        trial_avatars(world, harness.player)
            .into_iter()
            .map(|(_, avatar)| world.get::<ObjectGuid>(avatar).unwrap().0)
            .collect()
    }

    fn locked(harness: &Harness) -> Vec<Guid> {
        lock::locked_guids(&harness.world, harness.player)
            .map(<[Guid]>::to_vec)
            .unwrap_or_default()
    }

    #[test]
    fn lock_avatar_team_locks_the_listed_avatars_until_unlocked() {
        let mut harness = Harness::with_live_quest();
        run_exec(&mut harness, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();
        let amber = "10000021";

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            lock_avatar_team,
            &[amber, "", "x", amber],
        )
        .unwrap();
        let held = locked(&harness);
        run_exec(&mut harness, QUEST, MAIN, unlock_avatar_team, &[]).unwrap();

        assert_eq!(held, trial_guids(&harness));
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    fn lock_under_main(harness: &mut Harness) {
        run_exec(harness, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();
        run_exec(harness, QUEST, MAIN, lock_avatar_team, &["10000021"]).unwrap();
    }

    #[test]
    fn cancelling_the_locking_parent_releases_the_team() {
        let mut harness = Harness::with_live_quest();
        lock_under_main(&mut harness);

        harness.push(QuestOp::CancelParent { main: MAIN });

        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_finished_or_failed_parent_keeps_its_team_lock() {
        let mut finished = Harness::with_live_quest();
        let mut failed = Harness::with_live_quest();
        lock_under_main(&mut finished);
        lock_under_main(&mut failed);

        finished.push(QuestOp::FinishParent { main: MAIN });
        failed.push(QuestOp::FailParent { main: MAIN });

        assert!(lock::is_locked(&finished.world, finished.player));
        assert!(lock::is_locked(&failed.world, failed.player));
    }

    #[test]
    fn cancelling_another_parent_keeps_the_team_lock() {
        let mut harness = Harness::with_live_quest();
        harness.push(accept(REWIND));
        lock_under_main(&mut harness);

        harness.push(QuestOp::CancelParent { main: REWIND_MAIN });

        assert!(lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_cancel_after_the_quest_unlocked_leaves_a_later_lock_alone() {
        let mut harness = Harness::with_live_quest();
        lock_under_main(&mut harness);
        run_exec(&mut harness, QUEST, MAIN, unlock_avatar_team, &[]).unwrap();
        let guids = trial_guids(&harness);
        lock::lock_guids(&mut harness.world, harness.player, &guids).unwrap();

        harness.push(QuestOp::CancelParent { main: MAIN });

        assert!(lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn cancelling_the_parent_of_a_grant_and_lock_releases_the_team() {
        let mut harness = Harness::with_live_quest();
        let grant = grant_trial_avatar_and_lock_team;
        run_exec(&mut harness, QUEST, MAIN, grant, &["1"]).unwrap();

        harness.push(QuestOp::CancelParent { main: MAIN });

        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    fn marks_main(harness: &Harness) -> bool {
        let book = harness.world.get::<QuestBook>(harness.player).unwrap();
        book.parent(MAIN).unwrap().lock_team
    }

    #[test]
    fn a_refused_lock_avatar_team_still_marks_the_parent() {
        let mut harness = Harness::with_live_quest();

        let refused = run_exec(&mut harness, QUEST, MAIN, lock_avatar_team, &["0"]);

        assert!(refused.is_err());
        assert!(marks_main(&harness));
    }

    #[test]
    fn the_batch_grant_marks_the_parent_only_once_every_grant_holds() {
        let mut harness = Harness::with_live_quest();
        let batch = grant_trial_avatar_batch_and_lock_team;

        let refused = run_exec(&mut harness, QUEST, MAIN, batch, &["1,42"]);
        let marked_after_refusal = marks_main(&harness);
        run_exec(&mut harness, QUEST, MAIN, batch, &["1,2"]).unwrap();

        assert!(refused.is_err());
        assert!(!marked_after_refusal);
        assert!(marks_main(&harness));
    }

    #[test]
    fn every_v2_locking_exec_marks_the_parent() {
        let mut lock = Harness::with_live_quest();
        let mut grant = Harness::with_live_quest();
        let mut batch = Harness::with_live_quest();
        run_exec(&mut lock, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();

        let lock_v2 = lock_avatar_team_v2;
        run_exec(&mut lock, QUEST, MAIN, lock_v2, &["1", "10000021"]).unwrap();
        let grant_v2 = grant_trial_avatar_and_lock_team_v2;
        run_exec(&mut grant, QUEST, MAIN, grant_v2, &["1", "1"]).unwrap();
        let batch_v2 = grant_trial_avatar_batch_and_lock_team_v2;
        run_exec(&mut batch, QUEST, MAIN, batch_v2, &["1", "1,2"]).unwrap();

        assert!(marks_main(&lock));
        assert!(marks_main(&grant));
        assert!(marks_main(&batch));
    }

    #[test]
    fn lock_avatar_team_with_no_avatar_to_lock_is_refused() {
        let mut harness = Harness::with_live_quest();

        let refused = run_exec(&mut harness, QUEST, MAIN, lock_avatar_team, &["0"]);

        assert!(matches!(refused, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn grant_trial_avatar_and_lock_team_locks_the_granted_avatar() {
        let mut harness = Harness::with_live_quest();
        let grant = grant_trial_avatar_and_lock_team;

        run_exec(&mut harness, QUEST, MAIN, grant, &["2", "1"]).unwrap();
        let unknown = run_exec(&mut harness, QUEST, MAIN, grant, &["42"]);

        assert_eq!(trials(&harness)[0].trial_id, OTHER_TRIAL);
        assert_eq!(locked(&harness), trial_guids(&harness));
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
    }

    #[test]
    fn the_batch_grant_locks_every_avatar_or_takes_them_all_back() {
        let mut harness = Harness::with_live_quest();
        let batch = grant_trial_avatar_batch_and_lock_team;

        let refused = run_exec(&mut harness, QUEST, MAIN, batch, &["1,42"]);
        let after_refusal = trials(&harness).len();
        run_exec(&mut harness, QUEST, MAIN, batch, &["1,2"]).unwrap();

        assert!(matches!(refused, Err(ExecError::Refused(Retcode::FAIL))));
        assert_eq!(after_refusal, 0);
        assert_eq!(trials(&harness).len(), 2);
        assert_eq!(locked(&harness), trial_guids(&harness));
    }

    #[test]
    fn lock_avatar_team_v2_locks_the_avatars_after_its_first_param() {
        let mut harness = Harness::with_live_quest();
        run_exec(&mut harness, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();
        let lock = lock_avatar_team_v2;

        let first_only = run_exec(&mut harness, QUEST, MAIN, lock, &["10000021"]);
        run_exec(&mut harness, QUEST, MAIN, lock, &["1", "10000021"]).unwrap();

        assert!(matches!(first_only, Err(ExecError::Refused(Retcode::FAIL))));
        assert_eq!(locked(&harness), trial_guids(&harness));
    }

    #[test]
    fn unlock_avatar_team_v2_releases_a_3_4_lock() {
        let mut harness = Harness::with_live_quest();
        let unlock_v2 = super::super::exec_handler(QuestExecType::UnlockAvatarTeamV2).unwrap();
        run_exec(&mut harness, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, lock_avatar_team, &["10000021"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, unlock_v2.run, &[]).unwrap();

        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn grant_trial_avatar_and_lock_team_v2_reads_the_trial_after_its_first_param() {
        let mut harness = Harness::with_live_quest();
        let grant = grant_trial_avatar_and_lock_team_v2;

        let missing = run_exec(&mut harness, QUEST, MAIN, grant, &["2"]);
        let bad_flag = run_exec(&mut harness, QUEST, MAIN, grant, &["1", "2", "2"]);
        run_exec(&mut harness, QUEST, MAIN, grant, &["1", "2", "1"]).unwrap();

        assert!(matches!(missing, Err(ExecError::MissingParam { index: 1 })));
        assert!(matches!(
            bad_flag,
            Err(ExecError::BadParam { index: 2, .. })
        ));
        assert_eq!(trials(&harness)[0].trial_id, OTHER_TRIAL);
        assert_eq!(locked(&harness), trial_guids(&harness));
    }

    #[test]
    fn the_v2_batch_grant_reads_its_list_after_its_first_param() {
        let mut harness = Harness::with_live_quest();
        let batch = grant_trial_avatar_batch_and_lock_team_v2;

        run_exec(&mut harness, QUEST, MAIN, batch, &["1", "1,2", "0"]).unwrap();

        assert_eq!(trials(&harness).len(), 2);
        assert_eq!(locked(&harness), trial_guids(&harness));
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
            grant: TrialGrant::Quest { main: MAIN, quest: QUEST },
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
        let mut harness = Harness::new();
        harness.push(accept(SINGLE_QUEST));
        harness.push(QuestOp::Finish { quest: SINGLE_QUEST });
        grant_under(&mut harness, TRIAL, SINGLE, SINGLE_QUEST);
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
    fn the_quest_cleanup_leaves_an_activity_trial_avatar_alone() {
        let mut harness = Harness::with_live_quest();
        let (world, player) = (&mut harness.world, harness.player);
        let lent = trial::grant(world, player, TRIAL, TrialGrant::Activity, GrantMode::Force);
        assert!(lent.unwrap().is_some());
        harness.settle();

        harness.login();

        assert_eq!(trials(&harness)[0].grant, TrialGrant::Activity);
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
    fn a_begin_exec_grant_stays_while_its_step_runs_until_a_remove_exec() {
        let mut harness = Harness::new();
        harness.world.resource_mut::<Handlers>().execs = super::super::EXECS;
        harness.push(QuestOp::Accept {
            quest: BEGIN_TRIAL,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });

        let started = trials(&harness).len();
        harness.login();
        let relogged = trials(&harness).len();
        harness.push(QuestOp::Finish { quest: BEGIN_TRIAL });
        let finished = trials(&harness).len();
        harness.sent();
        harness.push(QuestOp::Finish { quest: BEGIN_TRIAL_END });

        assert_eq!((started, relogged, finished), (1, 1, 1));
        assert!(trials(&harness).is_empty());
        let sent = kinds(&harness.sent());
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
            mode: RewindMove::Instant,
        };

        harness.push(rollback);

        assert_eq!(kept, 1);
        assert!(trials(&harness).is_empty());
        let sent = kinds(&harness.sent());
        assert!(sent.contains(&MessageKind::AvatarDelNotify));
    }

    /// The step of `LENDERS[index]` running in its dungeon, its begin exec run.
    fn lending(index: usize) -> Harness {
        let mut harness = Harness::new();
        harness.world.resource_mut::<Handlers>().execs = super::super::EXECS;
        harness.world.insert_resource(WorldReads {
            cur_dungeon: |_, _| Some(DungeonId(LENDING_DUNGEON)),
            ..WorldReads::default()
        });

        for quest in [BEFORE_LENDING, lending_step(index)] {
            harness.push(QuestOp::Accept {
                quest,
                source: AcceptSource::Gm,
                gate: Gate::Honour,
            });
        }

        harness
    }

    /// The trial avatars held, and whether the team is locked to them.
    fn lent(harness: &Harness) -> (usize, bool) {
        (
            trials(harness).len(),
            lock::is_locked(&harness.world, harness.player),
        )
    }

    #[test]
    fn every_exec_that_lends_at_the_start_keeps_its_team_until_the_main_takes_it_back() {
        for (index, (kind, params)) in LENDERS.iter().enumerate() {
            let team = if params.concat().contains(',') { 2 } else { 1 };
            let locks = *kind != QuestExecType::GrantTrialAvatar;
            let mut harness = lending(index);
            assert_eq!(lent(&harness), (team, locks), "{kind:?} as it starts");

            harness.push(accept(QUEST));
            assert_eq!(lent(&harness), (team, locks), "{kind:?} after another op");

            harness.push(QuestOp::Finish { quest: lending_step(index) });
            assert_eq!(lent(&harness), (team, locks), "{kind:?} for the next step");
        }
    }

    #[test]
    fn a_lent_team_goes_and_its_lock_with_it_as_the_step_fails_or_is_rolled_back() {
        let ends = |index| {
            [
                QuestOp::Fail { quest: lending_step(index) },
                QuestOp::RollbackParent {
                    main: LENDING_MAIN,
                    to: BEFORE_LENDING,
                    mode: RewindMove::Instant,
                },
            ]
        };

        for (index, (kind, _)) in LENDERS.iter().enumerate() {
            for end in ends(index) {
                let mut harness = lending(index);

                harness.push(end.clone());

                assert_eq!(lent(&harness), (0, false), "{kind:?} on {end:?}");
            }
        }
    }

    #[test]
    fn a_step_started_again_after_a_relog_has_its_locked_team_again() {
        for (index, (kind, _)) in LENDERS.iter().enumerate() {
            let mut harness = lending(index);
            let before = lent(&harness);
            // Neither the lock nor the loan is saved.
            let player = harness.player;
            mirror::forget_loan(&mut harness.world, player);
            lock::unlock(&mut harness.world, player);
            harness.login();
            assert!(!lent(&harness).1, "{kind:?} after the relog");

            // A login rollback does both in one drain.
            let quest = lending_step(index);
            let again = [
                QuestOp::Remove {
                    quest,
                    tell: Tell::Client,
                    kind: RemoveKind::Rollback,
                },
                QuestOp::Accept {
                    quest,
                    source: AcceptSource::Gm,
                    gate: Gate::Honour,
                },
            ];
            push_all(&mut harness.world, player, again);
            harness.settle();

            if *kind != QuestExecType::GrantTrialAvatar {
                assert_eq!(lent(&harness), before, "{kind:?} started again");
            }
        }
    }
}
