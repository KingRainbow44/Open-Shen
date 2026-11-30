use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_proto::game::{
    RoleCombatAvatarType, RoleCombatCurLevel, RoleCombatLevel, RoleCombatTeamAvatar,
};
use open_shen_resources::{MultiTable, RoleCombatActRollRow, RoleCombatActRow, Table};
use open_shen_types::{AvatarId, DungeonId, Guid, Retcode};

use crate::cast::CastSource;
use crate::handlers::{current_row, lent_avatar, notify_data};
use crate::run::{Fight, RoleCombat, Run, RunState};
use crate::target::act_targets;
use crate::{OPEN_STATE, ScheduleId, TrialAvatarId};

/// The act team page's slot count.
const TEAM_SLOTS: usize = 4;

/// Checks a 24372 team against the run's cast; a guest counts as the avatar its trial lends.
pub(crate) fn check_fight_team(
    run: &Run,
    team: &[u32],
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Result<Vec<AvatarId>, Retcode> {
    if team.is_empty() || team.len() > TEAM_SLOTS {
        return Err(Retcode::FAIL);
    }

    let cast_avatar = |source: &CastSource| match *source {
        CastSource::Own(avatar) => Some(avatar),
        CastSource::Trial(trial) => trial_avatar(trial),
    };
    let mut checked = Vec::with_capacity(team.len());
    for &id in team {
        let avatar = AvatarId(id);
        let in_cast = run
            .cast
            .iter()
            .any(|source| cast_avatar(source) == Some(avatar));
        if !in_cast {
            return Err(Retcode::CAN_NOT_FIND_AVATAR);
        }
        if checked.contains(&avatar) {
            return Err(Retcode::FAIL);
        }
        checked.push(avatar);
    }

    Ok(checked)
}

/// 29804's dungeon: the run's current act in `Server/RoleCombatAct.json`, while its season runs.
pub fn act_dungeon(world: &World, player: Entity) -> Result<DungeonId, Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let run = world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
        .ok_or(Retcode::FAIL)?;
    let current = current_row(world).map(|row| ScheduleId(row.schedule_id));
    if current != Some(run.schedule) {
        return Err(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET);
    }
    if !run.state.is_ready() {
        return Err(Retcode::FAIL);
    }

    let data = &world.resource::<GameData>().0;
    dungeon_of_act(&data.role_combat().acts, run, run.act).ok_or(Retcode::FAIL)
}

/// For the game's seam: no season runs, or the player's run belongs to one that no longer does.
pub fn season_over(world: &World, player: Entity) -> bool {
    let Some(current) = current_row(world) else {
        return true;
    };

    world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
        .is_some_and(|run| run.schedule != ScheduleId(current.schedule_id))
}

/// For the game's seam once 29804 sent the player into `dungeon`: the fight starts on arrival.
pub fn begin_act(world: &mut World, player: Entity, dungeon: DungeonId) {
    with_fight(world, player, |run| run.fight = Fight::Entering(dungeon));
}

/// For the game's seam on joining a Theater act's scene; each arrival, a rejoin too, recounts.
pub fn arrive_in_act(world: &mut World, player: Entity, dungeon: DungeonId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.role_combat();

    let mut started = false;
    with_fight(world, player, |run| {
        started = run.arrive(dungeon);
        if run.fight == Fight::UnderWay {
            run.targets = act_row(&tables.acts, run, run.act)
                .map(|act| act_targets(tables, act))
                .unwrap_or_default();
        }
    });
    if started {
        mark_run(world, player);
        notify_data(world, player);
    }
}

/// For the game's seam on leaving a scene: a fight a loss kept for its retry ends.
pub fn leave_act(world: &mut World, player: Entity) {
    let mut finished = false;
    with_fight(world, player, |run| {
        run.leave();
        finished = run.finish_waiting();
    });
    if finished {
        mark_run(world, player);
        notify_data(world, player);
    }
}

fn mark_run(world: &mut World, player: Entity) {
    if let Some(mut role_combat) = world.get_mut::<RoleCombat>(player) {
        role_combat.set_changed();
    }
}

