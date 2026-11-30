//! The post-3.4 mirror team execs, built on assumed readings: a quest lends a locked team.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{
    self,
    trial::{self, DelNotify, GrantMode, TrialId},
};
use open_shen_player_core::team::lock;
use open_shen_resources::QuestExec;
use open_shen_types::{AvatarId, Guid, Retcode};

use super::trial::grant_all_and_lock;
use super::{ExecCx, ExecError, ExecParams};
use crate::tables;

/// The held mirror team; unsaved, as the quest lock it holds.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct MirrorTeamLoan {
    trials: Vec<TrialId>,
}

/// `"10035,10031;10035,10032"`: the list naming an owned traveler is lent; `0` locks the team.
pub(super) fn lock_mirror_avatar_team(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let lists = trial_lists(exec)?;
    if lists.as_slice() == [vec![TrialId(0)]] {
        return lock_team_as_it_stands(cx);
    }

    let data = tables(cx.world);
    let avatar_of = |trial_id: TrialId| {
        let row = data.avatar().trials.get(trial_id.0)?;
        Some(row.avatar_id())
    };
    let owns = |avatar_id| avatar::by_id(cx.world, cx.player, avatar_id).is_some();
    let lent = pick_list(&lists, avatar_of, owns)
        .unwrap_or_default()
        .to_vec();

    release(cx);
    grant_all_and_lock(cx, lent.iter().copied(), GrantMode::Compare)?;
    cx.world
        .entity_mut(cx.player)
        .insert(MirrorTeamLoan { trials: lent });
    Ok(())
}

/// Releases the held mirror team, whichever main lent it; a 3.4 lock is left alone.
pub(super) fn unlock_mirror_avatar_team(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    release(cx);
    Ok(())
}

/// `params[0]` a dungeon, unchecked; releases the held mirror team as the plain unlock.
pub(super) fn unlock_dungeon_mirror_avatar_team(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    ExecParams::of(exec).u32(0)?;
    release(cx);
    Ok(())
}

fn trial_lists(exec: &QuestExec) -> Result<Vec<Vec<TrialId>>, ExecError> {
    let raw = exec
        .params
        .first()
        .ok_or(ExecError::MissingParam { index: 0 })?;
    let mut lists = Vec::new();
    for piece in raw.split(';') {
        let piece = [Box::from(piece)];
        let list = ExecParams::new(&piece).list(0, &[','])?;
        lists.push(list.into_iter().map(TrialId).collect());
    }
    Ok(lists)
}

fn lock_team_as_it_stands(cx: &mut ExecCx) -> Result<(), ExecError> {
    let team = cx.world.get::<ActiveTeam>(cx.player);
    let guids: Vec<Guid> = team
        .map(|team| team.avatars.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|avatar| cx.world.get::<ObjectGuid>(*avatar))
        .map(|guid| guid.0)
        .collect();

    release(cx);
    lock::lock_guids(cx.world, cx.player, &guids)
        .map_err(|retcode| ExecError::Refused(Retcode(retcode.0)))?;
    let loan = MirrorTeamLoan::default();
    cx.world.entity_mut(cx.player).insert(loan);
    Ok(())
}

fn release(cx: &mut ExecCx) {
    let Some(loan) = cx.world.entity_mut(cx.player).take::<MirrorTeamLoan>() else {
        return;
    };
    for trial_id in loan.trials {
        trial::remove(cx.world, cx.player, trial_id, DelNotify::Send);
    }
    lock::unlock(cx.world, cx.player);
}

