use open_shen_ecs::prelude::GameData;
use open_shen_player_core::item::{self, Currency, ItemHistory};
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

/// The 7.2 `CONSUME_RESIN`: original resin paid; condensed resin is another item.
pub(super) fn consume_resin(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::ItemsLost { items } = event else {
        return None;
    };
    let resin = items
        .iter()
        .filter(|line| line.item == Currency::Resin.item_id());
    let spent = resin.map(|line| line.count).fold(0, u32::saturating_add);

    (spent > 0).then_some(Step::Add(spent))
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

/// Official `CollectSetOfReadingsWatcher`: an obtained book of set p0 checks the whole set.
pub(super) fn collect_set_of_readings(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ItemsObtained { items } = event else {
        return None;
    };
    let set_id = config.param(0)?;
    let materials = &cx.world.resource::<GameData>().0.item().materials;
    let in_set = |line: &ItemCount| {
        materials
            .get(line.item)
            .is_some_and(|row| row.set_id == set_id)
    };
    if !items.iter().any(in_set) {
        return None;
    }

    collect_set_of_readings_refresh(cx, config)
}

/// Official `isOnceGotAllItemsInSet`; a set with no book never holds.
pub(super) fn collect_set_of_readings_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let set_id = config.param(0)?;
    let history = cx.world.get::<ItemHistory>(cx.player);
    let got = |id| history.is_some_and(|history| history.contains(id));
    let data = &cx.world.resource::<GameData>().0;
    let mut books = data
        .item()
        .materials
        .iter()
        .filter(|row| row.set_id == set_id)
        .peekable();
    books.peek()?;

    books.all(|row| got(row.id)).then_some(Step::Set(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::Currency;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::ItemCount;

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{
        Harness, ITEM, OTHER_ITEM, READING_SET, READINGS, RELIC_RANK_4, RELIC_RANK_5, config,
    };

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
    fn consume_resin_counts_only_original_resin_paid() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::ConsumeResin, ["", "", "", "", ""], 1400);
        harness.add(ID, &watcher);

        harness.pay(Currency::Resin.item_id(), 40);
        harness.pay(ITEM, 3);
        harness.pay(Currency::Resin.item_id(), 20);

        assert_eq!(harness.progress(ID).unwrap().cur, 60);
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

    #[test]
    fn collect_set_of_readings_finishes_on_the_last_book_of_its_set() {
        let mut harness = Harness::new();
        let set_id = READING_SET.to_string();
        let watcher = config(
            WatcherTriggerType::CollectSetOfReadings,
            [&set_id, "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        harness.obtain(READINGS[0], 1);
        harness.obtain(ITEM, 1);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.obtain(READINGS[1], 1);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn collect_set_of_readings_refresh_counts_books_obtained_before_the_add() {
        let mut harness = Harness::new();
        harness.obtain(READINGS[0], 1);
        harness.obtain(READINGS[1], 1);
        let set = |set_id: &str| {
            config(
                WatcherTriggerType::CollectSetOfReadings,
                [set_id, "", "", "", ""],
                1,
            )
        };
        let bookless = WatcherId::new(WatcherKind::Achievement, 2);

        harness.add(ID, &set(&READING_SET.to_string()));
        harness.add(bookless, &set("99"));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(bookless).unwrap().cur, 0);
    }
}
