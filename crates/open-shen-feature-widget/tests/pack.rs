use std::time::Duration;

use open_shen_feature_widget::config::{CdGroupId, ConsumeMode, SlotTag, WidgetConfig};
use open_shen_feature_widget::cooldown::{self, UseOutcome};
use open_shen_feature_widget::kind::{self, WidgetKind};
use open_shen_feature_widget::widgets::capture;
use open_shen_feature_widget::widgets::miracle_ring::RingRules;
use open_shen_resources::{Area, FireworksLaunchParam, MiracleTag, ResourcePack, ResourcesConfig};
use open_shen_types::{DropId, GadgetId, ItemCount, ItemId, MonsterId};

fn real_pack() -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, &[Area::Widget, Area::Item]).unwrap())
}

#[test]
fn the_7_2_widgets_load_with_every_cooldown_group() {
    let Some(data) = real_pack() else {
        return;
    };

    let tables = data.widget();

    assert_eq!((tables.widgets.len(), tables.cd_groups.len()), (132, 50));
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
fn the_recovered_and_legacy_names_resolve_121_of_the_132_widgets() {
    let Some(data) = real_pack() else {
        return;
    };

    let tables = data.widget();

    let unresolved = kind::unresolved(tables);

    assert_eq!(unresolved.len(), 132 - 121);
    assert!(
        unresolved.contains(&ItemId(220019)),
        "the blessing camera has no kind"
    );

    let kind_of = |material| WidgetConfig::find(&data, ItemId(material)).unwrap().kind;
    assert_eq!(kind_of(220001), Some(WidgetKind::OneoffGatherPointDetector));
    assert_eq!(kind_of(220014), Some(WidgetKind::AbilityGroupGenerator));
    assert_eq!(kind_of(220021), Some(WidgetKind::Activity));
    assert_eq!(kind_of(220029), Some(WidgetKind::AttachAbilityGroup));
    assert_eq!(kind_of(220005), Some(WidgetKind::AnchorPoint));
    assert_eq!(kind_of(220006), Some(WidgetKind::Bonfire));
    assert_eq!(kind_of(220043), Some(WidgetKind::CaptureAnimal));
    assert_eq!(kind_of(220035), Some(WidgetKind::UseAttachAbilityTrigger));
    assert_eq!(kind_of(220065), Some(WidgetKind::Background));
    assert_eq!(kind_of(220076), Some(WidgetKind::Sorush));
    assert_eq!(kind_of(220079), Some(WidgetKind::Sorush));
    for placed in [220098, 220106, 220121, 220132, 220138] {
        let kind = kind_of(placed);
        assert_eq!(kind, Some(WidgetKind::GadgetCreator), "{placed}");
    }
}

#[test]
fn the_7_2_glasses_220133_sit_in_quick_use_with_no_kind() {
    let Some(data) = real_pack() else {
        return;
    };

    let glasses = WidgetConfig::find(&data, ItemId(220133)).unwrap();

    assert_eq!(glasses.kind, None);
    assert_eq!(glasses.slots, [SlotTag::QuickUse]);
    assert_eq!(glasses.group, CdGroupId(19));
    assert_eq!(glasses.consume, ConsumeMode::Keep);
}

#[test]
fn the_7_2_fireworks_tables_hold_18_fireworks_and_every_launch_param() {
    let Some(data) = real_pack() else {
        return;
    };

    let tables = data.widget();

    assert_eq!(tables.fireworks.len(), 18);
    let first = tables.fireworks(ItemId(223001)).unwrap();
    assert_eq!(first.params().count(), 5);
    for kind in [
        FireworksLaunchParam::Repeat,
        FireworksLaunchParam::Interval,
        FireworksLaunchParam::Delay,
        FireworksLaunchParam::RoundInterval,
    ] {
        let range = tables
            .fireworks_launch(kind)
            .map(|row| row.adjust_range.len());
        assert_eq!(range, Some(2), "{kind:?}");
    }

    let bomb = WidgetConfig::find(&data, ItemId(220029)).unwrap();
    assert!(bomb.cd_after_trigger);
    let second = bomb.ability_group_second.as_deref();
    assert_eq!(second, Some("ActivityAbility_LudiHarpastum_BombTypeA"));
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

#[test]
fn the_7_2_sumeru_detector_and_capture_nets_read_their_recovered_kind() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Widget, Area::Monster]).unwrap();
    let kind_of = |material| WidgetConfig::find(&data, ItemId(material)).unwrap().kind;

    for detector in [220003, 220009, 220034, 220058] {
        assert_eq!(kind_of(detector), Some(WidgetKind::ClientDetector));
    }

    let net = data.widget().widget(ItemId(220043)).unwrap();
    assert_eq!(net.capture_tag_array, [1001, 1002, 1003]);
    assert_eq!(kind_of(220043), Some(WidgetKind::CaptureAnimal));

    let crab = MonsterId(28030301);
    let tags = capture::match_tags(&data, ItemId(220043), crab);
    assert_eq!(tags, [1001, 1002, 1003].into());
}

