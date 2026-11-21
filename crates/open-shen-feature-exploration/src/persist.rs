//! The save parts: area points on the world owner, the rest on each player.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::MainQuestId;

use crate::CityId;
use crate::city::{Cities, CityRecord};
use crate::explore::{AreaExplore, AreaPoints};
use crate::investigation::{ChapterRecord, Investigations};
use crate::offering::{OfferingRecord, Offerings};
use crate::proto::{
    AreaBin, CitiesCompBin, CityBin, CityReputationBin, ExploreCompBin, InvestigationBin,
    InvestigationCompBin, OfferingBin, OfferingsCompBin, ReputationCompBin,
};
use crate::reputation::{CityReputation, Reputation};

pub const CITY: PersistEntry = PersistEntry {
    tag: "feature-exploration/city",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Cities>(cx),
    save: |cx, out| {
        let cities = cx.root().get::<Cities>().cloned().unwrap_or_default();
        cities_to_bin(&cities).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = cities_from_bin(CitiesCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const OFFERING: PersistEntry = PersistEntry {
    tag: "feature-exploration/offering",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Offerings>(cx),
    save: |cx, out| {
        let offerings = cx.root().get::<Offerings>().cloned().unwrap_or_default();
        offerings_to_bin(&offerings).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = offerings_from_bin(OfferingsCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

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

fn cities_to_bin(cities: &Cities) -> CitiesCompBin {
    let cities = cities.0.iter().map(|(city, record)| CityBin {
        city_id: city.0,
        level: record.level,
        crystal_num: record.crystals,
        ..CityBin::default()
    });

    CitiesCompBin {
        cities: cities.collect(),
        ..CitiesCompBin::default()
    }
}

fn cities_from_bin(bin: CitiesCompBin) -> Cities {
    let cities = bin.cities.into_iter().map(|city| {
        let record = CityRecord {
            level: city.level.max(1),
            crystals: city.crystal_num,
        };
        (CityId(city.city_id), record)
    });

    Cities(cities.collect())
}

fn offerings_to_bin(offerings: &Offerings) -> OfferingsCompBin {
    let offerings = offerings
        .0
        .iter()
        .map(|(&offering_id, record)| OfferingBin {
            offering_id,
            level: record.level,
            taken_level_rewards: record.taken_level_rewards.iter().copied().collect(),
            is_need_notify_new_max: record.new_max_level,
            last_version_max_level: record.last_version_max_level,
            is_first_interact: record.first_interact,
            ..OfferingBin::default()
        });

    OfferingsCompBin {
        offerings: offerings.collect(),
        ..OfferingsCompBin::default()
    }
}

fn offerings_from_bin(bin: OfferingsCompBin) -> Offerings {
    let offerings = bin.offerings.into_iter().map(|offering| {
        let record = OfferingRecord {
            level: offering.level,
            taken_level_rewards: offering.taken_level_rewards.into_iter().collect(),
            new_max_level: offering.is_need_notify_new_max,
            last_version_max_level: offering.last_version_max_level,
            first_interact: offering.is_first_interact,
        };
        (offering.offering_id, record)
    });

    Offerings(offerings.collect())
}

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
    fn cities_round_trip() {
        let cities = Cities(BTreeMap::from([
            (
                CityId(1),
                CityRecord {
                    level: 4,
                    crystals: 3,
                },
            ),
            (CityId(2), CityRecord::default()),
        ]));

        let loaded = cities_from_bin(decode(cities_to_bin(&cities)));

        assert_eq!(loaded, cities);
    }

    #[test]
    fn offerings_round_trip() {
        let tree = OfferingRecord {
            level: 12,
            taken_level_rewards: BTreeSet::from([1, 2, 5]),
            new_max_level: true,
            last_version_max_level: 30,
            first_interact: true,
        };
        let offerings = Offerings(BTreeMap::from([(2, tree), (5, OfferingRecord::default())]));

        let loaded = offerings_from_bin(decode(offerings_to_bin(&offerings)));

        assert_eq!(loaded, offerings);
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
        assert_eq!(CITY.scope, PersistScope::Player);
        assert_eq!(OFFERING.scope, PersistScope::Player);
        assert_eq!(REPUTATION.scope, PersistScope::Player);
        assert_eq!(INVESTIGATION.scope, PersistScope::Player);
    }
}
