use std::time::Duration;

use open_shen_feature_widget::config::{CdGroupId, ConsumeMode, SlotTag, WidgetConfig};
use open_shen_feature_widget::cooldown::{self, UseOutcome};
use open_shen_feature_widget::kind::{self, WidgetKind};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::{GadgetId, ItemId};

fn real_pack() -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };
    let config = ResourcesConfig { path: pack.into() };
    Some(ResourcePack::load(&config, &[Area::Widget]).unwrap())
}

#[test]
fn the_7_2_widgets_load_with_every_cooldown_group() {
    let Some(data) = real_pack() else {
        return;
    };
    let tables = data.widget();

    assert_eq!((tables.widgets.len(), tables.cd_groups.len()), (104, 44));
    for row in tables.widgets.values() {
        assert!(
            tables.cd_group(row.cd_group).is_some(),
            "{:?}",
            row.material
        );
    }
    assert_eq!(tables.lunch_box_revive().len(), 82);
    assert_eq!(tables.lunch_box_heal().len(), 149);
}

#[test]
fn the_legacy_names_resolve_25_of_the_7_2_widgets() {
    let Some(data) = real_pack() else {
        return;
    };
    let tables = data.widget();

    let unresolved = kind::unresolved(tables);

    assert_eq!(unresolved.len(), 104 - 25);
    assert!(
        unresolved.contains(&ItemId(220019)),
        "the blessing camera has no kind"
    );
    let kind_of = |material| WidgetConfig::find(&data, ItemId(material)).unwrap().kind;
    assert_eq!(kind_of(220001), Some(WidgetKind::OneoffGatherPointDetector));
    assert_eq!(kind_of(220014), Some(WidgetKind::AbilityGroupGenerator));
    assert_eq!(kind_of(220021), Some(WidgetKind::Activity));
    assert_eq!(kind_of(220029), Some(WidgetKind::AttachAbilityGroup));
}

#[test]
fn the_7_2_gadget_builder_reads_its_new_config() {
    let Some(data) = real_pack() else {
        return;
    };

    let builder = WidgetConfig::find(&data, ItemId(220017)).unwrap();

    assert_eq!(builder.kind, Some(WidgetKind::GadgetBuilder));
    assert_eq!(builder.slots, [SlotTag::QuickUse]);
    assert_eq!(builder.consume, ConsumeMode::ConsumeOne);
    assert_eq!(builder.gadget, Some(GadgetId(70500014)));
    assert_eq!(builder.group, CdGroupId(7));
    let success = cooldown::duration(data.widget(), builder.group, UseOutcome::Success);
    assert_eq!(success, Duration::from_secs(120));
    let detector = WidgetConfig::find(&data, ItemId(220001)).unwrap();
    let fail = cooldown::duration(data.widget(), detector.group, UseOutcome::Fail);
    assert_eq!(fail, Duration::from_secs(5));
}