/// The fight is unsaved, so the save part is not marked for it; `mark_run` marks a state change.
fn with_fight(world: &mut World, player: Entity, change: impl FnOnce(&mut Run)) {
    let Some(mut role_combat) = world.get_mut::<RoleCombat>(player) else {
        return;
    };
    if let Some(run) = role_combat.bypass_change_detection().run.as_mut() {
        change(run);
    }
}

/// For the game's seam: a run is kept, finished or not.
pub fn has_run(world: &World, player: Entity) -> bool {
    world
        .get::<RoleCombat>(player)
        .is_some_and(|role_combat| role_combat.run.is_some())
}

/// A won settle pays only while the fight 29804 entered is under way.
pub fn act_under_way(world: &World, player: Entity) -> bool {
    world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
        .is_some_and(|run| run.fight == Fight::UnderWay)
}

/// The run's act team as cast slots, in team order; empty without a run or a team.
pub fn act_team(world: &World, player: Entity) -> Vec<CastSource> {
    let Some(run) = world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.as_ref())
    else {
        return Vec::new();
    };
    team_slots(run, &|trial| lent_avatar(world, trial))
}

/// One avatar with no cast slot, a guest whose trial row went missing, fields no team at all.
fn team_slots(
    run: &Run,
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Vec<CastSource> {
    run.team
        .iter()
        .map(|avatar| cast_slot(run, *avatar, trial_avatar))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// `validate_cast` keeps one character to one slot, so the avatar names it alone.
fn cast_slot(
    run: &Run,
    avatar: AvatarId,
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Option<CastSource> {
    run.cast.iter().copied().find(|source| match *source {
        CastSource::Own(own) => own == avatar,
        CastSource::Trial(trial) => trial_avatar(trial) == Some(avatar),
    })
}

/// The row of the act's rolled level when it names a dungeon, else the first row that does.
pub(crate) fn act_row<'a>(
    acts: &'a MultiTable<RoleCombatActRow>,
    run: &Run,
    act_index: u32,
) -> Option<&'a RoleCombatActRow> {
    let mut enterable = season_acts(acts, run, act_index)
        .iter()
        .filter(|act| act.dungeon_id.is_some());
    let first = enterable.clone().next();
    let rolled = run
        .rolled_level(act_index)
        .and_then(|level| enterable.find(|act| act.level_id == level));

    rolled.or(first)
}

/// Each act with a row rolls, by weight, one of its roll row's levels whose row names a dungeon.
pub(crate) fn roll_levels(
    acts: &MultiTable<RoleCombatActRow>,
    rolls: &Table<RoleCombatActRollRow>,
    run: &Run,
    rng: &mut WorldRng,
) -> Vec<u32> {
    let mut levels = Vec::new();
    for act_index in 1.. {
        let rows = season_acts(acts, run, act_index);
        if !rows.iter().any(|act| act.dungeon_id.is_some()) {
            break;
        }

        let enterable = |level_id| {
            rows.iter()
                .any(|act| act.level_id == level_id && act.dungeon_id.is_some())
        };
        let weighted: Vec<(u32, u32)> = season_roll(rolls, run, act_index)
            .into_iter()
            .flat_map(|roll| &roll.levels)
            .filter(|level| enterable(level.level_id))
            .map(|level| (level.level_id, level.weight))
            .collect();
        levels.push(rng.pick_weighted(&weighted).copied().unwrap_or(0));
    }

    levels
}

/// The act's rows of the run's season, else of season 0, a difficulty two seasons share.
fn season_acts<'a>(
    acts: &'a MultiTable<RoleCombatActRow>,
    run: &Run,
    act_index: u32,
) -> &'a [RoleCombatActRow] {
    let own = acts.get((run.schedule.0, run.difficulty.0, act_index));
    if own.is_empty() {
        return acts.get((0, run.difficulty.0, act_index));
    }
    own
}

/// The act's roll row of the run's season, else of season 0, as `season_acts`.
fn season_roll<'a>(
    rolls: &'a Table<RoleCombatActRollRow>,
    run: &Run,
    act_index: u32,
) -> Option<&'a RoleCombatActRollRow> {
    let own = rolls.get((run.schedule.0, run.difficulty.0, act_index));
    own.or_else(|| rolls.get((0, run.difficulty.0, act_index)))
}

