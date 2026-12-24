//! The post-3.4 mirror team execs, built on assumed readings: a quest lends a locked team.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{
    self,
    trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant, TrialId},
};
use open_shen_player_core::team::lock;
use open_shen_resources::{QuestExec, QuestExecType};
use open_shen_types::{AvatarId, DungeonId, Guid, MainQuestId, Retcode};

use super::{grant_all, lent_by, refused};
use crate::exec::{ExecCx, ExecError, ExecParams};
use crate::reads::WorldReads;
use crate::state::ParentQuestState;
use crate::{api, tables};

/// Our packs' mark for the player's own Traveler in a list, no client row uses it.
///
/// Not a number, so a server that doesn't know it refuses the whole lend.
const OWN_TRAVELER: &str = "own";

/// One of the `;` lists of a mirror lock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TrialList {
    trials: Vec<TrialId>,
    /// The place of the own Traveler among them.
    own_traveler: Option<usize>,
}

/// The held mirror team and the main that lent it.
///
/// Unsaved, as the quest lock it holds.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
struct MirrorTeamLoan {
    main: MainQuestId,
    trials: Vec<TrialId>,
    /// The dungeon the loan ends with, for a dungeon lock's.
    dungeon: Option<DungeonId>,
}

/// `"10035,10031;10035,10032"`: the list naming an owned traveler is lent.
///
/// `0` locks the team, `"own,211,212"` puts the own Traveler in front of the lent ones.
pub(in crate::exec) fn lock_mirror_avatar_team(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    lend(cx, exec, None)
}

/// `params[4]` the dungeon the plain lock's team is lent in.
///
/// Refused outside it, and leaving it ends the loan.
pub(in crate::exec) fn lock_dungeon_mirror_avatar_team(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let dungeon = DungeonId(ExecParams::of(exec).u32(4)?);
    let here = (WorldReads::of(cx.world).cur_dungeon)(cx.world, cx.player);
    if here != Some(dungeon) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    lend(cx, exec, Some(dungeon))
}

/// Ends the loan a dungeon lock made for `dungeon`, as the player leaves it.
pub fn end_dungeon_loan(world: &mut World, player: Entity, dungeon: DungeonId) {
    let lent_there = world
        .get::<MirrorTeamLoan>(player)
        .is_some_and(|loan| loan.dungeon == Some(dungeon));
    if lent_there {
        release(world, player, DelNotify::Send);
    }
}

fn lend(cx: &mut ExecCx, exec: &QuestExec, dungeon: Option<DungeonId>) -> Result<(), ExecError> {
    let lists = trial_lists(exec)?;
    let as_it_stands = TrialList { trials: vec![TrialId(0)], own_traveler: None };
    if lists.as_slice() == [as_it_stands] {
        release(cx.world, cx.player, DelNotify::Send);
        return lock_team_as_it_stands(cx, dungeon);
    }

    let data = tables(cx.world);
    let avatar_of = |trial_id: TrialId| {
        let row = data.avatar().trials.get(trial_id.0)?;
        Some(row.avatar_id())
    };

    let owns = |avatar_id| avatar::by_id(cx.world, cx.player, avatar_id).is_some();
    let lent = pick_list(&lists, avatar_of, owns)
        .cloned()
        .unwrap_or_default();

    release_all_but(cx, &lent.trials);
    if let Err(error) = lend_list(cx, &lent, loan_mode(exec)) {
        release(cx.world, cx.player, DelNotify::Send);
        return Err(error);
    }

    let loan = MirrorTeamLoan { main: cx.main, trials: lent.trials, dungeon };
    cx.world.entity_mut(cx.player).insert(loan);

    Ok(())
}

fn lend_list(cx: &mut ExecCx, list: &TrialList, mode: GrantMode) -> Result<(), ExecError> {
    let own = match list.own_traveler {
        Some(place) => {
            let born = avatar::choose_avatar(cx.world, cx.player);
            Some((place, born.ok_or(ExecError::Refused(Retcode::FAIL))?))
        }
        None => None,
    };

    let mut guids = grant_all(cx, list.trials.iter().copied(), mode)?;
    if let Some((place, born)) = own {
        guids.insert(place, born);
    }

    lock::lock_guids(cx.world, cx.player, &guids).map_err(refused)
}

