//! Official `Group::getAmberWindNewGadgetId`: wind currents that change with their statue's level.

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_resources::{ResourcePack, WorldAreaAction};
use open_shen_types::GadgetId;
use open_shen_world_group::group::Group;

use crate::consts::GadgetType;

/// The world owner's reached level in a city; the game installs it over its statue records.
#[derive(Resource, Clone, Copy)]
pub struct CityLevelRead(pub fn(&World, u32) -> Option<u32>);

/// Official `getModifiedCreateGadgetId`'s `AmberWind` branch; `None` lets the gather swap run.
pub(crate) fn created_gadget_id(
    world: &World,
    group: Entity,
    script: &GadgetScript,
) -> Option<GadgetId> {
    let data = &world.resource::<GameData>().0;
    let is_wind = data
        .gadget()
        .gadgets
        .get(script.gadget_id)
        .is_some_and(|row| GadgetType::from_name(&row.gadget_type) == GadgetType::AmberWind);
    let area = world.get::<Group>(group).and_then(|held| held.entry.area);
    let area = area.filter(|&area| is_wind && area != 0)?;

    let city_id = data
        .scene()
        .cities
        .iter()
        .find(|row| row.area_id_vec.contains(&area))
        .map_or(0, |row| row.city_id);
    let level = world
        .get_resource::<CityLevelRead>()
        .and_then(|read| (read.0)(world, city_id))
        .unwrap_or(1);

    Some(new_gadget_id(data, city_id, level, script.gadget_id))
}

/// The first `ACTIVATE_ITEM` from level 1 up to `level` whose one old id is `old` names the new one.
pub fn new_gadget_id(pack: &ResourcePack, city_id: u32, level: u32, old: GadgetId) -> GadgetId {
    let rows =
        (1..=level).filter_map(|level| pack.exploration().city_levelups.get((city_id, level)));
    for action in rows.flat_map(|row| &row.action_vec) {
        let is_swap = action.kind == WorldAreaAction::ActivateItem
            && action.param1_vec == [old.0]
            && action.param2_vec.len() == 1;
        if is_swap {
            return GadgetId(action.param2_vec[0]);
        }
    }

    old
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{CityLevelupAction, CityLevelupRow, ExplorationTables, Table};

    use super::*;

    const CITY: u32 = 1;
    const INACTIVE: GadgetId = GadgetId(70220012);
    const ACTIVE: GadgetId = GadgetId(70220011);
    const LATER: GadgetId = GadgetId(70220124);

    fn activate(old: &[u32], new: &[u32]) -> CityLevelupAction {
        CityLevelupAction {
            kind: WorldAreaAction::ActivateItem,
            param1_vec: old.to_vec(),
            param2_vec: new.to_vec(),
        }
    }

    fn pack(levels: Vec<(u32, Vec<CityLevelupAction>)>) -> ResourcePack {
        let rows = levels
            .into_iter()
            .map(|(level, action_vec)| CityLevelupRow {
                city_id: CITY,
                level,
                action_vec,
                ..CityLevelupRow::default()
            })
            .collect();
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_exploration(ExplorationTables {
            city_levelups: Table::from_rows("CityLevelupConfigData.json", rows).unwrap(),
            ..ExplorationTables::default()
        });
        pack
    }

    #[test]
    fn a_reached_level_names_the_new_gadget_and_a_lower_one_keeps_the_old() {
        let wind = activate(&[INACTIVE.0], &[ACTIVE.0]);
        let pack = pack(vec![(1, Vec::new()), (2, vec![wind]), (3, Vec::new())]);

        assert_eq!(new_gadget_id(&pack, CITY, 1, INACTIVE), INACTIVE);
        assert_eq!(new_gadget_id(&pack, CITY, 2, INACTIVE), ACTIVE);
        assert_eq!(new_gadget_id(&pack, CITY, 3, INACTIVE), ACTIVE);
        assert_eq!(new_gadget_id(&pack, CITY + 1, 3, INACTIVE), INACTIVE);
        assert_eq!(new_gadget_id(&pack, CITY, 3, LATER), LATER);
    }

    #[test]
    fn the_lowest_matching_level_wins_and_ids_are_not_chained() {
        let first = activate(&[INACTIVE.0], &[ACTIVE.0]);
        let second = activate(&[INACTIVE.0], &[LATER.0]);
        let chained = activate(&[ACTIVE.0], &[LATER.0]);
        let pack = pack(vec![(2, vec![first]), (3, vec![second, chained])]);

        assert_eq!(new_gadget_id(&pack, CITY, 3, INACTIVE), ACTIVE);
        assert_eq!(new_gadget_id(&pack, CITY, 3, ACTIVE), LATER);
    }

    #[test]
    fn an_action_naming_more_than_one_id_or_another_kind_is_skipped() {
        let two_old = activate(&[INACTIVE.0, LATER.0], &[ACTIVE.0]);
        let two_new = activate(&[INACTIVE.0], &[ACTIVE.0, LATER.0]);
        let notify = CityLevelupAction {
            kind: WorldAreaAction::NotifyGroup,
            ..activate(&[INACTIVE.0], &[ACTIVE.0])
        };
        let pack = pack(vec![(2, vec![two_old, two_new, notify])]);

        assert_eq!(new_gadget_id(&pack, CITY, 2, INACTIVE), INACTIVE);
    }
}
