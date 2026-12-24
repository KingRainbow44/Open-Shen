//! An act's star targets: judged by the server, reported only as finished in the settle.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::RoleCombatLevelTarget;
use open_shen_resources::{RoleCombatExtraLevelTargetRow, RoleCombatTables};
use tracing::warn;

use crate::fight::settle::ActReport;
use crate::run::{Fight, RoleCombat};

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

/// What a target asks for, by its row's `type` and params.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TargetRule {
    /// The act won within this many seconds.
    Within(u32),
    Kills(u32),
    /// The monolith at this percent or more.
    GuardHp(u32),
    Reactions {
        kinds: Vec<ReactionKind>,
        count: u32,
    },
}

impl TargetRule {
    /// `None` for a type no season since the third asks for, or params that don't parse.
    pub(crate) fn of(row: &RoleCombatExtraLevelTargetRow) -> Option<Self> {
        let number = |index: usize| -> Option<u32> { row.params.get(index)?.parse().ok() };
        match row.kind.as_str() {
            "TIME" | "TIMEV2" => number(0).map(Self::Within),
            "PROTECT_TARGET_HP_REMAIN" => number(0).map(Self::GuardHp),
            // Braces with monster ids limit it to those, and no level asks for that.
            "KILL_MONSTER" if row.params.first()? == "{}" => number(1).map(Self::Kills),
            "TRIGGER_ELEMENT_REACTION" => {
                let codes = row.params.first()?.strip_prefix('{')?.strip_suffix('}')?;
                let kinds = codes
                    .split(',')
                    .map(|code| ReactionKind::from_code(code.trim().parse().ok()?))
                    .collect::<Option<Vec<_>>>()?;
                let count = number(1).filter(|count| *count > 0)?;

                Some(Self::Reactions { kinds, count })
            }
            _ => None,
        }
    }
}

/// One target and what this attempt counted toward it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TargetProgress {
    pub(crate) id: u32,
    pub(crate) coin: u32,
    /// `None` is a target we can't judge, which stays unfinished.
    pub(crate) rule: Option<TargetRule>,
    pub(crate) reached: u32,
}

impl TargetProgress {
    pub(crate) fn is_finished(&self, report: &ActReport) -> bool {
        match &self.rule {
            Some(TargetRule::Within(seconds)) => report.use_time <= *seconds,
            Some(TargetRule::GuardHp(percent)) => report.guard_hp >= *percent,
            Some(TargetRule::Kills(count) | TargetRule::Reactions { count, .. }) => {
                self.reached >= *count
            }
            None => false,
        }
    }

    fn count(&mut self, reaction: Option<ReactionKind>) {
        let counts = match (&self.rule, reaction) {
            (Some(TargetRule::Kills(_)), None) => true,
            (Some(TargetRule::Reactions { kinds, .. }), Some(kind)) => kinds.contains(&kind),
            _ => false,
        };
        if counts {
            self.reached += 1;
        }
    }
}

/// The targets of a level, each counted from 0.
pub(crate) fn level_targets(tables: &RoleCombatTables, level: u32) -> Vec<TargetProgress> {
    let Some(level) = tables.levels.get(level) else {
        return Vec::new();
    };

    let mut targets = Vec::new();
    for row in level
        .target_ids
        .iter()
        .filter_map(|id| tables.targets.get(*id))
    {
        let rule = TargetRule::of(row);
        if rule.is_none() {
            warn!(
                "target {} of level {} cannot be judged: {} {:?}",
                row.id, level.id, row.kind, row.params
            );
        }

        targets.push(TargetProgress { id: row.id, coin: row.coin, rule, reached: 0 });
    }

    targets
}

/// The settle's entries of a won act.
pub(crate) fn settled_targets(
    targets: &[TargetProgress],
    report: &ActReport,
) -> Vec<RoleCombatLevelTarget> {
    targets
        .iter()
        .map(|target| RoleCombatLevelTarget {
            target_id: target.id,
            coin: target.coin,
            is_finish: target.is_finished(report),
            ..RoleCombatLevelTarget::default()
        })
        .collect()
}

/// For the game's seam: one reaction by the player's team, nothing outside a fight.
pub fn count_reaction(world: &mut World, player: Entity, kind: ReactionKind) {
    count(world, player, Some(kind));
}

/// For the game's seam: one of the act's opponents died.
pub fn count_kill(world: &mut World, player: Entity) {
    count(world, player, None);
}

