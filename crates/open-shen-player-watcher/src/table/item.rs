use open_shen_ecs::prelude::GameData;
use open_shen_player_core::item;
use open_shen_types::{ItemCount, ItemId};

use super::{Cx, id_set};
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::WatcherConfig;

/// Official `ObtainMaterialNumWatcher` and `ObtainItemNumWatcher`: p0 lists the ids counted.
pub(super) fn obtain_listed(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::ItemsObtained { items } = event else {
        return None;
    };
    listed_count(config, items)
}

/// Official `CostMaterialWatcher`.
pub(super) fn cost_listed(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::ItemsLost { items } = event else {
        return None;
    };
    listed_count(config, items)
}

/// Official `UseItemWatcher`.
pub(super) fn use_listed(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::ItemUsed { item_id, count } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&item_id.0)
        .then_some(Step::Add(count))
}

fn listed_count(config: &WatcherConfig, items: &[ItemCount]) -> Option<Step> {
    let ids = id_set(config, 0);
    let count: u32 = items
        .iter()
        .filter(|line| ids.contains(&line.item.0))
        .map(|line| line.count)
        .fold(0, u32::saturating_add);
    (count > 0).then_some(Step::Add(count))
}

/// Official `PossessMaterialNumWatcher`: an obtain of p0 raises progress to the held count.
pub(super) fn possess_material(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ItemsObtained { items } = event else {
        return None;
    };
    let material = ItemId(config.param(0)?);
    if !items.iter().any(|line| line.item == material) {
        return None;
    }
    Some(Step::Max(item::count(cx.world, cx.player, material)))
}

/// Its refresh sets the held count outright, but only a nonzero one.
pub(super) fn possess_material_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let held = item::count(cx.world, cx.player, ItemId(config.param(0)?));
    (held > 0).then_some(Step::Set(held))
}

/// Official `ObtainReliquaryNumWatcher`: p0 a rank, p1 "1" for that rank only, else at least it.
pub(super) fn obtain_reliquary(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ItemsObtained { items } = event else {
        return None;
    };
    let rank = config.param(0)?;
    let equal = config.param(1) == Some(1);
    let data = &cx.world.resource::<GameData>().0;
    let mut count = 0u32;
    for line in items {
        let Some(row) = data.item().reliquaries.get(line.item) else {
            continue;
        };
        let matches = if equal {
            row.rank_level == rank
        } else {
            row.rank_level >= rank
        };
        if matches {
            count = count.saturating_add(line.count);
        }
    }
    (count > 0).then_some(Step::Add(count))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::ItemCount;

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, ITEM, OTHER_ITEM, RELIC_RANK_4, RELIC_RANK_5, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Achievement, 1);

    #[test]
    fn obtain_material_num_counts_only_the_named_materials() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::ObtainMaterialNum,
            ["900001;900003", "", "", "", ""],
            100,
        );
        harness.add(ID, &watcher);

        harness.obtain(ITEM, 3);
        harness.obtain(OTHER_ITEM, 5);

        assert_eq!(harness.progress(ID).unwrap().cur, 3);
    }

    #[test]
    fn possess_material_num_reads_the_held_count() {
        let mut harness = Harness::new();
        harness.obtain(ITEM, 4);
        let watcher = config(
            WatcherTriggerType::PossessMaterialNum,
            ["900001", "", "", "", ""],
            10,
        );

        harness.add(ID, &watcher);
        assert_eq!(harness.progress(ID).unwrap().cur, 4);
        harness.obtain(ITEM, 2);

        assert_eq!(harness.progress(ID).unwrap().cur, 6);
    }

    #[test]
    fn cost_material_counts_what_was_paid() {
        let mut harness = Harness::new();
        harness.obtain(ITEM, 5);
        let watcher = config(
            WatcherTriggerType::CostMaterial,
            ["900001", "", "", "", ""],
            10,
        );
        harness.add(ID, &watcher);

        harness.pay(ITEM, 3);

        assert_eq!(harness.progress(ID).unwrap().cur, 3);
    }

    #[test]
    fn obtain_reliquary_num_matches_the_rank_exactly_or_at_least() {
        let mut harness = Harness::new();
        let exact = config(
            WatcherTriggerType::ObtainReliquaryNum,
            ["4", "1", "", "", ""],
            5,
        );
        let at_least = WatcherId::new(WatcherKind::Achievement, 2);
        harness.add(ID, &exact);
        harness.add(
            at_least,
            &config(
                WatcherTriggerType::ObtainReliquaryNum,
                ["4", "", "", "", ""],
                5,
            ),
        );

        harness.feed(WatcherEvent::ItemsObtained {
            items: vec![
                ItemCount {
                    item: RELIC_RANK_4,
                    count: 1,
                },
                ItemCount {
                    item: RELIC_RANK_5,
                    count: 1,
                },
            ],
        });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(at_least).unwrap().cur, 2);
    }
}
