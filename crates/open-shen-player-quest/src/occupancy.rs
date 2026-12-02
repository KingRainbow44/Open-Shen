use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::{MainQuestId, NpcId, QuestId};

/// Official `occupied_npc_map_` and its place twin: which started steps hold each NPC or place.
#[derive(Debug, Default)]
pub struct Occupancy {
    npcs: BTreeMap<NpcId, BTreeSet<QuestId>>,
    places: BTreeMap<u32, BTreeSet<QuestId>>,
}

impl Occupancy {
    /// Official `registerOccupiedNpc` and `registerOccupiedPlace` for one step.
    pub fn register(&mut self, quest: QuestId, npcs: &[NpcId], places: &[u32]) {
        for npc in npcs {
            self.npcs.entry(*npc).or_default().insert(quest);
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
                held |= holders.remove(&quest);
            }
        }

        for place in places {
            if let Some(holders) = self.places.get_mut(place) {
                held |= holders.remove(&quest);
            }
        }

        held
    }

    /// Official `isNpcOccupied(npc, quest)`: held by a step other than `quest`.
    pub fn is_npc_held_by_other(&self, npc: NpcId, quest: QuestId) -> bool {
        self.npcs
            .get(&npc)
            .is_some_and(|holders| holders.iter().any(|holder| *holder != quest))
    }

    /// Official `checkIsQuestNpcAllAvailable` over a step's exclusive and shared NPCs.
    pub fn all_npcs_free_for(&self, quest: QuestId, npcs: &[NpcId], shared: &[NpcId]) -> bool {
        !npcs
            .iter()
            .chain(shared)
            .any(|npc| self.is_npc_held_by_other(*npc, quest))
    }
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

    #[test]
    fn a_registered_npc_is_held_for_every_other_step_until_unregistered() {
        let mut occupancy = Occupancy::default();

        occupancy.register(QuestId(1), &[NpcId(100)], &[7]);

        assert!(occupancy.is_npc_held_by_other(NpcId(100), QuestId(2)));
        assert!(!occupancy.is_npc_held_by_other(NpcId(100), QuestId(1)));
        assert!(!occupancy.is_npc_held_by_other(NpcId(101), QuestId(2)));
        assert!(!occupancy.all_npcs_free_for(QuestId(2), &[], &[NpcId(100)]));
        assert!(occupancy.all_npcs_free_for(QuestId(1), &[NpcId(100)], &[]));

        assert!(occupancy.unregister(QuestId(1), &[NpcId(100)], &[7]));

        assert!(!occupancy.is_npc_held_by_other(NpcId(100), QuestId(2)));
        assert!(!occupancy.unregister(QuestId(1), &[NpcId(100)], &[7]));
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
