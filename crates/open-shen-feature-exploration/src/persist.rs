//! The save parts: area points on the world owner, reputation and the handbook on each player.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::MainQuestId;

use crate::CityId;
use crate::explore::{AreaExplore, AreaPoints};
use crate::investigation::{ChapterRecord, Investigations};
use crate::proto::{
    AreaBin, CityReputationBin, ExploreCompBin, InvestigationBin, InvestigationCompBin,
    ReputationCompBin,
};
use crate::reputation::{CityReputation, Reputation};

/// The owner's big world areas, so a guest neither loads nor overwrites them.
pub const EXPLORE: PersistEntry = PersistEntry {
    tag: "feature-exploration/explore",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<AreaExplore>(cx),
    save: |cx, out| {
        let explore = cx.root().get::<AreaExplore>().cloned().unwrap_or_default();
        explore_to_bin(&explore).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = explore_from_bin(ExploreCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const REPUTATION: PersistEntry = PersistEntry {
    tag: "feature-exploration/reputation",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Reputation>(cx),
    save: |cx, out| {
        let reputation = cx.root().get::<Reputation>().cloned().unwrap_or_default();
        reputation_to_bin(&reputation).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = reputation_from_bin(ReputationCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const INVESTIGATION: PersistEntry = PersistEntry {
    tag: "feature-exploration/investigation",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Investigations>(cx),
    save: |cx, out| {
        let root = cx.root();
        let records = root.get::<Investigations>().cloned().unwrap_or_default();
        investigation_to_bin(&records).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = investigation_from_bin(InvestigationCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

fn explore_to_bin(explore: &AreaExplore) -> ExploreCompBin {
    let areas = explore.0.iter().map(|(&area_id, area)| AreaBin {
        area_id,
        points: area.points,
        events: area.events,
        ..AreaBin::default()
    });

    ExploreCompBin {
        areas: areas.collect(),
        ..ExploreCompBin::default()
    }
}

fn explore_from_bin(bin: ExploreCompBin) -> AreaExplore {
    let areas = bin.areas.into_iter().map(|area| {
        let points = AreaPoints {
            points: area.points,
            events: area.events,
        };
        (area.area_id, points)
    });

    AreaExplore(areas.collect())
}

fn reputation_to_bin(reputation: &Reputation) -> ReputationCompBin {
    let cities = reputation.0.iter().map(|(city, record)| CityReputationBin {
        city_id: city.0,
        level: record.level,
        exp: record.exp,
        taken_level_rewards: record.level_rewards.iter().copied().collect(),
        taken_parent_quests: record.parent_quest_rewards.iter().map(|id| id.0).collect(),
        taken_explore_rewards: record.explore_rewards.iter().copied().collect(),
        ..CityReputationBin::default()
    });

    ReputationCompBin {
        cities: cities.collect(),
        ..ReputationCompBin::default()
    }
}

fn reputation_from_bin(bin: ReputationCompBin) -> Reputation {
    let cities = bin.cities.into_iter().map(|city| {
        let parent_quests = city.taken_parent_quests.into_iter().map(MainQuestId);
        let record = CityReputation {
            level: city.level.max(1),
            exp: city.exp,
            level_rewards: city.taken_level_rewards.into_iter().collect(),
            parent_quest_rewards: parent_quests.collect(),
            explore_rewards: city.taken_explore_rewards.into_iter().collect(),
        };
        (CityId(city.city_id), record)
    });

    Reputation(cities.collect())
}

fn investigation_to_bin(records: &Investigations) -> InvestigationCompBin {
    let chapters = records
        .chapters
        .iter()
        .map(|(&id, chapter)| InvestigationBin {
            id,
            progress: chapter.progress,
            is_taken_reward: chapter.reward_taken,
            ..InvestigationBin::default()
        });

    InvestigationCompBin {
        chapters: chapters.collect(),
        finished_targets: records.targets_finished.iter().copied().collect(),
        rewarded_targets: records.targets_rewarded.iter().copied().collect(),
        ..InvestigationCompBin::default()
    }
}

fn investigation_from_bin(bin: InvestigationCompBin) -> Investigations {
    let chapters = bin.chapters.into_iter().map(|chapter| {
        let record = ChapterRecord {
            progress: chapter.progress,
            reward_taken: chapter.is_taken_reward,
        };
        (chapter.id, record)
    });

    Investigations {
        chapters: chapters.collect(),
        targets_finished: bin.finished_targets.into_iter().collect(),
        targets_rewarded: bin.rewarded_targets.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn decode<M: Message + Default>(bin: impl Message) -> M {
        let mut bytes = Vec::new();
        bin.encode(&mut bytes);
        M::decode(&bytes[..]).unwrap()
    }

    #[test]
    fn area_points_round_trip() {
        let explore = AreaExplore(BTreeMap::from([
            (
                1,
                AreaPoints {
                    points: 30,
                    events: 2,
                },
            ),
            (
                6,
                AreaPoints {
                    points: 1,
                    events: 1,
                },
            ),
        ]));

        let loaded = explore_from_bin(decode(explore_to_bin(&explore)));

        assert_eq!(loaded, explore);
    }

    #[test]
    fn city_reputation_round_trips() {
        let record = CityReputation {
            level: 4,
            exp: 120,
            level_rewards: BTreeSet::from([1, 2]),
            parent_quest_rewards: BTreeSet::from([MainQuestId(391)]),
            explore_rewards: BTreeSet::from([101]),
        };
        let reputation = Reputation(BTreeMap::from([
            (CityId(1), record),
            (CityId(2), CityReputation::default()),
        ]));

        let loaded = reputation_from_bin(decode(reputation_to_bin(&reputation)));

        assert_eq!(loaded, reputation);
    }

    #[test]
    fn investigations_round_trip() {
        let chapter = ChapterRecord {
            progress: 3,
            reward_taken: true,
        };
        let records = Investigations {
            chapters: BTreeMap::from([(1, chapter), (2, ChapterRecord::default())]),
            targets_finished: BTreeSet::from([2001]),
            targets_rewarded: BTreeSet::from([1001, 1002, 1003]),
        };

        let loaded = investigation_from_bin(decode(investigation_to_bin(&records)));

        assert_eq!(loaded, records);
    }

    #[test]
    fn only_area_points_belong_to_the_world_owner() {
        assert_eq!(EXPLORE.scope, PersistScope::WorldOwner);
        assert_eq!(REPUTATION.scope, PersistScope::Player);
        assert_eq!(INVESTIGATION.scope, PersistScope::Player);
    }
}
