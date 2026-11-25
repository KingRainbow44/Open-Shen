//! Activity sales: official `activated_activity_sale_set_` and the weapon upgrade ratio it drives.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ActivitySaleChangeNotify;
use open_shen_resources::ActivitySaleRow;
use open_shen_types::ItemId;
use tracing::warn;

use crate::ids::ActivityId;
use crate::record::Activities;
use crate::send_to;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaleChange {
    Activate,
    Deactivate,
}

/// Official `ACTIVATE_SALE` and `DEACTIVATE_SALE`: the notify goes out even when nothing changed.
pub(crate) fn change(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    sale_id: u32,
    change: SaleChange,
) {
    let data = world.resource::<GameData>().0.clone();
    if !data.activity().sales.contains(sale_id) {
        warn!("activity {activity:?}: sale {sale_id} has no NewActivitySaleExcelConfigData row");
        return;
    }
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };
    let Some(record) = activities.records.get_mut(&activity) else {
        return;
    };

    match change {
        SaleChange::Activate => record.activated_sales.insert(sale_id),
        SaleChange::Deactivate => record.activated_sales.remove(&sale_id),
    };

    let notify = ActivitySaleChangeNotify {
        sale_id,
        is_close: change == SaleChange::Deactivate,
        ..ActivitySaleChangeNotify::default()
    };
    send_to(world, player, notify);
}

/// The union of the listed records' sales; callers pick which records count.
pub(crate) fn activated_in(
    world: &World,
    player: Entity,
    activities: &[ActivityId],
) -> BTreeSet<u32> {
    let Some(records) = world.get::<Activities>(player) else {
        return BTreeSet::new();
    };
    let listed = activities
        .iter()
        .filter_map(|activity| records.get(*activity));

    listed
        .flat_map(|record| record.activated_sales.iter().copied())
        .collect()
}

/// Official `getActivitySaleWeaponUpgradeRatio`, 1.0 for no sale.
pub(crate) fn weapon_upgrade_ratio(world: &World, player: Entity, weapon: ItemId) -> f32 {
    let Some(activities) = world.get::<Activities>(player) else {
        return 1.0;
    };
    let now = world.resource::<WallClock>().now();
    let sales = &world.resource::<GameData>().0.activity().sales;

    let mut best = 0.0_f32;
    for (_, record) in activities.iter() {
        if !record.is_opening(now) {
            continue;
        }
        for &id in &record.activated_sales {
            let Some(sale) = sales.get(id).and_then(ActivitySaleRow::weapon_upgrade) else {
                continue;
            };
            if sale.weapon == weapon && sale.ratio > best {
                best = sale.ratio;
            }
        }
    }

    // Official reads a best of 1 or below as no sale at all.
    if best > 1.0 { best } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::state::QuestBook;
    use open_shen_player_quest::vars::set_global_var;
    use open_shen_proto::game::{
        ActivityCondStateChangeNotify, GetActivityInfoReq, GetActivityInfoRsp,
    };

    use super::*;
    use crate::testing::*;

    fn with_var_cond() -> Harness {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(QuestBook::default());
        harness
    }

    fn set_var(harness: &mut Harness, value: i32) {
        let player = harness.player;
        set_global_var(&mut harness.world, player, VAR_KEY, value);
        harness.settle();
    }

    fn sales_of(harness: &Harness, activity: u32) -> Vec<u32> {
        let sales = harness.record(activity).activated_sales;
        sales.into_iter().collect()
    }

    fn sale_notifies(harness: &mut Harness) -> Vec<(u32, bool)> {
        let notifies = harness.sent_of::<ActivitySaleChangeNotify>().into_iter();
        notifies
            .map(|notify| (notify.sale_id, notify.is_close))
            .collect()
    }

    fn set_sales(harness: &mut Harness, activity: u32, sales: &[u32]) {
        let player = harness.player;
        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        let record = activities.records.get_mut(&ActivityId(activity)).unwrap();
        record.activated_sales = sales.iter().copied().collect();
    }

    #[test]
    fn a_meeting_cond_activates_its_sale_and_lists_it_in_the_cond_notify() {
        let mut harness = with_var_cond();

        set_var(&mut harness, 2);

        assert_eq!(sales_of(&harness, OTHER), [VAR_SALE]);
        let sent = harness.sent();
        let sale = sent
            .iter()
            .filter_map(|packet| ActivitySaleChangeNotify::try_from(packet.clone()).ok());
        let sale: Vec<_> = sale
            .map(|notify| (notify.sale_id, notify.is_close))
            .collect();
        assert_eq!(sale, [(VAR_SALE, false)]);
        let conds = sent
            .into_iter()
            .filter_map(|packet| ActivityCondStateChangeNotify::try_from(packet).ok());
        let lists: Vec<_> = conds.map(|notify| notify.activated_sale_id_list).collect();
        assert_eq!(lists, [vec![VAR_SALE]]);
    }

    #[test]
    fn an_expiring_cond_deactivates_its_sale() {
        let mut harness = with_var_cond();
        set_var(&mut harness, 2);
        harness.sent();

        set_var(&mut harness, 3);

        assert!(sales_of(&harness, OTHER).is_empty());
        assert_eq!(sale_notifies(&mut harness), [(VAR_SALE, true)]);
    }

    #[test]
    fn a_sale_the_pack_lacks_changes_nothing() {
        let mut harness = with_var_cond();
        let player = harness.player;

        change(
            &mut harness.world,
            player,
            ActivityId(OTHER),
            77,
            SaleChange::Activate,
        );

        assert!(sales_of(&harness, OTHER).is_empty());
        assert!(sale_notifies(&mut harness).is_empty());
    }

    #[test]
    fn activity_info_lists_the_sales_of_the_opening_records_asked_for() {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(1, OTHER), month(2, BANNER)]);
        set_sales(&mut harness, OTHER, &[VAR_SALE]);
        set_sales(&mut harness, BANNER, &[DOUBLE_SALE]);

        let ask = |ids: Vec<u32>| GetActivityInfoReq {
            activity_id_list: ids,
            ..GetActivityInfoReq::default()
        };
        let both: GetActivityInfoRsp = harness.request(ask(vec![OTHER, BANNER]).into());
        let one: GetActivityInfoRsp = harness.request(ask(vec![OTHER]).into());

        assert_eq!(both.activated_sale_id_list, [VAR_SALE, DOUBLE_SALE]);
        assert_eq!(one.activated_sale_id_list, [VAR_SALE]);
    }

    #[test]
    fn the_upgrade_ratio_is_the_largest_opening_sale_of_that_weapon() {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(1, OTHER), month(2, BANNER)]);
        let player = harness.player;
        let ratio =
            |harness: &Harness, weapon| weapon_upgrade_ratio(&harness.world, player, weapon);

        assert_eq!(ratio(&harness, SALE_WEAPON), 1.0);
        set_sales(&mut harness, OTHER, &[VAR_SALE, HALF_SALE]);
        assert_eq!(ratio(&harness, SALE_WEAPON), 1.5);
        assert_eq!(ratio(&harness, HALF_SALE_WEAPON), 1.0);
        set_sales(&mut harness, BANNER, &[DOUBLE_SALE]);
        assert_eq!(ratio(&harness, SALE_WEAPON), 2.0);

        harness.apply_next(vec![month(1, OTHER)]);
        assert_eq!(ratio(&harness, SALE_WEAPON), 1.5);
    }
}