/// The avatars two steps of a main lend in a row stay, with their HP, and join the newer step.
fn release_all_but(cx: &mut ExecCx, lent: &[TrialId]) {
    let held = cx.world.get::<MirrorTeamLoan>(cx.player).cloned();
    let Some(held) = held.filter(|loan| loan.main == cx.main) else {
        return release(cx.world, cx.player, DelNotify::Send);
    };

    let grant = TrialGrant::Quest { main: cx.main, quest: cx.quest };
    for trial_id in held.trials {
        if !lent.contains(&trial_id) {
            trial::remove(cx.world, cx.player, trial_id, DelNotify::Send);
            continue;
        }

        for (_, avatar) in trial::trial_avatars(cx.world, cx.player) {
            if let Some(mut trial) = cx.world.get_mut::<TrialAvatar>(avatar)
                && trial.trial_id == trial_id
            {
                trial.grant = grant;
            }
        }
    }
}

/// Assumed: `params[1]` is 3.4's `is_force_grant`, so a 1 never keeps the player's own avatar.
fn loan_mode(exec: &QuestExec) -> GrantMode {
    if exec.params.get(1).is_some_and(|raw| raw.trim() == "1") {
        GrantMode::Force
    } else {
        GrantMode::Compare
    }
}

/// Releases the mirror team its own main lent.
///
/// Another main's loan or a 3.4 lock stays.
pub(in crate::exec) fn unlock_mirror_avatar_team(
    cx: &mut ExecCx,
    _: &QuestExec,
) -> Result<(), ExecError> {
    release_lent_by(cx.world, cx.player, cx.main);
    Ok(())
}

/// `params[0]` a mirror dungeon, unchecked.
///
/// As the plain unlock, so a no-op in its 7.2 mains.
pub(in crate::exec) fn unlock_dungeon_mirror_avatar_team(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    ExecParams::of(exec).u32(0)?;
    release_lent_by(cx.world, cx.player, cx.main);

    Ok(())
}

/// Widens the parent cancel's unlock: a loan ends once its main stops running.
pub(crate) fn end_loan_of_ended_main(world: &mut World, player: Entity, notify: DelNotify) {
    let Some(main) = world.get::<MirrorTeamLoan>(player).map(|loan| loan.main) else {
        return;
    };
    if api::parent_state(world, player, main) != Some(ParentQuestState::None) {
        release(world, player, notify);
    }
}

/// `Login`: the loan is unsaved, so every trial avatar a mirror lock lent goes with it.
pub(crate) fn clear_loan_on_login(world: &mut World, player: Entity) {
    release(world, player, DelNotify::Skip);
    let lent: Vec<TrialId> = trial::trial_avatars(world, player)
        .into_iter()
        .filter_map(|(_, avatar)| world.get::<TrialAvatar>(avatar).copied())
        .filter(|trial| lent_by(world, *trial, lends))
        .map(|trial| trial.trial_id)
        .collect();

    for trial_id in lent {
        trial::remove(world, player, trial_id, DelNotify::Skip);
    }
}

/// Whether the exec is a mirror lock naming the trial.
pub(super) fn lends(exec: &QuestExec, trial_id: TrialId) -> bool {
    let locks = matches!(
        exec.kind.known(),
        Some(QuestExecType::LockMirrorAvatarTeam | QuestExecType::LockDungeonMirrorAvatarTeam)
    );
    if !locks {
        return false;
    }

    trial_lists(exec).is_ok_and(|lists| {
        let mut trials = lists.iter().flat_map(|list| &list.trials);
        trials.any(|lent| *lent == trial_id)
    })
}

