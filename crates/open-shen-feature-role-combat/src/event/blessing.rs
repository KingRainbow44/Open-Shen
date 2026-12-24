//! The Brilliant Blessings: the step each one offers next, and what the owned ones do in an act.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{RoleCombatBuildRow, RoleCombatBuildTagRow, RoleCombatTables};
use open_shen_types::AvatarId;

use crate::run::Run;

/// The level abilities clamp their value here, and `RoleCombatBuildExtra` ends here.
const MAX_LEVEL: u32 = 35;
const LEVEL_GROUP: &str = "ActivityAbility_RoleCombat_BlessingRestrain";
/// Adds the level's attributes once more to a special guest star.
const GUEST_LEVEL_GROUP: &str = "ActivityAbility_RoleCombat_BlessingRestrain_Special";
const LEVEL_VALUE: &str = "SGV_RoleCombat_Blessing_TotalLevel";
const STRENGTH_VALUE: &str = "SGV_RoleCombat_Blessing_Amount";

/// What the blessings of a run put on the team that fights an act.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActBlessings {
    /// Ability groups of the team entity.
    pub team_groups: BTreeSet<String>,
    /// Server global values of the team entity.
    pub team_values: BTreeMap<String, f32>,
    pub avatar_groups: Vec<(AvatarId, String)>,
}

