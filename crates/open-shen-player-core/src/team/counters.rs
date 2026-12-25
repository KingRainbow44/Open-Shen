//! The team's moon phase and Hexenzirkel counters.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::game::{
    TeamHexenzirkelChangeNotify, TeamHexenzirkelInfo, TeamMoonPhaseChangeNotify,
};
use open_shen_resources::{FeatureTagGroups, HexenzirkelTopicRow, Table};
use open_shen_types::AvatarId;

/// `MOON_PHASE_CONST_VALUE_FEATURE_TAG_ID`: an avatar's feature tag group holds it.
const MOON_PHASE_FEATURE_TAG: u32 = 2001;

/// `MOON_PHASE_CONST_VALUE_MOON_PHASE_TEAM_ID`: the party's own moonsign.
const MOON_PHASE_TEAM_TYPE: u32 = 10000;

/// `MOON_PHASE_CONST_VALUE_MOON_PHASE_DAMSELETTE_ID`: the moonsign the Damselette lends.
const MOON_PHASE_DAMSELETTE_TYPE: u32 = 20000;

/// `MOON_PHASE_CONST_VALUE_LEVEL_RANGE`: "Ascendant Gleam", which the blessing always gives.
const FULL_MOON_PHASE: u32 = 2;

/// What the Damselette's blessing does for the party now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blessing {
    None,
    Working,
    /// Just over, which the client tells the player.
    RanOut,
}

/// The party's phase, a `MoonPhaseTypeExcelConfigData` row and its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoonPhase {
    pub kind: u32,
    pub level: u32,
}

impl MoonPhase {
    fn of(moonsign_avatars: u32, blessing: Blessing) -> Self {
        if blessing == Blessing::Working {
            return Self {
                kind: MOON_PHASE_DAMSELETTE_TYPE,
                level: FULL_MOON_PHASE,
            };
        }

        Self {
            kind: MOON_PHASE_TEAM_TYPE,
            level: moonsign_avatars.min(FULL_MOON_PHASE),
        }
    }
}

#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamCounterAvatars {
    pub moon_phase: BTreeSet<AvatarId>,
    pub hexenzirkel: BTreeSet<AvatarId>,
}

impl TeamCounterAvatars {
    /// From 7.2's client tables.
    ///
    /// An avatar's feature tag group id is its avatar id.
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

        Self { moon_phase, hexenzirkel }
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

/// The pack's lists.
///
/// Skipped for a test pack without the ability area.
pub(super) fn insert_lists(world: &mut World, _: &WorldInit) {
    let Some(data) = world.get_resource::<GameData>().map(|data| data.0.clone()) else {
        return;
    };

    let Some(ability) = data.try_ability() else {
        return;
    };

    let avatars = data.avatar().avatars.iter().map(|row| row.id);
    let topics = &data.scene().hexenzirkel_topics;
    let lists = TeamCounterAvatars::from_tables(avatars, &ability.feature_tags, topics);
    world.insert_resource(lists);
}

/// Tells the player the counters of their field and returns the moon phase it told.
///
/// 7.2 sums the Hexenzirkel info's two counts, so the level goes in the first alone.
pub fn notify_counters(
    world: &mut World,
    player: Entity,
    field: &[Entity],
    blessing: Blessing,
) -> MoonPhase {
    let team: Vec<AvatarId> = field
        .iter()
        .filter_map(|avatar| world.get::<Avatar>(*avatar).map(|avatar| avatar.avatar_id))
        .collect();
    let lists = world
        .get_resource::<TeamCounterAvatars>()
        .cloned()
        .unwrap_or_default();
    let levels = counter_levels(&lists, &team);
    let phase = MoonPhase::of(levels.moon_phase, blessing);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return phase;
    };

    // The flag without an end time is what shows "the blessing has faded".
    let moon_phase = TeamMoonPhaseChangeNotify {
        moon_phase_type: phase.kind,
        moon_phase_level: phase.level,
        is_activate_damselette_free_moon_phase: blessing == Blessing::RanOut,
        ..TeamMoonPhaseChangeNotify::default()
    };

    send(world, Recipient::Player(uid), moon_phase);

    let info = TeamHexenzirkelInfo {
        hexenzirkel_level: levels.hexenzirkel,
        ..TeamHexenzirkelInfo::default()
    };

    let hexenzirkel = TeamHexenzirkelChangeNotify {
        info: Some(info),
        ..TeamHexenzirkelChangeNotify::default()
    };

    send(world, Recipient::Player(uid), hexenzirkel);

    phase
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{AbilityTables, FeatureTagGroupRow};

    use super::*;
    use crate::basic::born::set_born_data;
    use crate::basic::testing::{AETHER, Harness, NOW, test_pack};
    use crate::scene_progress::tests::HEXENZIRKEL_AVATAR;
    use crate::team::active_avatars;

    const MOON: AvatarId = AvatarId(10000116);
    const WITCH: AvatarId = AvatarId(10000022);
    const PLAIN: AvatarId = AvatarId(10000005);

