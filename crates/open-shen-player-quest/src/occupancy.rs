use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::{MainQuestId, NpcId, QuestId, SceneId, Vec3};

use crate::random::plane_distance;

/// Official `occupied_npc_map_` and its place twin: which started steps hold each NPC or place.
#[derive(Debug, Default)]
pub struct Occupancy {
    npcs: BTreeMap<NpcId, BTreeMap<QuestId, MainQuestId>>,
    places: BTreeMap<u32, BTreeSet<QuestId>>,
}

/// Where a step stands an NPC, official `getNpcConfigPostion`'s `ScenePosition`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NpcSpot {
    pub scene: SceneId,
    pub root: u32,
    pub pos: Vec3,
}

/// The rest of what official `getNpcOccupiedQuest` reads; player-quest loads none of it.
pub struct NpcFacts<'a> {
    /// `NpcExcelConfigData.isDaily`.
    pub is_daily: &'a dyn Fn(NpcId) -> bool,
    /// Official `getNpcConfigPostion`; empty when unknown, which leaves the NPC free.
    pub spots: &'a dyn Fn(NpcId, QuestId) -> Vec<NpcSpot>,
    /// `CONST_VALUE_NPC_CONFLICT_DISTANCE`, compared to the plane distance.
    pub conflict_distance: f32,
}

impl Occupancy {
    /// Official `registerOccupiedNpc` and `registerOccupiedPlace` for one step.
    pub fn register(&mut self, quest: QuestId, main: MainQuestId, npcs: &[NpcId], places: &[u32]) {
        for npc in npcs {
            self.npcs.entry(*npc).or_default().insert(quest, main);
        }

        for place in places {
            self.places.entry(*place).or_default().insert(quest);
        }
    }

    /// Official `unregisterOccupiedNpc` and `unregisterOccupiedPlace`; true when it held any.
    pub fn unregister(&mut self, quest: QuestId, npcs: &[NpcId], places: &[u32]) -> bool {
        let mut held = false;

        for npc in npcs {
            if let Some(holders) = self.npcs.get_mut(npc) {
                held |= holders.remove(&quest).is_some();
            }
        }

        for place in places {
            if let Some(holders) = self.places.get_mut(place) {
                held |= holders.remove(&quest);
            }
        }

        held
    }

    /// Official `isNpcOccupied(npc, quest)`: held by another main, daily or standing near ours.
    pub fn is_npc_occupied(
        &self,
        npc: NpcId,
        quest: QuestId,
        main: MainQuestId,
        facts: &NpcFacts,
    ) -> bool {
        let Some(holders) = self.npcs.get(&npc) else {
            return false;
        };

        let spots = (facts.spots)(npc, quest);
        if spots.is_empty() {
            return false;
        }

        holders
            .iter()
            .filter(|(_, holder_main)| **holder_main != main)
            .any(|(holder, _)| {
                (facts.is_daily)(npc)
                    || any_near(
                        &spots,
                        &(facts.spots)(npc, *holder),
                        facts.conflict_distance,
                    )
            })
    }

    /// Official `checkIsQuestNpcAllAvailable` over a step's exclusive and shared NPCs.
    pub fn all_npcs_free_for(
        &self,
        quest: QuestId,
        main: MainQuestId,
        npcs: &[NpcId],
        shared: &[NpcId],
        facts: &NpcFacts,
    ) -> bool {
        !npcs
            .iter()
            .chain(shared)
            .any(|npc| self.is_npc_occupied(*npc, quest, main, facts))
    }
}

fn any_near(spots: &[NpcSpot], held: &[NpcSpot], conflict_distance: f32) -> bool {
    held.iter().any(|other| {
        spots.iter().any(|spot| {
            spot.scene.0 != 0
                && spot.scene == other.scene
                && spot.root == other.root
                && plane_distance(spot.pos, other.pos) < conflict_distance
        })
    })
}

/// An unstarted step waiting on a freed NPC or place, as official's candidate set sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub quest: QuestId,
    pub main: MainQuestId,
    /// Official `isSameParentQuestSeries` against the main that freed the resource.
    pub same_series: bool,
    pub place_exclusive: bool,
    pub npc_exclusive: bool,
    pub priority: u32,
    pub accept_time_secs: u32,
}

