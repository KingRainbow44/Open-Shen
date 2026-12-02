//! Capture widgets: their tags, the checks before a capture and what a capture yields.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::ResourcePack;
use open_shen_types::{DropId, ItemId, ItemLimitType, MonsterId, Retcode};

use crate::config::WidgetConfig;
use crate::kind::{WidgetKind, kind_of};
use crate::slot::{WidgetSlots, check_usable};
use crate::state::WidgetState;

/// The widget's non-zero capture tags the monster also has; empty for no capture widget.
pub fn match_tags(data: &ResourcePack, material: ItemId, monster: MonsterId) -> BTreeSet<u32> {
    let Some(row) = data.widget().widget(material) else {
        return BTreeSet::new();
    };
    if kind_of(row) != Some(WidgetKind::CaptureAnimal) {
        return BTreeSet::new();
    }
    let monster_tags = data.monster().capture_tags(monster);
    let tags = row.capture_tag_array.iter().copied();
    tags.filter(|tag| *tag != 0 && monster_tags.contains(tag))
        .collect()
}

/// Official `doCapture` up to `onDoCapture`: the slotted, usable capture widget.
pub fn check_capture(
    world: &World,
    player: Entity,
    material: ItemId,
) -> Result<WidgetConfig, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let slotted = world
        .get::<WidgetSlots>(player)
        .and_then(|slots| slots.quick_use)
        .ok_or(Retcode::WIDGET_NOT_SET_QUICK_USE)?;
    if slotted != material {
        return Err(Retcode::FAIL);
    }

    WidgetConfig::find(&data, material).ok_or(Retcode::FAIL)?;
    let config = check_usable(world, player, &data, material)?;
    if config.kind != Some(WidgetKind::CaptureAnimal) {
        return Err(Retcode::FAIL);
    }

    Ok(config)
}

/// Official `skill_flag_`, which `WidgetUpdateExtraCDReq` sets.
pub fn is_armed(world: &World, player: Entity, material: ItemId) -> bool {
    let state = world.get::<WidgetState>(player);
    state.is_some_and(|state| state.capture_skill.contains(&material))
}

pub fn disarm(world: &mut World, player: Entity, material: ItemId) {
    if let Some(mut state) = world.get_mut::<WidgetState>(player) {
        state.capture_skill.remove(&material);
    }
}

/// Official `checkMonsterCanCapture` over `tags`, as 7.2 Linnea's net carries its own.
pub fn can_capture_with(data: &ResourcePack, tags: &[u32], monster: MonsterId) -> bool {
    let monster_tags = data.monster().capture_tags(monster);
    let mut tags = tags.iter().filter(|tag| **tag != 0).peekable();

    tags.peek().is_some() && tags.all(|tag| monster_tags.contains(tag))
}

/// Official `checkMonsterCanCapture`: every non-zero widget tag is the monster's, and one at least.
pub fn can_capture(data: &ResourcePack, material: ItemId, monster: MonsterId) -> bool {
    let Some(row) = data.widget().widget(material) else {
        return false;
    };
    can_capture_with(data, &row.capture_tag_array, monster)
}

/// What a capture yields: drops into the bag, trifle items on the ground at the monster.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureLoot {
    pub drops: Vec<CaptureDrop>,
    pub trifles: Vec<CaptureTrifle>,
}

/// A capture drop and its tag's `CaptureTagsRow::item_limit_type`, which it rolls under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureDrop {
    pub drop: DropId,
    pub item_limit: ItemLimitType,
}

/// A capture trifle item and its tag's `CaptureTagsRow::item_limit_type`, which it drops under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureTrifle {
    pub item: ItemId,
    pub item_limit: ItemLimitType,
}

/// Official `checkAndGetDropResult` over `tags` rather than a widget's.
pub fn loot_with(
    data: &ResourcePack,
    tags: &[u32],
    monster: MonsterId,
) -> Result<CaptureLoot, Retcode> {
    let capture = data.monster().captures.get(monster);
    let capture = capture.ok_or(Retcode::NOT_FOUND_CONFIG)?;

    let mut loot = CaptureLoot::default();
    for &tag in tags.iter().filter(|tag| **tag != 0) {
        let Some(config) = data.monster().capture_tag_configs.get(tag) else {
            continue;
        };
        let Some(entry) = capture.tags.iter().find(|entry| entry.capture_type == tag) else {
            continue;
        };
        if entry.drop_id.0 != 0 {
            loot.drops.push(CaptureDrop {
                drop: entry.drop_id,
                item_limit: config.item_limit_type,
            });
        }
        if entry.item_id.0 != 0 {
            loot.trifles.push(CaptureTrifle {
                item: entry.item_id,
                item_limit: config.item_limit_type,
            });
        }
    }

    Ok(loot)
}

