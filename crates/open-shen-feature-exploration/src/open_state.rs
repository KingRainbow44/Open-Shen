//! The official `OpenStateType` names this crate's rows carry; 7.2's open state table has ids only.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open as is_state_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use tracing::warn;

/// Official 3.4 values; Sumeru's and Fontaine's match the 7.2 rows that open on their city quests.
const NAMES: [(&str, u32); 43] = [
    ("OPEN_STATE_CITY_REPUATION_MENGDE", 800),
    ("OPEN_STATE_CITY_REPUATION_LIYUE", 801),
    ("OPEN_STATE_CITY_REPUATION_INAZUMA", 803),
    ("OPEN_ADVENTURE_MANUAL_CITY_MENGDE", 1101),
    ("OPEN_STATE_SNOW_MOUNTAIN_ELDER_TREE", 1406),
    ("OPEN_STATE_HOME", 1500),
    ("OPEN_STATE_ORAIONOKAMI", 2000),
    ("OPEN_STATE_MICHIAE_CASKET", 2500),
    ("OPEN_STATE_LUMEN_STONE", 2600),
    ("OPEN_STATE_CITY_REPUATION_SUMERU", 3000),
    ("OPEN_STATE_VANASARA", 3001),
    ("OPEN_STATE_CITY_REPUATION_FONTAINE", 4000),
    // The 7.2 client's own constants: 3.4 has no tribes.
    ("OPEN_STATE_TRIBAL_REPUTATION_HOOKWALKER", 5006),
    ("OPEN_STATE_TRIBAL_REPUTATION_MOSASAURUS", 5007),
    ("OPEN_STATE_TRIBAL_REPUTATION_DRILLHEAD", 5008),
    ("OPEN_STATE_TRIBAL_REPUTATION_FLAMINGO", 5208),
    ("OPEN_STATE_TRIBAL_REPUTATION_SHAMANSAURUS", 5209),
    ("OPEN_STATE_TRIBAL_REPUTATION_FLAMINGO_02", 5210),
    ("OPEN_STATE_TRIBAL_REPUTATION_SHAMANSAURUS_02", 5211),
    ("OPEN_STATE_TRIBAL_REPUTATION_HOOKWALKER_02", 5213),
    ("OPEN_STATE_TRIBAL_REPUTATION_MOSASAURUS_02", 5214),
    ("OPEN_STATE_TRIBAL_REPUTATION_DRILLHEAD_02", 5215),
    ("OPEN_STATE_TRIBAL_REPUTATION_BISONSAURUS", 5502),
    ("OPEN_STATE_TRIBAL_REPUTATION_BISONSAURUS_02", 5503),
    // The 7.2 client's constants for the offerings 3.4 lacks.
    ("OPEN_STATE_OFFERINGPARI", 3600),
    ("OPEN_STATE_WISHINGPOND", 4004),
    ("OPEN_STATE_SILONG", 4400),
    ("OPEN_STATE_NATLAN_TEMPLE_OFFERING", 5009),
    ("OPEN_STATE_NORDKALAI_OFFERING_01", 6004),
    ("OPEN_STATE_NORDKALAI_OFFERING_02", 6006),
    ("OPEN_STATE_NORDKALAI_OFFERING_03", 6007),
    ("OPEN_STATE_NORDKALAI_OFFERING_04", 6314),
    ("OPEN_STATE_NORDKALAI_OFFERING_05", 6315),
    ("OPEN_STATE_NORDKALAI_OFFERING_06", 6316),
    ("OPEN_STATE_FIRMAMENTMNEMO", 6502),
    ("OPEN_STATE_NORDKALAI_OFFERING_07", 6701),
    ("OPEN_STATE_NORDKALAI_OFFERING_08", 6702),
    ("OPEN_STATE_TPSALTAR", 7011),
    ("OPEN_STATE_SNEZHNAYA_OFFERING_01", 7014),
    ("OPEN_STATE_SNEZHNAYA_OFFERING_02", 7015),
    ("OPEN_STATE_SNEZHNAYA_OFFERING_03", 7016),
    ("OPEN_STATE_SNEZHNAYA_OFFERING_04", 7200),
    ("OPEN_STATE_SNEZHNAYA_OFFERING_05", 7201),
];

