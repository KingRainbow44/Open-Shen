//! The team's moon phase and Hexenzirkel counters.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::game::{
    TeamHexenzirkelChangeNotify, TeamHexenzirkelInfo, TeamMoonPhaseChangeNotify,
};
use open_shen_resources::{FeatureTagGroups, HexenzirkelTopicRow, Table};
use open_shen_types::AvatarId;

use crate::avatar::{AvatarDepots, ProudSkillId};

/// `MOON_PHASE_CONST_VALUE_FEATURE_TAG_ID`: an avatar's feature tag group holds it.
const MOON_PHASE_FEATURE_TAG: u32 = 2001;

/// `MOON_PHASE_CONST_VALUE_MOON_PHASE_TEAM_ID`: the party's own moonsign.
const MOON_PHASE_TEAM_TYPE: u32 = 10000;

/// `MOON_PHASE_CONST_VALUE_MOON_PHASE_DAMSELETTE_ID`: the moonsign the Damselette lends.
const MOON_PHASE_DAMSELETTE_TYPE: u32 = 20000;

/// `MOON_PHASE_CONST_VALUE_LEVEL_RANGE`: "Ascendant Gleam", which the blessing always gives.
const FULL_MOON_PHASE: u32 = 2;

/// `HexenzirkelOverallExcelConfigData`: the abilities ask for no level above it.
const FULL_HEXENZIRKEL: u32 = 2;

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

/// What the abilities read from the team entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamCounters {
    pub moon_phase: MoonPhase,
    pub hexenzirkel: u32,
}

#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamCounterAvatars {
    pub moon_phase: BTreeSet<AvatarId>,
    /// A Hexenzirkel avatar counts only once its quest opened this passive.
    pub hexenzirkel: BTreeSet<ProudSkillId>,
}

/// A field avatar as the counters read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CounterMember {
    pub avatar_id: AvatarId,
    pub passives: BTreeSet<ProudSkillId>,
}

impl CounterMember {
    fn of(world: &World, avatar: Entity) -> Option<Self> {
        let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
        let depots = world.get::<AvatarDepots>(avatar);
        let state = depots.and_then(AvatarDepots::current_state);
        let passives = state.map(|state| state.inherent_proud.clone());

        Some(Self { avatar_id, passives: passives.unwrap_or_default() })
    }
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
        let hexenzirkel = topics
            .iter()
            .map(|topic| ProudSkillId(topic.skill_id))
            .collect();