fn trial_lists(exec: &QuestExec) -> Result<Vec<TrialList>, ExecError> {
    let raw = exec
        .params
        .first()
        .ok_or(ExecError::MissingParam { index: 0 })?;
    let mut lists = Vec::new();
    for piece in raw.split(';') {
        let members: Vec<&str> = piece.split(',').collect();
        let own_traveler = members.iter().position(|member| *member == OWN_TRAVELER);
        let trials: Vec<&str> = members
            .into_iter()
            .filter(|member| *member != OWN_TRAVELER)
            .collect();

        let numbers = [trials.join(",").into_boxed_str()];
        let trials = ExecParams::new(&numbers).list(0, &[','])?;
        lists.push(TrialList {
            trials: trials.into_iter().map(TrialId).collect(),
            own_traveler,
        });
    }

    Ok(lists)
}

/// Read after the release, so a held loan's avatars are off the team first.
fn lock_team_as_it_stands(cx: &mut ExecCx, dungeon: Option<DungeonId>) -> Result<(), ExecError> {
    let team = cx.world.get::<ActiveTeam>(cx.player);
    let guids: Vec<Guid> = team
        .map(|team| team.avatars.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|avatar| cx.world.get::<ObjectGuid>(*avatar))
        .map(|guid| guid.0)
        .collect();

    lock::lock_guids(cx.world, cx.player, &guids)
        .map_err(|retcode| ExecError::Refused(Retcode(retcode.0)))?;
    let loan = MirrorTeamLoan { main: cx.main, trials: Vec::new(), dungeon };
    cx.world.entity_mut(cx.player).insert(loan);

    Ok(())
}

fn release_lent_by(world: &mut World, player: Entity, main: MainQuestId) {
    let lent_here = world
        .get::<MirrorTeamLoan>(player)
        .is_some_and(|loan| loan.main == main);
    if lent_here {
        release(world, player, DelNotify::Send);
    }
}

/// Drops the loan alone, the caller takes its trials and lock.
pub(super) fn forget_loan(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<MirrorTeamLoan>();
}

fn release(world: &mut World, player: Entity, notify: DelNotify) {
    let Some(loan) = world.entity_mut(player).take::<MirrorTeamLoan>() else {
        return;
    };

    for trial_id in loan.trials {
        trial::remove(world, player, trial_id, notify);
    }

    lock::unlock(world, player);
}