/// True for no state at all, an empty or `OPEN_STATE_NONE` name, and a `defaultState` row.
pub(crate) fn is_open(world: &World, player: Entity, name: &str) -> bool {
    if name.is_empty() || name == "OPEN_STATE_NONE" {
        return true;
    }
    let Some(id) = by_name(name) else {
        warn!("open state {name} has no known id; read as closed");
        return false;
    };

    is_state_open(world, player, id)
}

pub(crate) fn by_name(name: &str) -> Option<OpenStateId> {
    NAMES
        .iter()
        .find(|(known, _)| *known == name)
        .map(|&(_, id)| OpenStateId(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    #[test]
    fn city_reputation_names_resolve_to_their_ids() {
        assert_eq!(
            by_name("OPEN_STATE_CITY_REPUATION_MENGDE"),
            Some(OpenStateId(800))
        );
        assert_eq!(
            by_name("OPEN_STATE_CITY_REPUATION_FONTAINE"),
            Some(OpenStateId(4000))
        );
        assert_eq!(by_name("OPEN_STATE_FROM_8_0"), None);
    }

    #[test]
    fn tribal_reputation_names_resolve_to_their_7_2_ids() {
        let tribes = [
            ("HOOKWALKER", 5006, 5213),
            ("MOSASAURUS", 5007, 5214),
            ("DRILLHEAD", 5008, 5215),
            ("FLAMINGO", 5208, 5210),
            ("SHAMANSAURUS", 5209, 5211),
            ("BISONSAURUS", 5502, 5503),
        ];

        for (tribe, id, second) in tribes {
            let name = format!("OPEN_STATE_TRIBAL_REPUTATION_{tribe}");
            assert_eq!(by_name(&name), Some(OpenStateId(id)), "{name}");
            let name = format!("{name}_02");
            assert_eq!(by_name(&name), Some(OpenStateId(second)), "{name}");
        }
    }

    #[test]
    fn post_3_4_offering_names_resolve_to_their_7_2_ids() {
        let offerings = [
            ("OPEN_STATE_OFFERINGPARI", 3600),
            ("OPEN_STATE_WISHINGPOND", 4004),
            ("OPEN_STATE_SILONG", 4400),
            ("OPEN_STATE_NATLAN_TEMPLE_OFFERING", 5009),
            ("OPEN_STATE_NORDKALAI_OFFERING_01", 6004),
            ("OPEN_STATE_NORDKALAI_OFFERING_02", 6006),
            ("OPEN_STATE_NORDKALAI_OFFERING_03", 6007),
            ("OPEN_STATE_NORDKALAI_OFFERING_04", 6314),
            ("OPEN_STATE_NORDKALAI_OFFERING_05", 6315),
            ("OPEN_STATE_NORDKALAI_OFFERING_06", 6316),
            ("OPEN_STATE_FIRMAMENTMNEMO", 6502),
            ("OPEN_STATE_NORDKALAI_OFFERING_07", 6701),
            ("OPEN_STATE_NORDKALAI_OFFERING_08", 6702),
            ("OPEN_STATE_TPSALTAR", 7011),
            ("OPEN_STATE_SNEZHNAYA_OFFERING_01", 7014),
            ("OPEN_STATE_SNEZHNAYA_OFFERING_02", 7015),
            ("OPEN_STATE_SNEZHNAYA_OFFERING_03", 7016),
            ("OPEN_STATE_SNEZHNAYA_OFFERING_04", 7200),
            ("OPEN_STATE_SNEZHNAYA_OFFERING_05", 7201),
        ];

        for (name, id) in offerings {
            assert_eq!(by_name(name), Some(OpenStateId(id)), "{name}");
        }
    }

    #[test]
    fn no_state_is_open_and_an_unknown_one_is_closed() {
        let harness = Harness::new();
        let is_open = |name| is_open(&harness.world, harness.player, name);

        assert!(is_open(""));
        assert!(is_open("OPEN_STATE_NONE"));
        assert!(!is_open("OPEN_STATE_FROM_8_0"));
        assert!(!is_open("OPEN_STATE_HOME"));
    }

    #[test]
    fn a_default_state_row_reads_open_with_no_stored_value() {
        let harness = Harness::new();

        assert!(is_open(
            &harness.world,
            harness.player,
            "OPEN_ADVENTURE_MANUAL_CITY_MENGDE"
        ));
    }
}