/// The first list with an avatar it alone names that `owns` holds, else the first list.
fn pick_list(
    lists: &[Vec<TrialId>],
    avatar_of: impl Fn(TrialId) -> Option<AvatarId>,
    owns: impl Fn(AvatarId) -> bool,
) -> Option<&[TrialId]> {
    let named: Vec<Vec<AvatarId>> = lists
        .iter()
        .map(|list| list.iter().filter_map(|trial| avatar_of(*trial)).collect())
        .collect();

    for (index, avatars) in named.iter().enumerate() {
        for avatar_id in avatars {
            let elsewhere = named
                .iter()
                .enumerate()
                .any(|(other, avatars)| other != index && avatars.contains(avatar_id));
            if !elsewhere && owns(*avatar_id) {
                return Some(&lists[index]);
            }
        }
    }

    lists.first().map(Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::trial::trial_avatars;

    use super::*;
    use crate::exec::trial::grant_trial_avatar;
    use crate::testing::{Harness, MAIN, QUEST, run_exec};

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
    fn the_mirror_lock_lends_the_listed_trials_until_the_unlock() {
        let mut harness = Harness::with_live_quest();

        let run = lock_mirror_avatar_team;
        run_exec(&mut harness, QUEST, MAIN, run, &["1,2", "0", "1", "3"]).unwrap();
        let lent = trial_guids(&harness);
        let held = locked(&harness);
        run_exec(&mut harness, QUEST, MAIN, unlock_mirror_avatar_team, &[]).unwrap();

        assert_eq!(lent.len(), 2);
        assert_eq!(held, lent);
        assert!(trial_guids(&harness).is_empty());
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_zero_mirror_lock_locks_the_team_as_it_stands() {
        let mut harness = Harness::with_live_quest();
        run_exec(&mut harness, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();
        let team = trial_guids(&harness);

        let run = lock_mirror_avatar_team;
        run_exec(&mut harness, QUEST, MAIN, run, &["0", "0", "0", "1"]).unwrap();
        let held = locked(&harness);
        run_exec(&mut harness, QUEST, MAIN, unlock_mirror_avatar_team, &[]).unwrap();

        assert_eq!(held, team);
        assert_eq!(trial_guids(&harness), team);
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn the_mirror_unlock_leaves_a_3_4_lock_alone() {
        let mut harness = Harness::with_live_quest();
        run_exec(&mut harness, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();
        let held = trial_guids(&harness);
        lock::lock_guids(&mut harness.world, harness.player, &held).unwrap();

        run_exec(&mut harness, QUEST, MAIN, unlock_mirror_avatar_team, &[]).unwrap();
        let dungeon = unlock_dungeon_mirror_avatar_team;
        run_exec(&mut harness, QUEST, MAIN, dungeon, &["1345"]).unwrap();

        assert_eq!(locked(&harness), held);
    }

    #[test]
    fn the_dungeon_mirror_unlock_reads_its_dungeon_then_releases_the_team() {
        let mut harness = Harness::with_live_quest();
        let dungeon = unlock_dungeon_mirror_avatar_team;
        run_exec(&mut harness, QUEST, MAIN, lock_mirror_avatar_team, &["1"]).unwrap();

        let missing = run_exec(&mut harness, QUEST, MAIN, dungeon, &[]);
        let kept = trial_guids(&harness).len();
        run_exec(&mut harness, QUEST, MAIN, dungeon, &["1345"]).unwrap();

        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
        assert_eq!(kept, 1);
        assert!(trial_guids(&harness).is_empty());
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_bad_mirror_list_lends_nothing() {
        let mut harness = Harness::with_live_quest();

        let bad = run_exec(&mut harness, QUEST, MAIN, lock_mirror_avatar_team, &["1,x"]);
        let missing = run_exec(&mut harness, QUEST, MAIN, lock_mirror_avatar_team, &[]);

        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
        assert!(trial_guids(&harness).is_empty());
    }

    #[test]
    fn the_list_naming_an_owned_avatar_no_other_list_names_is_picked() {
        let (aether, lumine, shared) = (TrialId(10031), TrialId(10032), TrialId(10035));
        let lists = [vec![shared, aether], vec![shared, lumine]];
        let avatar_of = |trial: TrialId| Some(AvatarId(trial.0));
        let owning = |owned: u32| move |avatar: AvatarId| avatar.0 == owned || avatar.0 == 10035;

        let picked = |owned| pick_list(&lists, avatar_of, owning(owned)).map(<[TrialId]>::to_vec);

        assert_eq!(picked(10032), Some(lists[1].clone()));
        assert_eq!(picked(10031), Some(lists[0].clone()));
        assert_eq!(picked(1), Some(lists[0].clone()));
        assert_eq!(pick_list(&[], avatar_of, owning(1)), None);
    }
}
