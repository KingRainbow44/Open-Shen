use std::collections::HashMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemCount, ItemId, ItemLimitType, ItemType};

use super::{AppliedVirtual, Currency};

/// Official `item_total_obtain_count_map_`: all ever obtained of each `globalItemLimit` item.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ObtainTotals(pub HashMap<ItemId, u32>);

/// Official `is_by_drop`: a drop is cut to the total but counts only once granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Obtain {
    Granted,
    Dropped,
}

/// Official `checkAndModifyTotalObtainCountAndModifyItemCount` per line: kept, then the cut parts.
pub(super) fn cut_to_totals(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    limit: ItemLimitType,
    obtain: Obtain,
) -> (Vec<ItemCount>, Vec<ItemCount>) {
    if limit == ItemLimitType::GM {
        return (items.to_vec(), Vec::new());
    }
    let data = world.resource::<GameData>().0.clone();

    let (mut kept, mut cut) = (Vec::with_capacity(items.len()), Vec::new());
    for &line in items {
        let cap = global_limit(&data, line.item);
        if cap == 0 {
            kept.push(line);
            continue;
        }

        let totals = world.get::<ObtainTotals>(player);
        let total = totals.and_then(|totals| totals.0.get(&line.item).copied());
        let total = total.unwrap_or(0);
        let count = line.count.min(cap.saturating_sub(total));
        if count < line.count {
            cut.push(ItemCount {
                item: line.item,
                count: line.count - count,
            });
        }
        if count == 0 {
            continue;
        }

        if obtain == Obtain::Granted {
            let mut entity = world.entity_mut(player);
            let mut totals = entity.entry::<ObtainTotals>().or_default().into_mut();
            totals.0.insert(line.item, total.saturating_add(count));
        }
        kept.push(ItemCount {
            item: line.item,
            count,
        });
    }

    (kept, cut)
}

/// Official reads it for materials, weapons and furniture alone; no furniture row sets one.
fn global_limit(data: &ResourcePack, item: ItemId) -> u32 {
    let applied = AppliedVirtual::ALL.map(AppliedVirtual::item_id);
    if Currency::from_item(item).is_some() || applied.contains(&item) {
        return 0;
    }
    if let Some(row) = data.item().materials.get(item) {
        return match row.item_type {
            ItemType::Material => row.global_item_limit,
            _ => 0,
        };
    }
    data.weapon()
        .weapons
        .get(item)
        .map_or(0, |row| row.global_item_limit)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::basic::testing::{Harness, KEEPSAKE, NOW, ORE};
    use crate::item::{ActionReason, count, grant, limit_drop};

    fn line(item: ItemId, count: u32) -> ItemCount {
        ItemCount { item, count }
    }

    fn total(harness: &Harness, item: ItemId) -> Option<u32> {
        let totals = harness.world.get::<ObtainTotals>(harness.player)?;
        totals.0.get(&item).copied()
    }

    fn reason(limit: ItemLimitType) -> ActionReason {
        ActionReason::limited(ActionReasonType::GM, limit)
    }

    #[test]
    fn a_grant_past_the_global_item_limit_is_cut_to_what_it_leaves() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let none = reason(ItemLimitType::NONE);

        grant(&mut harness.world, player, &[line(KEEPSAKE, 8)], none);
        let report = grant(&mut harness.world, player, &[line(KEEPSAKE, 5)], none);
        assert_eq!(report.lost, [line(KEEPSAKE, 3)]);
        let report = grant(&mut harness.world, player, &[line(KEEPSAKE, 1)], none);
        assert_eq!(report.lost, [line(KEEPSAKE, 1)]);

        assert_eq!(count(&harness.world, player, KEEPSAKE), 10);
        assert_eq!(total(&harness, KEEPSAKE), Some(10));
    }

    #[test]
    fn a_drop_is_cut_to_the_total_and_never_counts_it() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let roll = [line(KEEPSAKE, 15), line(ORE, 3)];

        let dropped = limit_drop(&mut harness.world, player, &roll, ItemLimitType::NONE);
        assert_eq!(dropped, [line(KEEPSAKE, 10), line(ORE, 3)]);
        assert_eq!(total(&harness, KEEPSAKE), None);
        let none = reason(ItemLimitType::NONE);
        grant(&mut harness.world, player, &[line(KEEPSAKE, 4)], none);

        let dropped = limit_drop(&mut harness.world, player, &roll, ItemLimitType::NONE);
        assert_eq!(dropped, [line(KEEPSAKE, 6), line(ORE, 3)]);
    }

    #[test]
    fn a_gm_grant_and_an_item_without_a_global_item_limit_skip_the_total() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let gm = reason(ItemLimitType::GM);
        let report = grant(&mut harness.world, player, &[line(KEEPSAKE, 12)], gm);
        assert!(report.lost.is_empty());
        let none = reason(ItemLimitType::NONE);
        grant(&mut harness.world, player, &[line(ORE, 500)], none);

        assert_eq!(count(&harness.world, player, KEEPSAKE), 12);
        assert_eq!(harness.world.get::<ObtainTotals>(player), None);
    }

    #[test]
    fn the_obtain_totals_survive_a_save() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let none = reason(ItemLimitType::NONE);
        grant(&mut harness.world, player, &[line(KEEPSAKE, 4)], none);

        let restored = Harness::restored(&harness.snapshot(), NOW, false);

        let reloaded = restored.world.get::<ObtainTotals>(restored.player);
        assert_eq!(reloaded, Some(&ObtainTotals([(KEEPSAKE, 4)].into())));
    }
}