fn dungeon_of_act(
    acts: &MultiTable<RoleCombatActRow>,
    run: &Run,
    act_index: u32,
) -> Option<DungeonId> {
    act_row(acts, run, act_index).and_then(|act| act.dungeon_id)
}

/// The coin a won act pays: the sum of its row's settle entries.
pub(crate) fn act_coin(act: &RoleCombatActRow) -> i64 {
    act.entries.iter().map(|entry| i64::from(entry.coin)).sum()
}

/// Every act of the run with a row, in order; an act before the current one is finished.
pub(crate) fn level_list(acts: &MultiTable<RoleCombatActRow>, run: &Run) -> Vec<RoleCombatLevel> {
    let mut levels = Vec::new();
    for act_index in 1.. {
        let Some(row) = act_row(acts, run, act_index) else {
            break;
        };
        levels.push(RoleCombatLevel {
            level_id: row.level_id,
            is_finish: act_index < run.act,
            ..RoleCombatLevel::default()
        });
    }

    levels
}

/// The act the run stands on; none once the run is finished.
pub(crate) fn cur_level(
    acts: &MultiTable<RoleCombatActRow>,
    run: &Run,
) -> Option<RoleCombatCurLevel> {
    if run.is_finished() {
        return None;
    }
    act_row(acts, run, run.act).map(|row| RoleCombatCurLevel {
        level_id: row.level_id,
        ..RoleCombatCurLevel::default()
    })
}

/// The event page's act; a finished run keeps its last, a `NONE` one 0 so Performance Prep opens.
pub(crate) fn cur_round(run: &Run) -> u32 {
    match run.state {
        RunState::None => 0,
        RunState::WaitAllFinish | RunState::AllFinish => run.act.saturating_sub(1),
        _ => run.act,
    }
}

/// 312's field 1: each won act moved the run on once, so the act alone keeps the count.
pub(crate) fn won_rounds(run: &Run) -> u32 {
    run.act.saturating_sub(1)
}