/// The first list with an avatar it alone names that `owns` holds, else the first list.
fn pick_list(
    lists: &[TrialList],
    avatar_of: impl Fn(TrialId) -> Option<AvatarId>,
    owns: impl Fn(AvatarId) -> bool,
) -> Option<&TrialList> {
    let named: Vec<Vec<AvatarId>> = lists
        .iter()
        .map(|list| {
            let trials = list.trials.iter();
            trials.filter_map(|trial| avatar_of(*trial)).collect()
        })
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

    lists.first()
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::trial::trial_avatars;
    use open_shen_player_core::avatar::{AddNotify, AvatarDepots, ChooseAvatar, ObtainOutcome};
    use open_shen_player_core::team::{TeamId, Teams, init_first_team};
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::QuestId;

    use super::*;
    use crate::{
        exec::EXECS,
        exec::trial::grant_trial_avatar,
        gate::Gate,
        gate::handler::Handlers,
        ops::{AcceptSource, QuestOp},
        testing::{
            Harness, MAIN, MIRROR_MAIN, MIRROR_QUEST, NEXT, OWNED, QUEST, SINGLE, SINGLE_QUEST,
            TRAVELER, TWIN, UID, WIND_DEPOT, run_exec,
        },
    };

    /// Whose avatar trial 1 lends.
    const AMBER: AvatarId = AvatarId(10000021);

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
    fn only_a_second_param_of_1_lends_over_the_players_own_avatar() {
        let mode = |params: &[&str]| {
            let params = params.iter().map(|raw| Box::from(*raw)).collect();
            loan_mode(&QuestExec { params, ..QuestExec::default() })
        };

        assert_eq!(
            mode(&["10100,10097", "1", "1", "1", "177"]),
            GrantMode::Force
        );
        assert_eq!(mode(&["187,188", "0", "1", "3"]), GrantMode::Compare);
        assert_eq!(mode(&["189", "2", "3"]), GrantMode::Compare);
        assert_eq!(mode(&["0"]), GrantMode::Compare);
    }

    /// The own avatar weighs as much as the lent one, which a compared loan leaves in place.
    #[test]
    fn a_forced_lock_lends_over_the_own_avatar_and_a_compared_one_keeps_it() {
        for (force, lent) in [("0", 0), ("1", 1)] {
            let mut harness = Harness::with_live_quest();
            let (world, player) = (&mut harness.world, harness.player);
            let reason = ActionReasonType::NONE;
            let outcome = avatar::obtain(world, player, AMBER, reason, AddNotify::Skip);
            let ObtainOutcome::Created { guid: own } = outcome else {
                panic!("no avatar: {outcome:?}");
            };
            init_first_team(world, player, own);
            // A lend stays only for a finished step, as every lock is a finish exec.
            harness.push(QuestOp::Finish { quest: QUEST });

            let run = lock_mirror_avatar_team;
            run_exec(&mut harness, QUEST, MAIN, run, &["1", force, "1", "3"]).unwrap();
            assert_eq!(trial_guids(&harness).len(), lent, "param {force}");
            assert_eq!(locked(&harness).contains(&own), lent == 0, "param {force}");

            run_exec(&mut harness, QUEST, MAIN, unlock_mirror_avatar_team, &[]).unwrap();
            let own = avatar::by_guid(&harness.world, player, own).unwrap();
            assert!(trial_guids(&harness).is_empty());
            let team = harness.world.get::<ActiveTeam>(player).unwrap();
            assert_eq!(team.avatars, [own], "param {force}");
        }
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
    fn the_mirror_unlocks_release_only_a_loan_their_own_main_lent() {
        let mut harness = Harness::with_live_quest();
        let dungeon = unlock_dungeon_mirror_avatar_team;
        run_exec(&mut harness, QUEST, MAIN, lock_mirror_avatar_team, &["1"]).unwrap();

        let missing = run_exec(&mut harness, QUEST, MAIN, dungeon, &[]);
        run_exec(&mut harness, SINGLE_QUEST, SINGLE, dungeon, &["1345"]).unwrap();
        let other = unlock_mirror_avatar_team;
        run_exec(&mut harness, SINGLE_QUEST, SINGLE, other, &[]).unwrap();
        let kept = trial_guids(&harness).len();
        run_exec(&mut harness, QUEST, MAIN, dungeon, &["1345"]).unwrap();

        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
        assert_eq!(kept, 1);
        assert!(trial_guids(&harness).is_empty());
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_dungeon_mirror_lock_lends_only_in_its_dungeon_and_ends_as_the_player_leaves_it() {
        const HERE: DungeonId = DungeonId(177);
        let mut harness = Harness::with_live_quest();
        harness.world.insert_resource(WorldReads {
            cur_dungeon: |_, _| Some(HERE),
            ..WorldReads::default()
        });
        let player = harness.player;
        let run = lock_dungeon_mirror_avatar_team;
        let params = |dungeon| ["1,2", "1", "1", "3", dungeon];

        let elsewhere = run_exec(&mut harness, QUEST, MAIN, run, &params("1353"));
        let lent_elsewhere = trial_guids(&harness).len();
        run_exec(&mut harness, QUEST, MAIN, run, &params("177")).unwrap();
        let lent = trial_guids(&harness).len();
        end_dungeon_loan(&mut harness.world, player, DungeonId(1353));
        let kept = trial_guids(&harness).len();
        end_dungeon_loan(&mut harness.world, player, HERE);

        assert!(matches!(elsewhere, Err(ExecError::Refused(Retcode::FAIL))));
        assert_eq!((lent_elsewhere, lent, kept), (0, 2, 2));
        assert!(trial_guids(&harness).is_empty());
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_mirror_loan_ends_with_the_main_that_lent_it() {
        let mut harness = Harness::with_live_quest();
        run_exec(&mut harness, QUEST, MAIN, grant_trial_avatar, &["1"]).unwrap();
        let run = lock_mirror_avatar_team;
        run_exec(&mut harness, QUEST, MAIN, run, &["0", "0", "0", "3"]).unwrap();
        let held = lock::is_locked(&harness.world, harness.player);

        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });

        assert!(held);
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    /// The twin the player chose, alone on the team and changed to Anemo.
    fn born(harness: &mut Harness, twin: AvatarId) -> Guid {
        let (world, player) = (&mut harness.world, harness.player);
        let reason = ActionReasonType::INIT_AVATAR;
        let outcome = avatar::obtain(world, player, twin, reason, AddNotify::Skip);
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        world.entity_mut(player).insert(ChooseAvatar(guid));
        init_first_team(world, player, guid);

        let own = avatar::by_guid(world, player, guid).unwrap();
        world.get_mut::<AvatarDepots>(own).unwrap().current = WIND_DEPOT;

        guid
    }

    /// `own` between Amber and Kaeya, then the unlock: the lent team, and the team after it.
    fn lend_beside_the_own(harness: &mut Harness) -> (Vec<Guid>, Vec<Entity>) {
        lend_as(harness, QUEST, "1,own,2").unwrap();
        let team = locked(harness);
        let lent = trial_guids(harness);
        assert_eq!([team[0], team[2]], [lent[0], lent[1]]);

        run_exec(harness, QUEST, MAIN, unlock_mirror_avatar_team, &[]).unwrap();
        assert!(trial_guids(harness).is_empty());
        let after = harness.world.get::<ActiveTeam>(harness.player).unwrap();

        (team, after.avatars.clone())
    }

    #[test]
    fn the_own_traveler_stands_at_its_place_among_the_lent_avatars() {
        let mut harness = Harness::with_live_quest();
        let own = born(&mut harness, TRAVELER);

        let (team, after) = lend_beside_the_own(&mut harness);

        assert_eq!(team[1], own);
        let own = avatar::by_guid(&harness.world, harness.player, own);
        assert_eq!(after, [own.unwrap()]);
    }

    #[test]
    fn an_own_traveler_on_the_bench_joins_the_lent_team_and_goes_back_after_it() {
        let mut harness = Harness::with_live_quest();
        let own = born(&mut harness, TRAVELER);
        let (world, player) = (&mut harness.world, harness.player);
        let reason = ActionReasonType::NONE;
        let outcome = avatar::obtain(world, player, OWNED, reason, AddNotify::Skip);
        let ObtainOutcome::Created { guid: fielded } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        let mut teams = world.get_mut::<Teams>(player).unwrap();
        let preset = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        preset.avatars = vec![fielded];
        preset.last_current = Some(fielded);

        let (team, after) = lend_beside_the_own(&mut harness);

        assert_eq!(team[1], own);
        let fielded = avatar::by_guid(&harness.world, harness.player, fielded);
        assert_eq!(after, [fielded.unwrap()]);
    }

    #[test]
    fn the_own_traveler_keeps_its_element_in_a_lent_team() {
        let mut harness = Harness::with_live_quest();
        let own = born(&mut harness, TRAVELER);

        lend_as(&mut harness, QUEST, "own,1").unwrap();

        let own = avatar::by_guid(&harness.world, harness.player, own).unwrap();
        let depots = harness.world.get::<AvatarDepots>(own).unwrap();
        assert_eq!(depots.current, WIND_DEPOT);
        let team = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(team.current, own);
    }

    #[test]
    fn the_own_traveler_is_the_twin_the_player_chose() {
        let mut harness = Harness::with_live_quest();
        let own = born(&mut harness, TWIN);

        let (team, _) = lend_beside_the_own(&mut harness);

        assert_eq!(team[1], own);
        let own = avatar::by_guid(&harness.world, harness.player, own).unwrap();
        assert_eq!(harness.world.get::<Avatar>(own).unwrap().avatar_id, TWIN);
    }

    #[test]
    fn a_player_without_a_traveler_is_lent_nobody_beside_it() {
        let mut harness = Harness::with_live_quest();

        assert!(lend_as(&mut harness, QUEST, "own,1").is_err());

        assert!(trial_guids(&harness).is_empty());
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    /// Not settled: the rows of these steps lend nobody, so the clean up would take them back.
    fn lend_as(harness: &mut Harness, quest: QuestId, list: &str) -> Result<(), ExecError> {
        let params = vec![list.into(), "1".into()];
        let mut cx = ExecCx {
            world: &mut harness.world,
            player: harness.player,
            uid: UID,
            quest,
            main: MAIN,
        };

        lock_mirror_avatar_team(&mut cx, &QuestExec { params, ..QuestExec::default() })
    }

    #[test]
    fn a_later_step_of_the_main_reorders_the_lent_avatars_and_drops_the_rest() {
        let mut harness = Harness::with_live_quest();
        lend_as(&mut harness, QUEST, "1,2").unwrap();
        let first = trial_guids(&harness);

        lend_as(&mut harness, NEXT, "2,1").unwrap();
        assert_eq!(trial_guids(&harness), first);
        assert_eq!(locked(&harness), [first[1], first[0]]);
        let newer = TrialGrant::Quest { main: MAIN, quest: NEXT };
        for (_, avatar) in trial_avatars(&harness.world, harness.player) {
            assert_eq!(
                harness.world.get::<TrialAvatar>(avatar).unwrap().grant,
                newer
            );
        }

        lend_as(&mut harness, NEXT, "1").unwrap();
        assert_eq!(trial_guids(&harness), [first[0]]);
        assert_eq!(locked(&harness), [first[0]]);
    }

    #[test]
    fn a_lend_that_fails_takes_the_held_team_back() {
        let mut harness = Harness::with_live_quest();
        lend_as(&mut harness, QUEST, "1,2").unwrap();

        assert!(lend_as(&mut harness, NEXT, "1,99").is_err());

        assert!(trial_guids(&harness).is_empty());
        assert!(!lock::is_locked(&harness.world, harness.player));
    }

    #[test]
    fn a_relog_takes_back_what_a_mirror_loan_lent_so_it_can_lend_it_again() {
        let mut harness = Harness::new();
        harness.world.resource_mut::<Handlers>().execs = EXECS;
        harness.push(QuestOp::Accept {
            quest: MIRROR_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });

        harness.push(QuestOp::Finish { quest: MIRROR_QUEST });
        let lent = trial_guids(&harness).len();
        let player = harness.player;
        harness.world.entity_mut(player).remove::<MirrorTeamLoan>();
        lock::unlock(&mut harness.world, player);

        harness.login();
        let after_login = trial_guids(&harness).len();
        let run = lock_mirror_avatar_team;
        let again = run_exec(&mut harness, MIRROR_QUEST, MIRROR_MAIN, run, &["1"]);

        assert_eq!(lent, 1);
        assert_eq!(after_login, 0);
        assert!(again.is_ok());
        assert_eq!(trial_guids(&harness).len(), 1);
    }

    #[test]
    fn a_zero_mirror_lock_over_a_loan_that_was_the_whole_team_locks_nothing() {
        let mut harness = Harness::with_live_quest();
        let run = lock_mirror_avatar_team;
        run_exec(&mut harness, QUEST, MAIN, run, &["1"]).unwrap();

        let zero = run_exec(&mut harness, QUEST, MAIN, run, &["0"]);

        assert!(matches!(zero, Err(ExecError::Refused(Retcode::FAIL))));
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
        let list = |trials| TrialList { trials, own_traveler: None };
        let lists = [list(vec![shared, aether]), list(vec![shared, lumine])];
        let avatar_of = |trial: TrialId| Some(AvatarId(trial.0));
        let owning = |owned: u32| move |avatar: AvatarId| avatar.0 == owned || avatar.0 == 10035;

        let picked = |owned| pick_list(&lists, avatar_of, owning(owned)).cloned();

        assert_eq!(picked(10032), Some(lists[1].clone()));
        assert_eq!(picked(10031), Some(lists[0].clone()));
        assert_eq!(picked(1), Some(lists[0].clone()));
        assert_eq!(pick_list(&[], avatar_of, owning(1)), None);
    }
}
