//! An act's reaction targets: counted by the server, reported only as finished in 677.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::RoleCombatLevelTarget;
use open_shen_resources::{RoleCombatActRow, RoleCombatExtraLevelTargetRow, RoleCombatTables};
use tracing::warn;

use crate::run::{Fight, RoleCombat};

const REACTION_TARGET: &str = "TRIGGER_ELEMENT_REACTION";

/// A Theater target's reaction kind, the braced codes of its first param, named by the 7.2 text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionKind {
    Swirl = 1,
    Crystallize = 2,
    Overloaded = 3,
    Vaporize = 4,
    Melt = 5,
    Burning = 6,
    ElectroCharged = 7,
    Superconduct = 8,
    /// Quicken, Aggravate and Spread.
    Catalyze = 9,
    Frozen = 10,
    /// Bloom, Burgeon and Hyperbloom.
    Bloom = 11,
}

impl ReactionKind {
    const ALL: [Self; 11] = [
        Self::Swirl,
        Self::Crystallize,
        Self::Overloaded,
        Self::Vaporize,
        Self::Melt,
        Self::Burning,
        Self::ElectroCharged,
        Self::Superconduct,
        Self::Catalyze,
        Self::Frozen,
        Self::Bloom,
    ];

    fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u32 == code)
    }
}

/// A `TRIGGER_ELEMENT_REACTION` row: any of `kinds`, `count` times, showing its row's `coin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReactionTarget {
    pub(crate) id: u32,
    pub(crate) kinds: Vec<ReactionKind>,
    pub(crate) count: u32,
    pub(crate) coin: u32,
}

/// `None` for another type, or params other than `["{1,3}", "20", ...]` with a count above 0.
pub(crate) fn reaction_target(row: &RoleCombatExtraLevelTargetRow) -> Option<ReactionTarget> {
    if row.kind != REACTION_TARGET {
        return None;
    }
    let [kinds, count, ..] = row.params.as_slice() else {
        return None;
    };

    let codes = kinds.strip_prefix('{')?.strip_suffix('}')?;
    let kinds = codes
        .split(',')
        .map(|code| ReactionKind::from_code(code.trim().parse().ok()?))
        .collect::<Option<Vec<_>>>()?;
    let count = count.parse().ok().filter(|count| *count > 0)?;

    Some(ReactionTarget {
        id: row.id,
        kinds,
        count,
        coin: row.coin,
    })
}

/// One act target and the reactions counted toward it in this attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TargetProgress {
    pub(crate) target: ReactionTarget,
    pub(crate) reached: u32,
}

impl TargetProgress {
    pub(crate) fn is_finished(&self) -> bool {
        self.reached >= self.target.count
    }
}

/// The reaction targets of the act row's level, in its lists' order, each counted from 0.
pub(crate) fn act_targets(
    tables: &RoleCombatTables,
    act: &RoleCombatActRow,
) -> Vec<TargetProgress> {
    let Some(level) = tables.levels.get(act.level_id) else {
        return Vec::new();
    };

    let mut progress: Vec<TargetProgress> = Vec::new();
    for id in level.target_ids() {
        if progress.iter().any(|known| known.target.id == id) {
            continue;
        }
        let Some(row) = tables.targets.get(id) else {
            continue;
        };
        match reaction_target(row) {
            Some(target) => progress.push(TargetProgress { target, reached: 0 }),
            None if row.kind == REACTION_TARGET => {
                warn!(
                    "reaction target {id} of level {} has params {:?}",
                    level.id, row.params
                );
            }
            None => {}
        }
    }

    progress
}

/// 677's entries: each target with the coin of the act entry keyed by its id, else its row's.
pub(crate) fn settled_targets(
    progress: &[TargetProgress],
    act: Option<&RoleCombatActRow>,
) -> Vec<RoleCombatLevelTarget> {
    progress
        .iter()
        .map(|progress| RoleCombatLevelTarget {
            target_id: progress.target.id,
            coin: entry_coin(act, progress.target.id).unwrap_or(progress.target.coin),
            is_finish: progress.is_finished(),
            ..RoleCombatLevelTarget::default()
        })
        .collect()
}

fn entry_coin(act: Option<&RoleCombatActRow>, id: u32) -> Option<u32> {
    let entry = act?.entries.iter().find(|entry| entry.key == id)?;
    Some(entry.coin)
}

/// The coin of the act row's entries keyed by a reaction target still short of its count.
pub(crate) fn withheld_coin(progress: &[TargetProgress], act: &RoleCombatActRow) -> i64 {
    let unfinished = |key| {
        progress
            .iter()
            .any(|progress| progress.target.id == key && !progress.is_finished())
    };
    act.entries
        .iter()
        .filter(|entry| unfinished(entry.key))
        .map(|entry| i64::from(entry.coin))
        .sum()
}

