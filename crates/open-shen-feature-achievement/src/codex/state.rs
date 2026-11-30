use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;

use super::types::CodexType;

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Codex {
    pub types: BTreeMap<CodexType, TypeData>,
    /// Animal codex id to kills, official `monster_killed_num_map_` summed per entry.
    pub killed: BTreeMap<u32, u32>,
    /// Animal codex id to capture widget catches, official `monster_captured_num_map_`.
    pub captured: BTreeMap<u32, u32>,
    /// Official `last_read_pushtips_pair_`: codex id, then the client's type id.
    pub last_read_push_tip: Option<(u32, u32)>,
    /// Tutorial codex ids, oldest first, one per push tip group; official's recent deque.
    pub recent_push_tips: VecDeque<u32>,
    /// The last official one-off data fix run, so each runs once.
    pub data_version: u32,
}

impl Codex {
    pub fn is_unlocked(&self, kind: CodexType, codex_id: u32) -> bool {
        self.types
            .get(&kind)
            .is_some_and(|data| data.unlocked.contains(&codex_id))
    }

    /// Official `updateRecentViewedPushtips`: the tip replaces its group's entry at the back.
    pub(crate) fn view_push_tip(&mut self, codex_id: u32, group: &BTreeSet<u32>, limit: usize) {
        let recent = &mut self.recent_push_tips;
        let held = recent.iter().position(|id| group.contains(id));
        if let Some(index) = held {
            if recent[index] == codex_id {
                return;
            }
            recent.remove(index);
        }

        recent.push_back(codex_id);
        while recent.len() > limit {
            recent.pop_front();
        }
    }

    /// The order `CodexDataFullNotify` and `ViewCodexRsp` list them in.
    pub(crate) fn recent_newest_first(&self) -> Vec<u32> {
        self.recent_push_tips.iter().rev().copied().collect()
    }

    pub fn max_promote(&self, codex_id: u32) -> u32 {
        self.types
            .get(&CodexType::Weapon)
            .and_then(|weapon| weapon.weapon_max_promote.get(&codex_id))
            .copied()
            .unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeData {
    pub unlocked: BTreeSet<u32>,
    /// A subset of `unlocked`.
    pub viewed: BTreeSet<u32>,
    /// Weapon only: codex id to the highest promote level seen.
    pub weapon_max_promote: BTreeMap<u32, u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: usize = 5;

    fn viewed(order: &[(u32, &[u32])], limit: usize) -> Vec<u32> {
        let mut codex = Codex::default();
        for &(codex_id, group) in order {
            let group: BTreeSet<u32> = group.iter().copied().collect();
            codex.view_push_tip(codex_id, &group, limit);
        }
        codex.recent_newest_first()
    }

    #[test]
    fn each_viewed_tip_goes_to_the_front_of_the_list() {
        let order: [(u32, &[u32]); 3] = [(1, &[1]), (2, &[2]), (3, &[3])];

        assert_eq!(viewed(&order, LIMIT), [3, 2, 1]);
    }

    #[test]
    fn a_tip_replaces_the_entry_of_its_group() {
        let group: &[u32] = &[10, 11, 12];
        let order: [(u32, &[u32]); 3] = [(10, group), (2, &[2]), (11, group)];

        assert_eq!(viewed(&order, LIMIT), [11, 2]);
    }

    #[test]
    fn the_tip_already_holding_its_groups_entry_stays_where_it_is() {
        let group: &[u32] = &[10, 11];
        let order: [(u32, &[u32]); 3] = [(10, group), (2, &[2]), (10, group)];

        assert_eq!(viewed(&order, LIMIT), [2, 10]);
    }

    #[test]
    fn the_oldest_tips_fall_off_past_the_limit() {
        let order: [(u32, &[u32]); 4] = [(1, &[1]), (2, &[2]), (3, &[3]), (4, &[4])];

        assert_eq!(viewed(&order, 3), [4, 3, 2]);
    }
}