        Self { moon_phase, hexenzirkel }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CounterLevels {
    pub moon_phase: u32,
    pub hexenzirkel: u32,
}

/// How many of `team` each counter lists.
///
/// The Hexenzirkel level stops at its full one.
pub fn counter_levels(lists: &TeamCounterAvatars, team: &[CounterMember]) -> CounterLevels {
    let count = |members: usize| u32::try_from(members).unwrap_or(u32::MAX);
    let moonsigns = team
        .iter()
        .filter(|member| lists.moon_phase.contains(&member.avatar_id));
    let witches = team
        .iter()
        .filter(|member| !lists.hexenzirkel.is_disjoint(&member.passives));

    CounterLevels {
        moon_phase: count(moonsigns.count()),
        hexenzirkel: count(witches.count()).min(FULL_HEXENZIRKEL),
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

/// Tells the player the counters of their field and returns what it told.
///
/// The client sums the Hexenzirkel info's two counts, so the level goes in the first alone.
pub fn notify_counters(
    world: &mut World,
    player: Entity,
    field: &[Entity],
    blessing: Blessing,
) -> TeamCounters {
    let team: Vec<CounterMember> = field
        .iter()
        .filter_map(|avatar| CounterMember::of(world, *avatar))
        .collect();
    let lists = world
        .get_resource::<TeamCounterAvatars>()
        .cloned()
        .unwrap_or_default();
    let levels = counter_levels(&lists, &team);
    let phase = MoonPhase::of(levels.moon_phase, blessing);
    let counters = TeamCounters { moon_phase: phase, hexenzirkel: levels.hexenzirkel };

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return counters;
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

    counters
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{AbilityTables, FeatureTagGroupRow};

    use super::*;
    use crate::basic::born::set_born_data;
    use crate::basic::testing::{AETHER, Harness, NOW, test_pack};
    use crate::scene_progress::tests::HEXENZIRKEL_SKILL;
    use crate::team::active_avatars;

    const MOON: AvatarId = AvatarId(10000116);
    const WITCH: AvatarId = AvatarId(10000022);
    const PLAIN: AvatarId = AvatarId(10000005);
    const WITCH_SKILL: ProudSkillId = ProudSkillId(225101);
    const PLAIN_SKILL: ProudSkillId = ProudSkillId(222101);

    fn lists() -> TeamCounterAvatars {
        TeamCounterAvatars {
            moon_phase: BTreeSet::from([MOON]),
            hexenzirkel: BTreeSet::from([WITCH_SKILL]),
        }
    }

    fn member(avatar_id: AvatarId, passives: &[ProudSkillId]) -> CounterMember {
        CounterMember {
            avatar_id,
            passives: passives.iter().copied().collect(),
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

    fn hexenzirkel_levels(harness: &mut Harness) -> Vec<u32> {
        let sent = harness.sent().into_iter();
        let notifies = sent.filter_map(|packet| TeamHexenzirkelChangeNotify::try_from(packet).ok());

        notifies
            .map(|notify| notify.info.unwrap().hexenzirkel_level)
            .collect()
    }

    #[test]
    fn the_hexenzirkel_notify_counts_a_field_avatar_once_it_holds_the_passive() {
        let mut harness = Harness::spawned();
        set_born_data(&mut harness.world, harness.player, AETHER, "Aether").unwrap();
        harness.settle();
        harness.sent();
        harness.world.insert_resource(lists());

        notify_team(&mut harness, Blessing::None);
        let without = hexenzirkel_levels(&mut harness);
        let lead = active_avatars(&harness.world, harness.player)[0];
        let mut depots = harness.world.get_mut::<AvatarDepots>(lead).unwrap();
        let current = depots.current;
        let state = depots.depots.get_mut(&current).unwrap();
        state.inherent_proud.insert(WITCH_SKILL);

        notify_team(&mut harness, Blessing::None);
        let with = hexenzirkel_levels(&mut harness);

        assert_eq!([without, with], [[0], [1]]);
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
        let passive = ProudSkillId(HEXENZIRKEL_SKILL);
        assert_eq!(lists.hexenzirkel, BTreeSet::from([passive]));
        assert!(!without.world.contains_resource::<TeamCounterAvatars>());
    }

    #[test]
    fn counter_levels_count_only_listed_team_avatars() {
        let moon = member(MOON, &[]);
        let witch = member(WITCH, &[PLAIN_SKILL, WITCH_SKILL]);
        let team = [moon.clone(), witch, member(PLAIN, &[]), moon];

        let levels = counter_levels(&lists(), &team);

        assert_eq!(levels, CounterLevels { moon_phase: 2, hexenzirkel: 1 });
        let empty = counter_levels(&TeamCounterAvatars::default(), &team);
        assert_eq!(empty, CounterLevels::default());
    }

    #[test]
    fn a_hexenzirkel_avatar_without_its_passive_is_not_counted() {
        let team = [member(WITCH, &[PLAIN_SKILL]), member(WITCH, &[])];

        let levels = counter_levels(&lists(), &team);

        assert_eq!(levels.hexenzirkel, 0);
    }

    #[test]
    fn the_hexenzirkel_level_stops_at_two() {
        let witch = member(WITCH, &[WITCH_SKILL]);
        let teams = [1, 2, 3, 4].map(|members| vec![witch.clone(); members]);

        let levels = teams.map(|team| counter_levels(&lists(), &team).hexenzirkel);

        assert_eq!(levels, [1, 2, 2, 2]);
    }

    #[test]
    fn the_counter_lists_come_from_the_feature_tags_and_topics() {
        let row = |group_id: AvatarId, tag_ids: Vec<u32>| FeatureTagGroupRow {
            group_id: group_id.0,
            tag_ids,
        };

        let rows = vec![row(MOON, vec![1003, 2001]), row(PLAIN, vec![1003])];
        let tags = FeatureTagGroups::from_rows("groups", rows).unwrap();
        let topic = HexenzirkelTopicRow { avatar_id: WITCH, skill_id: WITCH_SKILL.0 };
        let topics = Table::from_rows("topics", vec![topic]).unwrap();

        let built = TeamCounterAvatars::from_tables([MOON, WITCH, PLAIN], &tags, &topics);

        assert_eq!(built, lists());
    }
}