/// For the game's seam: one reaction by the player's team; nothing while no fight is under way.
pub fn count_reaction(world: &mut World, player: Entity, kind: ReactionKind) {
    let Some(mut role_combat) = world.get_mut::<RoleCombat>(player) else {
        return;
    };
    // The counts are unsaved, so the save part is not marked for them.
    let Some(run) = role_combat.bypass_change_detection().run.as_mut() else {
        return;
    };
    if run.fight != Fight::UnderWay {
        return;
    }

    for progress in &mut run.targets {
        if progress.target.kinds.contains(&kind) {
            progress.reached = progress.reached.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{RoleCombatActEntry, RoleCombatLevelRow, Table};

    use super::*;
    use crate::settle::{ActOutcome, on_act_settled};
    use crate::testing::*;

    const ROW_COIN: u32 = 20;

    fn row(id: u32, kind: &str, params: &[&str]) -> RoleCombatExtraLevelTargetRow {
        RoleCombatExtraLevelTargetRow {
            id,
            kind: kind.to_owned(),
            params: params.iter().map(|param| (*param).to_owned()).collect(),
            coin: ROW_COIN,
        }
    }

    fn reaction(id: u32, kinds: &[ReactionKind], count: u32) -> ReactionTarget {
        ReactionTarget {
            id,
            kinds: kinds.to_vec(),
            count,
            coin: ROW_COIN,
        }
    }

    #[test]
    fn a_reaction_target_reads_its_braced_kinds_its_count_and_its_row_s_coin() {
        let target = row(50, REACTION_TARGET, &["{1,3,10}", "20", "", ""]);

        let read = reaction_target(&target);

        let kinds = [
            ReactionKind::Swirl,
            ReactionKind::Overloaded,
            ReactionKind::Frozen,
        ];
        assert_eq!(read, Some(reaction(50, &kinds, 20)));
    }

    #[test]
    fn every_code_from_1_to_11_is_a_kind_and_no_other() {
        let codes: Vec<_> = (0..=12).map(ReactionKind::from_code).collect();

        let mut expected = vec![None];
        expected.extend(ReactionKind::ALL.map(Some));
        expected.push(None);
        assert_eq!(codes, expected);
    }

    #[test]
    fn another_type_or_unreadable_params_make_no_reaction_target() {
        let rows = [
            row(12, "DIE", &["1", ""]),
            row(13, REACTION_TARGET, &["{12}", "20"]),
            row(13, REACTION_TARGET, &["{1", "20"]),
            row(13, REACTION_TARGET, &["{}", "20"]),
            row(13, REACTION_TARGET, &["{1}", "0"]),
            row(13, REACTION_TARGET, &["{1}", "many"]),
            row(13, REACTION_TARGET, &["{1}"]),
        ];

        let read: Vec<_> = rows.iter().map(reaction_target).collect();

        assert_eq!(read, vec![None; rows.len()]);
    }

    fn tables_with(level: RoleCombatLevelRow) -> RoleCombatTables {
        let targets = vec![
            row(3, "TIME", &["45", ""]),
            row(12, "DIE", &["1", ""]),
            row(13, REACTION_TARGET, &["{1}", "20"]),
            row(50, REACTION_TARGET, &["{4,7}", "5"]),
        ];
        RoleCombatTables {
            levels: Table::from_rows("levels", vec![level]).unwrap(),
            targets: Table::from_rows("targets", targets).unwrap(),
            ..RoleCombatTables::default()
        }
    }

    fn act_of_level(level_id: u32) -> RoleCombatActRow {
        RoleCombatActRow {
            level_id,
            ..RoleCombatActRow::default()
        }
    }

    #[test]
    fn an_act_counts_its_level_s_reaction_targets_once_each_in_list_order() {
        let level = RoleCombatLevelRow {
            id: 901,
            first_target_ids: vec![3, 50],
            second_target_ids: vec![12, 13, 404],
            third_target_ids: vec![50],
        };
        let tables = tables_with(level);

        let targets = act_targets(&tables, &act_of_level(901));

        let ids: Vec<_> = targets.iter().map(|progress| progress.target.id).collect();
        assert_eq!(ids, [50, 13]);
        assert!(targets.iter().all(|progress| progress.reached == 0));
        assert!(act_targets(&tables, &act_of_level(902)).is_empty());
    }

    fn progress(id: u32, count: u32, reached: u32) -> TargetProgress {
        TargetProgress {
            target: reaction(id, &[ReactionKind::Swirl], count),
            reached,
        }
    }

    #[test]
    fn a_settled_target_is_finished_at_its_count_and_shows_its_entry_s_coin_over_its_row_s() {
        let act = RoleCombatActRow {
            entries: vec![RoleCombatActEntry { key: 13, coin: 30 }],
            ..RoleCombatActRow::default()
        };

        let settled = settled_targets(&[progress(13, 5, 5), progress(50, 5, 4)], Some(&act));

        let shown: Vec<_> = settled
            .iter()
            .map(|target| (target.target_id, target.coin, target.is_finish))
            .collect();
        assert_eq!(shown, [(13, 30, true), (50, ROW_COIN, false)]);
    }

    #[test]
    fn only_the_entries_of_unfinished_reaction_targets_are_withheld() {
        let entry = |key, coin| RoleCombatActEntry { key, coin };
        let act = RoleCombatActRow {
            entries: vec![entry(3, 100), entry(13, 30), entry(50, 40)],
            ..RoleCombatActRow::default()
        };

        let withheld = withheld_coin(&[progress(13, 5, 5), progress(50, 5, 4)], &act);

        assert_eq!(withheld, 40);
    }

    /// A run of Furina, standing in act 1 as 29804 leaves it.
    fn in_act() -> Harness {
        let mut harness = Harness::new();
        harness.select(furina_pick());
        harness.fight_in(ACT_DUNGEON);
        harness.sent();
        harness
    }

    fn react(harness: &mut Harness, kind: ReactionKind, times: u32) {
        for _ in 0..times {
            count_reaction(&mut harness.world, harness.player, kind);
        }
    }

    fn won_targets(harness: &mut Harness) -> Vec<(u32, bool)> {
        let player = harness.player;
        let info = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95).unwrap();
        info.target_list
            .iter()
            .map(|target| (target.target_id, target.is_finish))
            .collect()
    }

    fn won_coin(harness: &mut Harness) -> u32 {
        let player = harness.player;
        let info = on_act_settled(&mut harness.world, player, ActOutcome::Success, 95).unwrap();
        info.coin_num
    }

    #[test]
    fn a_reaction_target_s_entry_coin_is_paid_only_once_it_is_finished() {
        let (mut short, mut finished) = (in_act(), in_act());

        let count = SWIRL_OR_OVERLOADED_COUNT;
        react(&mut short, ReactionKind::Overloaded, count - 1);
        react(&mut finished, ReactionKind::Overloaded, count);

        let paid = [won_coin(&mut short), won_coin(&mut finished)];
        assert_eq!(paid, [ACT_COIN, ACT_COIN + SWIRL_OR_OVERLOADED_COIN]);
    }

    #[test]
    fn reactions_of_a_target_s_kinds_finish_it_at_its_count() {
        let mut harness = in_act();

        react(&mut harness, ReactionKind::Swirl, SWIRL_COUNT);
        react(&mut harness, ReactionKind::Melt, SWIRL_OR_OVERLOADED_COUNT);
        react(&mut harness, ReactionKind::Overloaded, 1);

        let expected = [(SWIRL_TARGET, true), (SWIRL_OR_OVERLOADED_TARGET, true)];
        assert_eq!(won_targets(&mut harness), expected);
    }

    #[test]
    fn a_target_short_of_its_count_is_reported_unfinished() {
        let mut harness = in_act();

        react(
            &mut harness,
            ReactionKind::Overloaded,
            SWIRL_OR_OVERLOADED_COUNT - 1,
        );

        let expected = [(SWIRL_TARGET, false), (SWIRL_OR_OVERLOADED_TARGET, false)];
        assert_eq!(won_targets(&mut harness), expected);
    }

    fn reached(harness: &Harness) -> Vec<u32> {
        let role_combat = harness.world.get::<RoleCombat>(harness.player).unwrap();
        let run = role_combat.run.as_ref().unwrap();
        run.targets
            .iter()
            .map(|progress| progress.reached)
            .collect()
    }

    #[test]
    fn reactions_after_the_fight_ended_count_nothing() {
        let mut harness = in_act();
        let player = harness.player;
        on_act_settled(&mut harness.world, player, ActOutcome::Cancel, 95);

        react(&mut harness, ReactionKind::Swirl, SWIRL_COUNT);

        assert_eq!(reached(&harness), [0, 0]);
    }

    #[test]
    fn a_rejoin_of_the_act_starts_its_targets_over() {
        let mut harness = in_act();
        react(&mut harness, ReactionKind::Swirl, SWIRL_COUNT);

        crate::arrive_in_act(&mut harness.world, harness.player, ACT_DUNGEON);

        assert_eq!(won_targets(&mut harness)[0], (SWIRL_TARGET, false));
    }
}