/// The act team page's Principal Cast; guests are left out, the page needs a guid the client holds.
pub(crate) fn team_avatar_list(
    run: &Run,
    guid_of: &impl Fn(AvatarId) -> Option<Guid>,
) -> Vec<RoleCombatTeamAvatar> {
    run.cast
        .iter()
        .filter_map(|source| match *source {
            CastSource::Own(avatar) => guid_of(avatar),
            CastSource::Trial(_) => None,
        })
        .map(|guid| RoleCombatTeamAvatar {
            avatar_guid: guid.0,
            avatar_type: RoleCombatAvatarType::FORMAL_MIRROR,
            ..RoleCombatTeamAvatar::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game::RoleCombatSelectAvatarReq;
    use open_shen_proto::game::role_combat_avatar_pick::Detail;
    use open_shen_proto::game::{RoleCombatAvatarPick, RoleCombatDataNotify, RoleCombatState};
    use open_shen_resources::RoleCombatRollLevel;
    use open_shen_types::{SceneId, Uid};

    use super::*;
    use crate::DifficultyId;
    use crate::testing::{self, ACT_DUNGEON, Harness, at};

    const FURINA: AvatarId = AvatarId(10_000_089);
    const BENNETT: AvatarId = AvatarId(10_000_032);
    const XIANGLING: AvatarId = AvatarId(10_000_023);
    const SUCROSE: AvatarId = AvatarId(10_000_043);
    const GUEST: TrialAvatarId = TrialAvatarId(6062);
    const GUEST_AVATAR: AvatarId = AvatarId(10_000_096);

    fn run() -> Run {
        let cast = vec![
            CastSource::Own(FURINA),
            CastSource::Own(BENNETT),
            CastSource::Own(XIANGLING),
            CastSource::Own(SUCROSE),
            CastSource::Trial(GUEST),
        ];
        Run::start(ScheduleId(31), DifficultyId(127), cast)
    }

    fn check(team: &[AvatarId]) -> Result<Vec<AvatarId>, Retcode> {
        let ids: Vec<u32> = team.iter().map(|avatar| avatar.0).collect();
        check_fight_team(&run(), &ids, &|trial| {
            (trial == GUEST).then_some(GUEST_AVATAR)
        })
    }

    #[test]
    fn a_team_of_cast_members_and_the_guest_s_avatar_is_kept_in_slot_order() {
        let team = [GUEST_AVATAR, FURINA, BENNETT, XIANGLING];

        assert_eq!(check(&team), Ok(team.to_vec()));
    }

    #[test]
    fn an_avatar_outside_the_cast_is_refused() {
        let team = [FURINA, AvatarId(10_000_002)];

        assert_eq!(check(&team), Err(Retcode::CAN_NOT_FIND_AVATAR));
    }

    #[test]
    fn a_guest_whose_trial_row_is_missing_fills_no_slot() {
        let ids = [GUEST_AVATAR.0, GUEST.0, 0];

        for id in ids {
            let checked = check_fight_team(&run(), &[id], &|_| None);

            assert_eq!(checked, Err(Retcode::CAN_NOT_FIND_AVATAR), "{id}");
        }
    }

    #[test]
    fn an_empty_team_a_repeated_avatar_or_a_fifth_slot_is_refused() {
        let five = [FURINA, BENNETT, XIANGLING, SUCROSE, GUEST_AVATAR];

        assert_eq!(check(&[]), Err(Retcode::FAIL));
        assert_eq!(check(&[FURINA, FURINA]), Err(Retcode::FAIL));
        assert_eq!(check(&five), Err(Retcode::FAIL));
    }

    fn act(schedule_id: u32, act_index: u32, dungeon_id: Option<u32>) -> RoleCombatActRow {
        RoleCombatActRow {
            schedule_id,
            difficulty_id: 127,
            act_index,
            scene_id: SceneId(48_001),
            dungeon_id: dungeon_id.map(DungeonId),
            ..RoleCombatActRow::default()
        }
    }

    fn acts(rows: Vec<RoleCombatActRow>) -> MultiTable<RoleCombatActRow> {
        MultiTable::from_rows("acts", rows)
    }

    #[test]
    fn the_run_s_act_enters_the_first_dungeon_its_rows_name() {
        let rows = vec![
            act(31, 1, None),
            act(31, 1, Some(150)),
            act(31, 2, Some(151)),
        ];

        assert_eq!(dungeon_of_act(&acts(rows), &run(), 1), Some(DungeonId(150)));
    }

    #[test]
    fn the_first_row_in_file_order_wins_over_a_lower_level_id() {
        let higher = RoleCombatActRow {
            level_id: 902,
            ..act(31, 1, Some(150))
        };
        let lower = RoleCombatActRow {
            level_id: 901,
            ..act(31, 1, Some(151))
        };

        let dungeon = dungeon_of_act(&acts(vec![higher, lower]), &run(), 1);

        assert_eq!(dungeon, Some(DungeonId(150)));
    }

    #[test]
    fn an_act_without_a_row_or_a_dungeon_has_none() {
        let rows = vec![act(31, 1, None), act(31, 2, Some(151))];

        assert_eq!(dungeon_of_act(&acts(rows), &run(), 1), None);
        assert_eq!(dungeon_of_act(&acts(Vec::new()), &run(), 2), None);
    }

    #[test]
    fn another_season_s_or_difficulty_s_act_is_not_the_run_s() {
        let other_difficulty = RoleCombatActRow {
            difficulty_id: 126,
            ..act(31, 1, Some(150))
        };
        let rows = vec![act(30, 1, Some(149)), other_difficulty];

        assert_eq!(dungeon_of_act(&acts(rows), &run(), 1), None);
    }

    #[test]
    fn an_act_without_rows_of_the_run_s_season_takes_the_season_0_rows() {
        let shared = acts(vec![act(0, 1, Some(160)), act(30, 1, Some(149))]);
        let both = acts(vec![act(0, 1, Some(160)), act(31, 1, Some(150))]);

        assert_eq!(dungeon_of_act(&shared, &run(), 1), Some(DungeonId(160)));
        assert_eq!(dungeon_of_act(&both, &run(), 1), Some(DungeonId(150)));
    }

    #[test]
    fn a_won_act_pays_the_sum_of_its_entries() {
        let entry = |key, coin| open_shen_resources::RoleCombatActEntry { key, coin };
        let paying = RoleCombatActRow {
            entries: vec![entry(1, 120), entry(2, 30)],
            ..act(31, 1, Some(149))
        };

        assert_eq!(act_coin(&paying), 150);
        assert_eq!(act_coin(&act(31, 1, Some(149))), 0);
    }

    fn rolled_acts() -> MultiTable<RoleCombatActRow> {
        let level = |act_index, level_id, dungeon_id| RoleCombatActRow {
            level_id,
            ..act(31, act_index, dungeon_id)
        };
        acts(vec![
            level(1, 901, Some(149)),
            level(1, 911, Some(150)),
            level(1, 921, None),
            level(2, 902, Some(151)),
        ])
    }

    fn roll(act_index: u32, levels: &[(u32, u32)]) -> RoleCombatActRollRow {
        let level = |&(level_id, weight)| RoleCombatRollLevel { level_id, weight };
        RoleCombatActRollRow {
            schedule_id: 31,
            difficulty_id: 127,
            act_index,
            levels: levels.iter().map(level).collect(),
        }
    }

    fn rolls(rows: Vec<RoleCombatActRollRow>) -> Table<RoleCombatActRollRow> {
        Table::from_rows("rolls", rows).unwrap()
    }

    #[test]
    fn an_act_rolls_only_a_weighted_level_whose_row_names_a_dungeon() {
        let weights = [(901, 0), (911, 4), (921, 9), (999, 9)];
        let rolls = rolls(vec![roll(1, &weights)]);

        for seed in 0..32 {
            let mut rng = WorldRng::from_seed(seed);

            let levels = roll_levels(&rolled_acts(), &rolls, &run(), &mut rng);

            assert_eq!(levels, [911, 0], "seed {seed}");
        }
    }

    #[test]
    fn an_act_rolls_each_of_its_weighted_levels() {
        let rolls = rolls(vec![roll(1, &[(901, 1), (911, 1)]), roll(2, &[(902, 1)])]);

        let mut seen = BTreeSet::new();
        for seed in 0..64 {
            let mut rng = WorldRng::from_seed(seed);
            seen.insert(roll_levels(&rolled_acts(), &rolls, &run(), &mut rng));
        }

        assert_eq!(seen, BTreeSet::from([vec![901, 902], vec![911, 902]]));
    }

    #[test]
    fn without_roll_rows_or_another_run_s_rolls_nothing_is_rolled() {
        let other = RoleCombatActRollRow {
            difficulty_id: 126,
            ..roll(1, &[(911, 1)])
        };
        let mut rng = WorldRng::from_seed(1);

        let none = roll_levels(&rolled_acts(), &rolls(Vec::new()), &run(), &mut rng);
        let others = roll_levels(&rolled_acts(), &rolls(vec![other]), &run(), &mut rng);
        let no_acts = roll_levels(&acts(Vec::new()), &rolls(Vec::new()), &run(), &mut rng);

        assert_eq!((none, others), (vec![0, 0], vec![0, 0]));
        assert!(no_acts.is_empty());
    }

    #[test]
    fn an_act_without_a_roll_row_of_the_run_s_season_rolls_the_season_0_row() {
        let shared = |levels| RoleCombatActRollRow {
            schedule_id: 0,
            ..roll(1, levels)
        };
        let fallback = rolls(vec![shared(&[(911, 1)])]);
        let exact = rolls(vec![shared(&[(911, 1)]), roll(1, &[(901, 1)])]);
        let mut rng = WorldRng::from_seed(1);

        let from_shared = roll_levels(&rolled_acts(), &fallback, &run(), &mut rng);
        let from_exact = roll_levels(&rolled_acts(), &exact, &run(), &mut rng);

        assert_eq!((from_shared, from_exact), (vec![911, 0], vec![901, 0]));
    }

    #[test]
    fn season_0_act_rows_are_rolled_and_entered_without_rows_of_the_run_s_season() {
        let level = |level_id, dungeon_id| RoleCombatActRow {
            level_id,
            ..act(0, 1, Some(dungeon_id))
        };
        let acts = acts(vec![level(901, 149), level(911, 150)]);
        let rolls = rolls(vec![roll(1, &[(911, 1)])]);
        let mut rolled = run();

        rolled.levels = roll_levels(&acts, &rolls, &rolled, &mut WorldRng::from_seed(1));

        assert_eq!(rolled.levels, [911]);
        assert_eq!(dungeon_of_act(&acts, &rolled, 1), Some(DungeonId(150)));
    }

    #[test]
    fn the_rolled_level_s_row_is_the_act_s_and_an_unknown_one_falls_back_to_the_first() {
        let acts = rolled_acts();
        let mut rolled = run();
        rolled.levels = vec![911, 999];
        let mut gone = run();
        gone.levels = vec![921];

        let level = |run: &Run, act_index| act_row(&acts, run, act_index).map(|row| row.level_id);

        assert_eq!(
            (level(&rolled, 1), level(&rolled, 2)),
            (Some(911), Some(902))
        );
        assert_eq!((level(&gone, 1), level(&run(), 1)), (Some(901), Some(901)));
        assert_eq!(dungeon_of_act(&acts, &rolled, 1), Some(DungeonId(150)));
        assert_eq!(cur_level(&acts, &rolled), cur(911));
    }

    fn level(level_id: u32, is_finish: bool) -> RoleCombatLevel {
        RoleCombatLevel {
            level_id,
            is_finish,
            ..RoleCombatLevel::default()
        }
    }

    fn cur(level_id: u32) -> Option<RoleCombatCurLevel> {
        Some(RoleCombatCurLevel {
            level_id,
            ..RoleCombatCurLevel::default()
        })
    }

    fn three_acts() -> MultiTable<RoleCombatActRow> {
        let level = |act_index, level_id, dungeon_id| RoleCombatActRow {
            level_id,
            ..act(31, act_index, dungeon_id)
        };
        acts(vec![
            level(1, 901, None),
            level(1, 911, Some(149)),
            level(2, 902, Some(150)),
            level(3, 903, Some(151)),
        ])
    }

    #[test]
    fn a_new_run_lists_every_act_unfinished_and_stands_on_the_first() {
        let acts = three_acts();

        let listed = level_list(&acts, &run());

        let expected = [level(911, false), level(902, false), level(903, false)];
        assert_eq!(listed, expected);
        assert_eq!(cur_level(&acts, &run()), cur(911));
    }

    #[test]
    fn the_acts_before_the_current_one_are_finished() {
        let acts = three_acts();
        let mut run = run();
        run.act = 3;

        let listed = level_list(&acts, &run);

        let expected = [level(911, true), level(902, true), level(903, false)];
        assert_eq!(listed, expected);
        assert_eq!(cur_level(&acts, &run), cur(903));
    }

    #[test]
    fn a_run_past_its_last_act_has_every_act_finished_and_no_current_one() {
        let acts = three_acts();
        let mut run = run();
        run.act = 4;
        run.state = RunState::AllFinish;

        let expected = [level(911, true), level(902, true), level(903, true)];
        assert_eq!(level_list(&acts, &run), expected);
        assert_eq!(cur_level(&acts, &run), None);
    }

    #[test]
    fn a_finished_run_has_no_current_act_even_where_its_act_has_a_row() {
        let mut run = run();
        run.act = 2;
        run.state = RunState::AllFinish;

        assert_eq!(cur_level(&three_acts(), &run), None);
    }

    #[test]
    fn the_round_is_the_act_the_run_stands_on_and_a_finished_run_keeps_its_last() {
        let mut run = run();
        assert_eq!(cur_round(&run), 1);

        run.act = 3;
        assert_eq!(cur_round(&run), 3);

        run.act = 4;
        run.state = RunState::AllFinish;
        assert_eq!(cur_round(&run), 3);
    }

    #[test]
    fn a_run_in_state_none_has_round_zero_so_performance_prep_still_opens() {
        let mut run = run();
        run.act = 2;
        run.state = RunState::None;

        assert_eq!(cur_round(&run), 0);
    }

    #[test]
    fn the_list_stops_at_the_first_act_without_a_row_and_skips_other_runs_acts() {
        let row = |schedule_id, difficulty_id, act_index, level_id| RoleCombatActRow {
            difficulty_id,
            level_id,
            ..act(schedule_id, act_index, Some(149))
        };
        let rows = vec![
            row(31, 127, 1, 911),
            row(30, 127, 2, 902),
            row(31, 128, 2, 912),
            row(31, 127, 3, 903),
        ];

        assert_eq!(level_list(&acts(rows), &run()), [level(911, false)]);
        assert!(level_list(&acts(Vec::new()), &run()).is_empty());
        assert_eq!(cur_level(&acts(Vec::new()), &run()), None);
    }

    fn guid_of(avatar: AvatarId) -> Option<Guid> {
        [FURINA, BENNETT, XIANGLING, SUCROSE]
            .iter()
            .position(|own| *own == avatar)
            .map(|seq| Guid::new(Uid(10_001), seq as u32 + 1))
    }

    fn team_avatar(seq: u32) -> RoleCombatTeamAvatar {
        RoleCombatTeamAvatar {
            avatar_guid: Guid::new(Uid(10_001), seq).0,
            avatar_type: RoleCombatAvatarType::FORMAL_MIRROR,
            use_time: 0,
            ..RoleCombatTeamAvatar::default()
        }
    }

    #[test]
    fn the_team_page_lists_each_own_cast_member_by_its_guid_unused_and_leaves_the_guest_out() {
        let listed = team_avatar_list(&run(), &guid_of);
        assert_eq!(listed, (1..=4).map(team_avatar).collect::<Vec<_>>());
    }

    #[test]
    fn an_own_cast_member_without_a_guid_is_left_off_the_team_page() {
        let guid_of = |avatar| guid_of(avatar).filter(|_| avatar != BENNETT);
        let listed = team_avatar_list(&run(), &guid_of);
        assert_eq!(listed, [team_avatar(1), team_avatar(3), team_avatar(4)]);
    }

    #[test]
    fn a_won_act_s_run_enters_the_next_act_s_dungeon() {
        let mut harness = started();
        let player = harness.player;
        harness.fight_in(ACT_DUNGEON);

        crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Success, 95);

        let next = act_dungeon(&harness.world, player);
        assert_eq!(next, Ok(testing::SECOND_ACT_DUNGEON));
    }

    #[test]
    fn a_lost_act_s_run_enters_the_same_act_again() {
        let mut harness = started();
        let player = harness.player;
        harness.fight_in(ACT_DUNGEON);

        crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Fail, 95);
        leave_act(&mut harness.world, player);

        assert_eq!(act_dungeon(&harness.world, player), Ok(ACT_DUNGEON));
    }

    #[test]
    fn winning_the_last_act_finishes_the_run_and_enters_no_act() {
        let mut harness = started();
        let player = harness.player;
        harness.fight_in(ACT_DUNGEON);
        crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Success, 95);
        harness.fight_in(testing::SECOND_ACT_DUNGEON);

        crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Success, 95);

        let run = harness.world.get::<RoleCombat>(player).unwrap().run.clone();
        assert_eq!(run.map(|run| run.state), Some(RunState::WaitAllFinish));
        assert_eq!(act_dungeon(&harness.world, player), Err(Retcode::FAIL));
    }

    fn sent_states(harness: &mut Harness) -> Vec<RoleCombatState> {
        let sent = harness.sent_of::<RoleCombatDataNotify>();
        let state = |notify: RoleCombatDataNotify| notify.data.unwrap_or_default().state;
        sent.into_iter().map(state).collect()
    }

    #[test]
    fn leaving_the_last_won_act_finishes_the_run_and_tells_the_client() {
        let mut harness = started();
        let player = harness.player;
        for dungeon in [ACT_DUNGEON, testing::SECOND_ACT_DUNGEON] {
            harness.fight_in(dungeon);
            crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Success, 95);
        }
        harness.settle();
        harness.sent();

        leave_act(&mut harness.world, player);
        harness.settle();
        let left = sent_states(&mut harness);
        leave_act(&mut harness.world, player);
        harness.settle();

        assert_eq!(left, [RoleCombatState::ALL_FINISH]);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn arriving_in_the_entered_act_sends_the_run_ready_to_fight_and_a_rejoin_sends_nothing() {
        let mut harness = started();
        let player = harness.player;
        harness.settle();
        harness.sent();

        harness.fight_in(ACT_DUNGEON);
        harness.settle();
        let arrived = sent_states(&mut harness);
        arrive_in_act(&mut harness.world, player, ACT_DUNGEON);
        harness.settle();

        assert_eq!(arrived, [RoleCombatState::READY_ENTER_FIGHT]);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_won_act_s_run_picking_an_avatar_or_cards_still_enters_its_next_act() {
        let mut harness = started();
        let player = harness.player;
        harness.fight_in(ACT_DUNGEON);
        crate::on_act_settled(&mut harness.world, player, crate::ActOutcome::Success, 95);
        let picking_avatar = act_dungeon(&harness.world, player);
        set_state(&mut harness, RunState::ReadySelectCard);

        let picking_cards = act_dungeon(&harness.world, player);

        let next = Ok(testing::SECOND_ACT_DUNGEON);
        assert_eq!((picking_avatar, picking_cards), (next, next));
    }

    #[test]
    fn the_fight_is_under_way_from_the_arrival_in_the_entered_act_until_it_is_left() {
        let mut harness = started();
        let player = harness.player;

        begin_act(&mut harness.world, player, ACT_DUNGEON);
        let entering = act_under_way(&harness.world, player);
        arrive_in_act(&mut harness.world, player, ACT_DUNGEON);
        let arrived = act_under_way(&harness.world, player);
        leave_act(&mut harness.world, player);

        assert_eq!((entering, arrived), (false, true));
        assert!(!act_under_way(&harness.world, player));
    }

    #[test]
    fn a_theater_dungeon_29804_did_not_enter_starts_no_fight() {
        let mut harness = started();
        let player = harness.player;

        arrive_in_act(&mut harness.world, player, ACT_DUNGEON);

        assert!(!act_under_way(&harness.world, player));
    }

    #[test]
    fn a_team_with_a_guest_whose_trial_row_went_missing_fields_no_slot_at_all() {
        let mut run = run();
        run.team = vec![FURINA, GUEST_AVATAR];
        let lent = |trial| (trial == GUEST).then_some(GUEST_AVATAR);

        let full = team_slots(&run, &lent);
        let missing = team_slots(&run, &|_| None);

        let expected = [CastSource::Own(FURINA), CastSource::Trial(GUEST)];
        assert_eq!(full, expected);
        assert!(missing.is_empty());
    }

    #[test]
    fn a_running_season_s_run_enters_its_act_s_dungeon() {
        let harness = started();

        assert_eq!(act_dungeon(&harness.world, harness.player), Ok(ACT_DUNGEON));
    }

    #[test]
    fn an_ended_season_a_finished_run_or_a_closed_theater_enters_no_act() {
        let mut ended = started();
        ended.set_now(at("2026-12-15 12:00:00"));
        let mut finished = started();
        set_state(&mut finished, RunState::AllFinish);
        let mut closed = started();
        closed.close_theater();

        let refused =
            [ended, finished, closed].map(|harness| act_dungeon(&harness.world, harness.player));

        let expected = [
            Err(Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET),
            Err(Retcode::FAIL),
            Err(Retcode::OPEN_STATE_NOT_OPEN),
        ];
        assert_eq!(refused, expected);
    }

    #[test]
    fn a_season_is_over_once_no_season_or_another_one_than_the_run_s_runs() {
        let running = started();
        let no_run = Harness::new();
        let mut ended = started();
        ended.set_now(at("2026-12-15 12:00:00"));
        let mut other = started();
        set_schedule(&mut other, ScheduleId(30));
        let mut ended_without_a_run = Harness::new();
        ended_without_a_run.set_now(at("2026-12-15 12:00:00"));

        let over = [running, no_run, ended, other, ended_without_a_run]
            .map(|harness| season_over(&harness.world, harness.player));

        assert_eq!(over, [false, false, true, true, true]);
    }

    fn started() -> Harness {
        let mut harness = Harness::new();
        let pick = RoleCombatAvatarPick {
            detail: Some(Detail::AvatarId(testing::FURINA.0)),
            ..RoleCombatAvatarPick::default()
        };
        harness.select(RoleCombatSelectAvatarReq {
            pick_list: vec![pick],
            difficulty_id: testing::DIFFICULTY,
            ..RoleCombatSelectAvatarReq::default()
        });
        harness
    }

    fn set_state(harness: &mut Harness, state: RunState) {
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().state = state;
    }

    fn set_schedule(harness: &mut Harness, schedule: ScheduleId) {
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().schedule = schedule;
    }
}