/// Official `checkAndGetDropResult`: per widget tag with a tags row, the drop and trifle item.
pub fn loot(
    data: &ResourcePack,
    material: ItemId,
    monster: MonsterId,
) -> Result<CaptureLoot, Retcode> {
    let row = data
        .widget()
        .widget(material)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    loot_with(data, &row.capture_tag_array, monster)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn the_match_tags_are_the_widget_tags_the_monster_also_has() {
        let data = test_pack();

        let tags = match_tags(&data, CAPTURE_NET, CRAB);

        assert_eq!(tags, BTreeSet::from([1001]));
        assert!(match_tags(&data, CAPTURE_NET, MonsterId(21010101)).is_empty());
    }

    #[test]
    fn a_widget_that_is_no_capture_widget_matches_nothing() {
        let data = test_pack();

        assert!(match_tags(&data, CLIENT_DETECTOR, CRAB).is_empty());
        assert!(match_tags(&data, ItemId(101001), CRAB).is_empty());
    }

    #[test]
    fn only_a_monster_with_every_widget_tag_can_be_captured() {
        let data = test_pack();

        assert!(can_capture(&data, CAPTURE_NET, FINCH));
        assert!(!can_capture(&data, CAPTURE_NET, CRAB));
        assert!(!can_capture(&data, CAPTURE_NET, MonsterId(21010101)));
        assert!(!can_capture(&data, TOGGLE, FINCH));
    }

    #[test]
    fn the_loot_is_each_widget_tags_drop_and_trifle_item() {
        let data = test_pack();

        let finch = loot(&data, CAPTURE_NET, FINCH).unwrap();

        let drop = CaptureDrop {
            drop: FINCH_DROP,
            item_limit: ItemLimitType::CAPTURE_REWARD,
        };
        let trifle = CaptureTrifle {
            item: FINCH_TRIFLE,
            item_limit: ItemLimitType::CAPTURE_NONE_DROP,
        };
        assert_eq!(finch.drops, [drop]);
        assert_eq!(finch.trifles, [trifle]);
        let unknown = loot(&data, CAPTURE_NET, MonsterId(21010101));
        assert_eq!(unknown, Err(Retcode::NOT_FOUND_CONFIG));
    }

    #[test]
    fn a_tag_list_captures_a_monster_holding_every_listed_tag() {
        let data = test_pack();

        assert!(can_capture_with(&data, &[1001, 1002, 1003], FINCH));
        assert!(can_capture_with(&data, &[1001, 0, 1003], FINCH));
        assert!(!can_capture_with(&data, &[1001, 1002, 1003], CRAB));
        assert!(!can_capture_with(&data, &[0], FINCH));
        assert!(!can_capture_with(&data, &[], FINCH));
    }

    #[test]
    fn a_tag_list_loots_as_a_widget_with_those_tags() {
        let data = test_pack();

        let by_tags = loot_with(&data, &[1001, 0, 1003], FINCH);
        let by_net = loot(&data, CAPTURE_NET, FINCH);

        assert_eq!(by_tags, by_net);
        assert_eq!(
            loot_with(&data, &[1001], MonsterId(21010101)),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn a_tag_without_a_tags_row_gives_neither_drop_nor_trifle() {
        let mut data = test_pack();
        data.set_monster(monster_tables(Vec::new()));

        let finch = loot(&data, CAPTURE_NET, FINCH).unwrap();

        assert_eq!(finch, CaptureLoot::default());
    }

    #[test]
    fn a_capture_needs_the_slotted_usable_capture_widget() {
        let mut harness = Harness::new();
        let check = |harness: &Harness, material| {
            check_capture(&harness.world, harness.player, material).map(|config| config.material)
        };

        let unslotted = check(&harness, CAPTURE_NET);
        harness.slot(CAPTURE_NET);
        let not_owned = check(&harness, CAPTURE_NET);
        let other = check(&harness, TOGGLE);
        harness.give(CAPTURE_NET, 1);
        let ready = check(&harness, CAPTURE_NET);
        harness.give(TOGGLE, 1);
        harness.slot(TOGGLE);
        let no_net = check(&harness, TOGGLE);

        assert_eq!(unslotted, Err(Retcode::WIDGET_NOT_SET_QUICK_USE));
        assert_eq!(not_owned, Err(Retcode::ITEM_COUNT_IS_ZERO));
        assert_eq!(other, Err(Retcode::FAIL));
        assert_eq!(ready, Ok(CAPTURE_NET));
        assert_eq!(no_net, Err(Retcode::FAIL));
    }

    #[test]
    fn the_skill_flag_is_armed_per_widget_and_disarmed() {
        let mut harness = Harness::new();
        let mut entity = harness.world.entity_mut(harness.player);
        let mut state = entity.entry::<WidgetState>().or_default().into_mut();
        state.capture_skill.insert(CAPTURE_NET);

        let armed = is_armed(&harness.world, harness.player, CAPTURE_NET);
        disarm(&mut harness.world, harness.player, CAPTURE_NET);

        assert!(armed);
        assert!(!is_armed(&harness.world, harness.player, CAPTURE_NET));
        assert!(!is_armed(&harness.world, harness.player, TOGGLE));
    }
}