/// The counts are unsaved, so the save part is not marked for them.
fn count(world: &mut World, player: Entity, reaction: Option<ReactionKind>) {
    let Some(mut role_combat) = world.get_mut::<RoleCombat>(player) else {
        return;
    };

    let Some(run) = role_combat.bypass_change_detection().run.as_mut() else {
        return;
    };

    if run.fight == Fight::UnderWay {
        for target in &mut run.targets {
            target.count(reaction);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fight::settle::ActOutcome;
    use crate::testing::*;

    fn rule(kind: &str, params: &[&str]) -> Option<TargetRule> {
        let row = RoleCombatExtraLevelTargetRow {
            kind: kind.to_owned(),
            params: params.iter().map(|param| (*param).to_owned()).collect(),
            ..RoleCombatExtraLevelTargetRow::default()
        };

        TargetRule::of(&row)
    }

    #[test]
    fn a_target_row_reads_its_type_and_params() {
        let reactions = TargetRule::Reactions {
            kinds: vec![ReactionKind::Swirl, ReactionKind::Frozen],
            count: 20,
        };

        assert_eq!(rule("TIME", &["75", ""]), Some(TargetRule::Within(75)));
        assert_eq!(rule("TIMEV2", &["65", ""]), Some(TargetRule::Within(65)));
        assert_eq!(
            rule("PROTECT_TARGET_HP_REMAIN", &["35", ""]),
            Some(TargetRule::GuardHp(35))
        );
        assert_eq!(
            rule("KILL_MONSTER", &["{}", "18"]),
            Some(TargetRule::Kills(18))
        );
        assert_eq!(
            rule("TRIGGER_ELEMENT_REACTION", &["{1,10}", "20"]),
            Some(reactions)
        );
    }

    #[test]
    fn another_type_or_unreadable_params_cannot_be_judged() {
        let cases: [(&str, &[&str]); 6] = [
            ("NO_DAMAGE", &["", ""]),
            ("TIME", &["", ""]),
            ("KILL_MONSTER", &["{21010402}", "6"]),
            ("TRIGGER_ELEMENT_REACTION", &["1,10", "20"]),
            ("TRIGGER_ELEMENT_REACTION", &["{12}", "20"]),
            ("TRIGGER_ELEMENT_REACTION", &["{1}", "0"]),
        ];

        for (kind, params) in cases {
            assert_eq!(rule(kind, params), None, "{kind} {params:?}");
        }
    }

    fn report(use_time: u32, guard_hp: u32) -> ActReport {
        ActReport { outcome: ActOutcome::Success, use_time, guard_hp }
    }

    fn progress(rule: Option<TargetRule>, reached: u32) -> TargetProgress {
        TargetProgress { id: 1, coin: 0, rule, reached }
    }

    #[test]
    fn time_and_monolith_targets_are_judged_by_the_act_s_report() {
        let within = progress(Some(TargetRule::Within(75)), 0);
        let guard = progress(Some(TargetRule::GuardHp(35)), 0);

        assert!(within.is_finished(&report(75, 0)) && !within.is_finished(&report(76, 0)));
        assert!(guard.is_finished(&report(0, 35)) && !guard.is_finished(&report(0, 34)));
    }

    #[test]
    fn a_target_we_cannot_judge_is_never_finished() {
        assert!(!progress(None, 99).is_finished(&report(0, 100)));
    }

    fn reached(harness: &Harness) -> Vec<(u32, u32)> {
        let role_combat = harness.world.get::<RoleCombat>(harness.player).unwrap();
        let run = role_combat.run.as_ref().unwrap();

        run.targets
            .iter()
            .map(|target| (target.id, target.reached))
            .collect()
    }

    #[test]
    fn kills_and_reactions_count_toward_their_own_targets_while_the_fight_is_under_way() {
        let mut harness = in_act();
        let player = harness.player;

        count_kill(&mut harness.world, player);
        count_reaction(&mut harness.world, player, ReactionKind::Swirl);
        count_reaction(&mut harness.world, player, ReactionKind::Melt);
        let counted = reached(&harness);
        crate::leave_act(&mut harness.world, player);
        count_kill(&mut harness.world, player);

        assert_eq!(
            counted,
            [(TIME_TARGET, 0), (KILL_TARGET, 1), (SWIRL_TARGET, 1)]
        );
        assert_eq!(reached(&harness), counted);
    }

    #[test]
    fn a_rejoin_of_the_act_starts_its_targets_over() {
        let mut harness = in_act();
        let player = harness.player;
        count_kill(&mut harness.world, player);

        crate::arrive_in_act(&mut harness.world, player, ACT_DUNGEON);

        assert_eq!(
            reached(&harness),
            [(TIME_TARGET, 0), (KILL_TARGET, 0), (SWIRL_TARGET, 0)]
        );
    }
}