impl Run {
    /// Each blessing's next step.
    pub(crate) fn next_steps<'a>(
        &self,
        tables: &'a RoleCombatTables,
    ) -> Vec<&'a RoleCombatBuildTagRow> {
        self.build_groups(tables)
            .iter()
            .filter_map(|group| {
                let step = self.blessing_step(tables, *group) + 1;
                let mut steps = tables.build_tags.iter();

                steps.find(|tag| tag.group == *group && tag.step == step && self.may_open(tag))
            })
            .collect()
    }

    fn may_open(&self, tag: &RoleCombatBuildTagRow) -> bool {
        let mut needed = tag.needed_build_ids.iter();

        tag.needed_build_ids.is_empty() || needed.any(|build| self.builds.contains(build))
    }

    /// How many steps of a blessing the run took.
    fn blessing_step(&self, tables: &RoleCombatTables, group: u32) -> u32 {
        let taken = tables
            .build_tags
            .iter()
            .filter(|tag| tag.group == group)
            .filter(|tag| tag.build_ids.iter().any(|id| self.builds.contains(id)))
            .count();

        u32::try_from(taken).unwrap_or(u32::MAX)
    }

    /// Each blessing the run owns with its step.
    pub(crate) fn blessing_steps(&self, tables: &RoleCombatTables) -> Vec<(u32, u32)> {
        self.build_groups(tables)
            .iter()
            .map(|group| (*group, self.blessing_step(tables, *group)))
            .filter(|(_, step)| *step > 0)
            .collect()
    }

    /// One per build, more for each alternate past the difficulty's count, and what caches add.
    pub(crate) fn blessing_level(&self, tables: &RoleCombatTables) -> u32 {
        let per_alternate = tables
            .difficulties
            .get(self.difficulty.0)
            .map_or(0, |row| row.extra_alternate_levels);
        let builds = u32::try_from(self.builds.len()).unwrap_or(u32::MAX);

        (self.extra_alternates * per_alternate)
            .saturating_add(builds + self.effects.blessing_levels)
            .min(MAX_LEVEL)
    }

    pub(crate) fn act_blessings(&self, tables: &RoleCombatTables) -> ActBlessings {
        let builds: Vec<&RoleCombatBuildRow> = self
            .builds
            .iter()
            .filter_map(|id| tables.builds.get(*id))
            .collect();
        let level = self.blessing_level(tables);
        if level == 0 {
            return ActBlessings::default();
        }

        let strength = builds.iter().filter(|build| build.strengthens_all).count();
        // In the order they were taken: a later build may switch an earlier one's value off.
        let mut team_values: BTreeMap<String, f32> = builds
            .iter()
            .flat_map(|build| build.team_values.iter().cloned())
            .collect();
        team_values.insert(LEVEL_VALUE.to_owned(), level as f32);
        team_values.insert(STRENGTH_VALUE.to_owned(), strength as f32);

        let team_groups = builds
            .iter()
            .map(|build| build.ability_group.clone())
            .chain([LEVEL_GROUP.to_owned()])
            .collect();
        let avatar_groups = self
            .special_guests(tables)
            .into_iter()
            .map(|avatar| (avatar, GUEST_LEVEL_GROUP.to_owned()))
            .collect();

        ActBlessings { team_groups, team_values, avatar_groups }
    }

    /// The special guest stars of the act's team.
    fn special_guests(&self, tables: &RoleCombatTables) -> Vec<AvatarId> {
        let guests = self.season_guests(tables);
        let team = self.team.iter().copied();

        team.filter(|avatar| guests.contains(&avatar.0)).collect()
    }

    /// The avatar ids of the season's special guest stars.
    pub(crate) fn season_guests<'a>(&self, tables: &'a RoleCombatTables) -> &'a [u32] {
        tables
            .schedules
            .get(self.schedule.id)
            .and_then(|season| tables.avatar_configs.get(season.avatar_config_id))
            .map_or(&[], |config| &config.special_guest_ids)
    }

    fn build_groups<'a>(&self, tables: &'a RoleCombatTables) -> &'a [u32] {
        tables
            .difficulties
            .get(self.difficulty.0)
            .map_or(&[], |row| &row.build_groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn owning(builds: &[u32]) -> Run {
        Run { builds: builds.to_vec(), ..run_at_start() }
    }

    fn next(builds: &[u32]) -> Vec<u32> {
        let tables = role_combat_tables();
        let run = owning(builds);

        run.next_steps(&tables).iter().map(|tag| tag.id).collect()
    }

    #[test]
    fn each_blessing_offers_its_steps_in_order_and_its_last_one_by_the_path_taken() {
        let [first, second] = STREAM_PATHS;

        assert_eq!(next(&[]), [1, 6]);
        assert_eq!(next(&[STREAM_ORIGIN]), [2, 6]);
        assert_eq!(next(&[STREAM_ORIGIN, first]), [3, 6]);
        assert_eq!(next(&[STREAM_ORIGIN, first, STREAM_EVOLUTION]), [4, 6]);
        assert_eq!(next(&[STREAM_ORIGIN, second, STREAM_EVOLUTION]), [5, 6]);
        assert_eq!(
            next(&[STREAM_ORIGIN, first, STREAM_EVOLUTION, STREAM_ENDS[0]]),
            [6]
        );
    }

    #[test]
    fn the_blessing_level_counts_each_build_once_and_each_extra_alternate_twice() {
        let tables = role_combat_tables();
        let mut run = owning(&[STREAM_ORIGIN, STREAM_PATHS[0]]);
        let alone = run.blessing_level(&tables);
        run.extra_alternates = 2;

        assert_eq!((alone, run.blessing_level(&tables)), (2, 6));
        assert_eq!(run.blessing_steps(&tables), [(STREAM_BLESSING, 2)]);
        run.extra_alternates = 99;
        assert_eq!(run.blessing_level(&tables), MAX_LEVEL);
    }

    #[test]
    fn a_run_without_a_blessing_level_puts_nothing_on_the_team() {
        let blessings = owning(&[]).act_blessings(&role_combat_tables());

        assert_eq!(blessings, ActBlessings::default());
    }

    #[test]
    fn a_later_build_overrides_an_earlier_one_s_value_and_evolutions_add_strength() {
        let run = owning(&[
            STREAM_ORIGIN,
            STREAM_PATHS[0],
            STREAM_EVOLUTION,
            STREAM_ENDS[0],
            BLOOM_EVOLUTION,
        ]);

        let blessings = run.act_blessings(&role_combat_tables());

        let values = [
            ("SGV_Stream_Base", 1.0),
            ("SGV_Stream_Lv1_A", 0.0),
            ("SGV_Stream_Lv2_A", 1.0),
            (LEVEL_VALUE, 5.0),
            (STRENGTH_VALUE, 2.0),
        ];
        let values = values.map(|(key, value)| (key.to_owned(), value));
        assert_eq!(blessings.team_values, BTreeMap::from(values));
        let groups = [STREAM_GROUP, BLOOM_GROUP, LEVEL_GROUP].map(str::to_owned);
        assert_eq!(blessings.team_groups, BTreeSet::from(groups));
    }

    #[test]
    fn only_a_special_guest_star_of_the_team_gets_the_level_twice() {
        let mut run = owning(&[STREAM_ORIGIN]);
        run.team = vec![FURINA, ALTERNATE];

        let blessings = run.act_blessings(&role_combat_tables());

        assert_eq!(
            blessings.avatar_groups,
            [(ALTERNATE, GUEST_LEVEL_GROUP.to_owned())]
        );
    }
}