    fn lists() -> TeamCounterAvatars {
        TeamCounterAvatars {
            moon_phase: BTreeSet::from([MOON]),
            hexenzirkel: BTreeSet::from([WITCH]),
        }
    }

    fn notify_team(harness: &mut Harness, blessing: Blessing) {
        let team = active_avatars(&harness.world, harness.player);
        notify_counters(&mut harness.world, harness.player, &team, blessing);
    }

    fn moon_phase_notifies(harness: &mut Harness) -> Vec<TeamMoonPhaseChangeNotify> {
        harness
            .sent()
            .into_iter()
            .filter_map(|packet| packet.try_into().ok())
            .collect()
    }

    #[test]
    fn the_moon_phase_notify_counts_the_field_s_moon_phase_avatars() {
        let mut harness = Harness::spawned();
        set_born_data(&mut harness.world, harness.player, AETHER, "Aether").unwrap();
        harness.settle();
        harness.sent();

        notify_team(&mut harness, Blessing::None);
        let without = moon_phase_notifies(&mut harness);
        harness.world.insert_resource(TeamCounterAvatars {
            moon_phase: BTreeSet::from([AETHER]),
            hexenzirkel: BTreeSet::new(),
        });

        notify_team(&mut harness, Blessing::None);
        let with = moon_phase_notifies(&mut harness);

        let notify = |moon_phase_level| TeamMoonPhaseChangeNotify {
            moon_phase_type: MOON_PHASE_TEAM_TYPE,
            moon_phase_level,
            ..TeamMoonPhaseChangeNotify::default()
        };

        assert_eq!(without, [notify(0)]);
        assert_eq!(with, [notify(1)]);
    }

    #[test]
    fn a_phase_is_full_at_two_moonsign_avatars_or_under_the_blessing() {
        let own = [0, 1, 2, 4].map(|avatars| MoonPhase::of(avatars, Blessing::None));
        let blessed = MoonPhase::of(0, Blessing::Working);

        let party = |level| MoonPhase { kind: 10000, level };
        assert_eq!(own, [party(0), party(1), party(2), party(2)]);
        assert_eq!(blessed, MoonPhase { kind: 20000, level: 2 });
    }

    #[test]
    fn a_blessing_that_ran_out_is_told_with_the_party_s_own_phase() {
        let mut harness = Harness::spawned();
        harness.sent();

        notify_team(&mut harness, Blessing::RanOut);

        let sent = moon_phase_notifies(&mut harness);
        let faded = TeamMoonPhaseChangeNotify {
            moon_phase_type: MOON_PHASE_TEAM_TYPE,
            is_activate_damselette_free_moon_phase: true,
            ..TeamMoonPhaseChangeNotify::default()
        };
        assert_eq!(sent, [faded]);
    }

    #[test]
    fn the_hexenzirkel_notify_counts_the_field_s_hexenzirkel_avatars() {
        let mut harness = Harness::spawned();
        set_born_data(&mut harness.world, harness.player, AETHER, "Aether").unwrap();
        harness.settle();
        harness.sent();
        harness.world.insert_resource(TeamCounterAvatars {
            moon_phase: BTreeSet::new(),
            hexenzirkel: BTreeSet::from([AETHER]),
        });

        notify_team(&mut harness, Blessing::None);

        let sent: Vec<TeamHexenzirkelChangeNotify> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| packet.try_into().ok())
            .collect();
        let info = TeamHexenzirkelInfo {
            hexenzirkel_level: 1,
            ..TeamHexenzirkelInfo::default()
        };

        let notify = TeamHexenzirkelChangeNotify {
            info: Some(info),
            ..TeamHexenzirkelChangeNotify::default()
        };

        assert_eq!(sent, [notify]);
    }

    #[test]
    fn a_world_lists_the_pack_s_moon_phase_and_hexenzirkel_avatars() {
        let mut pack = test_pack();
        let row = FeatureTagGroupRow {
            group_id: AETHER.0,
            tag_ids: vec![MOON_PHASE_FEATURE_TAG],
        };

        let feature_tags = FeatureTagGroups::from_rows("groups", vec![row]).unwrap();
        pack.set_ability(AbilityTables { feature_tags, ..AbilityTables::default() });
        let harness = Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true);
        let without = Harness::spawned();

        let lists = harness.world.resource::<TeamCounterAvatars>();

        assert_eq!(lists.moon_phase, BTreeSet::from([AETHER]));
        assert_eq!(lists.hexenzirkel, BTreeSet::from([HEXENZIRKEL_AVATAR]));
        assert!(!without.world.contains_resource::<TeamCounterAvatars>());
    }

    #[test]
    fn counter_levels_count_only_listed_team_avatars() {
        let levels = counter_levels(&lists(), &[MOON, WITCH, PLAIN, MOON]);

        assert_eq!(levels, CounterLevels { moon_phase: 2, hexenzirkel: 1 });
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
