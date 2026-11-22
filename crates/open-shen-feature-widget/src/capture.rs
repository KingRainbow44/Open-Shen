//! Capture widget tags, as official `getWidgetCaptureMonsterMatchTagsSet`.

use std::collections::BTreeSet;

use open_shen_resources::ResourcePack;
use open_shen_types::{ItemId, MonsterId};

use crate::kind::{WidgetKind, kind_of};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{CAPTURE_NET, CLIENT_DETECTOR, CRAB, test_pack};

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
}
