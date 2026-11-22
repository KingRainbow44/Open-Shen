//! Official `RegionSearchActivity`'s region map; the plays open only by a server-only exec (079).

use std::collections::BTreeSet;

use open_shen_resources::ExplorationTables;

/// Official `findPlaySetByRegion`: the plays whose search group has a search in the region.
pub fn plays_of_region(tables: &ExplorationTables, region_id: u32) -> BTreeSet<u32> {
    let searches = tables.region_search_conds.iter();
    let groups: BTreeSet<u32> = searches
        .filter(|search| search.region_list.contains(&region_id))
        .map(|search| search.group_id)
        .collect();
    let plays = tables.region_searches.iter();
    plays
        .filter(|play| groups.contains(&play.search_group_id))
        .map(|play| play.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{RegionSearchCondRow, RegionSearchRow, Table};

    use super::*;

    fn search(id: u32, group_id: u32, region_list: Vec<u32>) -> RegionSearchCondRow {
        RegionSearchCondRow {
            id,
            group_id,
            region_list,
        }
    }

    #[test]
    fn a_region_maps_to_the_plays_of_its_search_groups() {
        let plays = [(1001, 1), (1002, 2), (1003, 1)];
        let plays = plays.map(|(id, search_group_id)| RegionSearchRow {
            id,
            search_group_id,
        });
        let searches = vec![
            search(1, 1, vec![3_102_001, 3_002_001]),
            search(2, 2, vec![3_002_001]),
            search(3, 3, vec![4_000_001]),
        ];
        let tables = ExplorationTables {
            region_searches: Table::from_rows("plays", plays.to_vec()).unwrap(),
            region_search_conds: Table::from_rows("searches", searches).unwrap(),
            ..ExplorationTables::default()
        };

        assert_eq!(
            plays_of_region(&tables, 3_102_001),
            BTreeSet::from([1001, 1003])
        );
        assert_eq!(
            plays_of_region(&tables, 3_002_001),
            BTreeSet::from([1001, 1002, 1003])
        );
        assert!(plays_of_region(&tables, 4_000_001).is_empty());
        assert!(plays_of_region(&tables, 7).is_empty());
    }
}