/// Official `internalUnregisterResource` candidate order: who takes the freed one first.
pub fn waiting_order(freed_main: MainQuestId, lhs: &Waiting, rhs: &Waiting) -> Ordering {
    let first = |step: &Waiting| {
        (
            step.same_series,
            step.place_exclusive,
            step.npc_exclusive,
            step.main == freed_main,
        )
    };

    first(rhs)
        .cmp(&first(lhs))
        .then(lhs.priority.cmp(&rhs.priority))
        .then(lhs.accept_time_secs.cmp(&rhs.accept_time_secs))
        .then(lhs.quest.cmp(&rhs.quest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(quest: u32, main: u32) -> Waiting {
        Waiting {
            quest: QuestId(quest),
            main: MainQuestId(main),
            npc_exclusive: true,
            ..Waiting::default()
        }
    }

    fn order(freed: u32, mut steps: Vec<Waiting>) -> Vec<u32> {
        steps.sort_by(|lhs, rhs| waiting_order(MainQuestId(freed), lhs, rhs));

        steps.iter().map(|step| step.quest.0).collect()
    }

    fn spot(scene: u32, root: u32, x: f32) -> NpcSpot {
        NpcSpot {
            scene: SceneId(scene),
            root,
            pos: Vec3::new(x, 50.0, 0.0),
        }
    }

    fn occupied(
        occupancy: &Occupancy,
        daily: bool,
        asker: Vec<NpcSpot>,
        held: Vec<NpcSpot>,
    ) -> bool {
        let spots = |_: NpcId, quest: QuestId| {
            if quest == QuestId(2) {
                asker.clone()
            } else {
                held.clone()
            }
        };
        let facts = NpcFacts {
            is_daily: &|_| daily,
            spots: &spots,
            conflict_distance: 10.0,
        };

        occupancy.is_npc_occupied(NpcId(100), QuestId(2), MainQuestId(20), &facts)
    }

    #[test]
    fn a_registered_npc_is_occupied_for_another_main_until_unregistered() {
        let mut occupancy = Occupancy::default();
        let near = || vec![spot(3, 1, 0.0)];

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[7]);

        assert!(occupied(&occupancy, false, near(), near()));
        assert!(occupancy.unregister(QuestId(1), &[NpcId(100)], &[7]));
        assert!(!occupied(&occupancy, false, near(), near()));
        assert!(!occupancy.unregister(QuestId(1), &[NpcId(100)], &[7]));
    }

    #[test]
    fn a_step_of_the_same_main_never_occupies_the_npc() {
        let mut occupancy = Occupancy::default();
        let near = || vec![spot(3, 1, 0.0)];

        occupancy.register(QuestId(1), MainQuestId(20), &[NpcId(100)], &[]);

        assert!(!occupied(&occupancy, true, near(), near()));
    }

    #[test]
    fn a_daily_npc_is_occupied_anywhere_once_the_asker_has_a_spot() {
        let mut occupancy = Occupancy::default();

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[]);

        assert!(occupied(&occupancy, true, vec![spot(3, 1, 0.0)], vec![]));
        assert!(!occupied(&occupancy, true, vec![], vec![spot(3, 1, 0.0)]));
    }

    #[test]
    fn another_npc_is_occupied_only_in_the_same_scene_and_root_under_the_distance() {
        let mut occupancy = Occupancy::default();
        let asker = || vec![spot(0, 1, 0.0), spot(3, 1, 0.0)];

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[]);

        assert!(occupied(
            &occupancy,
            false,
            asker(),
            vec![spot(5, 1, 0.0), spot(3, 1, 9.9)]
        ));
        assert!(!occupied(
            &occupancy,
            false,
            asker(),
            vec![spot(3, 1, 10.0)]
        ));
        assert!(!occupied(&occupancy, false, asker(), vec![spot(3, 2, 0.0)]));
        assert!(!occupied(&occupancy, false, asker(), vec![spot(4, 1, 0.0)]));
        assert!(!occupied(&occupancy, false, asker(), vec![spot(0, 1, 0.0)]));
        assert!(!occupied(&occupancy, false, asker(), vec![]));
    }

    #[test]
    fn all_npcs_free_checks_the_exclusive_and_the_shared_list() {
        let mut occupancy = Occupancy::default();
        let near = |_: NpcId, _: QuestId| vec![spot(3, 1, 0.0)];
        let facts = NpcFacts {
            is_daily: &|_| false,
            spots: &near,
            conflict_distance: 10.0,
        };

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[]);

        let free = |npcs: &[NpcId], shared: &[NpcId]| {
            occupancy.all_npcs_free_for(QuestId(2), MainQuestId(20), npcs, shared, &facts)
        };

        assert!(!free(&[NpcId(101), NpcId(100)], &[]));
        assert!(!free(&[], &[NpcId(100)]));
        assert!(free(&[NpcId(101)], &[NpcId(102)]));
    }

    #[test]
    fn the_lower_exclusive_npc_priority_takes_a_freed_npc_first() {
        let mut high = waiting(3002601, 30026);
        high.priority = 1100;
        let mut low = waiting(3002701, 30027);
        low.priority = 900;

        assert_eq!(order(30000, vec![high, low]), [3002701, 3002601]);
    }

    #[test]
    fn series_place_npc_and_own_main_outrank_the_priority_in_that_order() {
        let mut series = waiting(10, 1);
        series.same_series = true;
        series.priority = 9;
        let mut place = waiting(20, 2);
        place.place_exclusive = true;
        place.priority = 8;
        let mut own = waiting(30, 5);
        own.priority = 7;
        let mut no_npc = waiting(40, 3);
        no_npc.npc_exclusive = false;
        let other = waiting(50, 4);

        assert_eq!(
            order(5, vec![other, no_npc, own, place, series]),
            [10, 20, 30, 50, 40]
        );
    }

    #[test]
    fn an_other_mains_npc_exclusive_step_outranks_an_own_main_step_without_one() {
        let mut own = waiting(10, 5);
        own.npc_exclusive = false;
        let other = waiting(20, 4);

        assert_eq!(order(5, vec![own, other]), [20, 10]);
    }

    #[test]
    fn equal_priorities_go_by_accept_time_then_quest_id() {
        let mut late = waiting(1, 1);
        late.accept_time_secs = 200;
        let mut early = waiting(9, 1);
        early.accept_time_secs = 100;
        let mut tie = waiting(5, 1);
        tie.accept_time_secs = 100;

        assert_eq!(order(2, vec![late, early, tie]), [5, 9, 1]);
    }
}
