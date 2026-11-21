//! The avatars the team's moon phase and Hexenzirkel counters count; their notifies lack 7.2 ids.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::{FeatureTagGroups, HexenzirkelTopicRow, Table};
use open_shen_types::AvatarId;

/// `MOON_PHASE_CONST_VALUE_FEATURE_TAG_ID`: an avatar's feature tag group holds it.
const MOON_PHASE_FEATURE_TAG: u32 = 2001;

#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamCounterAvatars {
    pub moon_phase: BTreeSet<AvatarId>,
    pub hexenzirkel: BTreeSet<AvatarId>,
}

impl TeamCounterAvatars {
    /// From 7.2's client tables; an avatar's feature tag group id is its avatar id.
    pub fn from_tables(
        avatars: impl IntoIterator<Item = AvatarId>,
        feature_tags: &FeatureTagGroups,
        topics: &Table<HexenzirkelTopicRow>,
    ) -> Self {
        let moon_phase = avatars
            .into_iter()
            .filter(|id| feature_tags.tags(id.0).contains(&MOON_PHASE_FEATURE_TAG))
            .collect();
        let hexenzirkel = topics.iter().map(|topic| topic.avatar_id).collect();

        Self {
            moon_phase,
            hexenzirkel,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CounterLevels {
    pub moon_phase: u32,
    pub hexenzirkel: u32,
}

/// How many of `team` each counter lists.
pub fn counter_levels(lists: &TeamCounterAvatars, team: &[AvatarId]) -> CounterLevels {
    let count = |listed: &BTreeSet<AvatarId>| {
        let members = team.iter().filter(|id| listed.contains(id)).count();
        u32::try_from(members).unwrap_or(u32::MAX)
    };

    CounterLevels {
        moon_phase: count(&lists.moon_phase),
        hexenzirkel: count(&lists.hexenzirkel),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::FeatureTagGroupRow;

    use super::*;

    const MOON: AvatarId = AvatarId(10000116);
    const WITCH: AvatarId = AvatarId(10000022);
    const PLAIN: AvatarId = AvatarId(10000005);

    fn lists() -> TeamCounterAvatars {
        TeamCounterAvatars {
            moon_phase: BTreeSet::from([MOON]),
            hexenzirkel: BTreeSet::from([WITCH]),
        }
    }

    #[test]
    fn counter_levels_count_only_listed_team_avatars() {
        let levels = counter_levels(&lists(), &[MOON, WITCH, PLAIN, MOON]);

        assert_eq!(
            levels,
            CounterLevels {
                moon_phase: 2,
                hexenzirkel: 1,
            }
        );
        let empty = counter_levels(&TeamCounterAvatars::default(), &[MOON, WITCH]);
        assert_eq!(empty, CounterLevels::default());
    }

    #[test]
    fn the_counter_lists_come_from_the_feature_tags_and_topics() {
        let row = |group_id: AvatarId, tag_ids: Vec<u32>| FeatureTagGroupRow {
            group_id: group_id.0,
            tag_ids,
        };
        let rows = vec![row(MOON, vec![1003, 2001]), row(PLAIN, vec![1003])];
        let tags = FeatureTagGroups::from_rows("groups", rows).unwrap();
        let topic = HexenzirkelTopicRow { avatar_id: WITCH };
        let topics = Table::from_rows("topics", vec![topic]).unwrap();

        let built = TeamCounterAvatars::from_tables([MOON, WITCH, PLAIN], &tags, &topics);

        assert_eq!(built, lists());
    }
}