#[test]
fn the_7_2_teapot_is_a_gadget_creator_with_its_gadget_config() {
    let Some(data) = real_pack() else {
        return;
    };

    let pot = WidgetConfig::find(&data, ItemId(220026)).unwrap();
    let gadget = data.widget().gadget(GadgetId(70500025)).unwrap();

    assert_eq!(pot.kind, Some(WidgetKind::GadgetCreator));
    assert_eq!(
        (pot.gadget, pot.group),
        (Some(GadgetId(70500025)), CdGroupId(15))
    );
    assert_eq!(pot.consume, ConsumeMode::Keep);
    assert_eq!(gadget.max_count_by_player, 1);
    assert_eq!(gadget.distance_destroy_distance, 80.0);
    assert!(gadget.is_combat_destroy);
}

#[test]
fn the_7_2_quick_hit_tree_reads_its_reach_and_tree_limit() {
    let Some(data) = real_pack() else {
        return;
    };

    let row = kind::hit_tree(data.widget()).unwrap();

    assert_eq!(row.material, ItemId(220059));
    let reach = (row.hit_radius, row.hit_radius_tolerance, row.hit_num_limit);
    assert_eq!(reach, (8.0, 0.5, 20));
}

#[test]
fn the_7_2_miracle_ring_reads_its_row_values_and_drops() {
    let Some(data) = real_pack() else {
        return;
    };

    let rules = RingRules::of(&data).unwrap();

    assert_eq!(rules.material, ItemId(220021));
    assert_eq!(rules.gadget, GadgetId(70500020));
    assert_eq!(rules.use_cd, Duration::from_secs(5));
    assert_eq!(rules.combat_reach_m, 40.0);
    assert_eq!(
        (rules.reward_cd_s, rules.deliver_value, rules.drop_count),
        (597_600, 150, 5)
    );
    assert_eq!(rules.random_drop_prob, 0.5);
    assert_eq!(rules.add_pack.len(), 6);

    let item = data.item();
    assert_eq!(
        (item.miracle_rings.len(), item.miracle_ring_drops.len()),
        (349, 6)
    );

    let scoin = item.miracle_ring_drops.get(MiracleTag::Scoin).unwrap();
    assert_eq!(scoin.drop_id(), Some(DropId(21200100)));
}

#[test]
fn the_crystalfly_trap_takes_30_of_8_ores_for_a_week_and_gives_15_cores() {
    let Some(data) = real_pack() else {
        return;
    };

    let rules = data.item().wisp_cage_rules.as_ref().unwrap();

    assert_eq!(rules.energy_by_ore.len(), 8);
    let thirty_run_it = |&each: &u32| each * 30 == rules.needed_energy;
    assert!(rules.energy_by_ore.values().all(thirty_run_it));
    assert_eq!(rules.collect_time.as_secs(), 604_800);
    let cores = ItemCount { item: ItemId(100085), count: 15 };
    assert_eq!(rules.rewards, [cores]);
}
