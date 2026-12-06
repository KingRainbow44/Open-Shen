//! Player-core's `ActivityCoins`, shown in the info of the activity that owns each coin.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActivityCoins;
use open_shen_resources::{NewActivityRow, NewActivityType, TypeName};
use open_shen_types::ItemId;

use crate::ids::ActivityId;
use crate::info::send_coin_info;
use crate::record::Activities;

/// Official `addVirtualItem`'s coins routed to an activity class; the rest go by the row's list.
const TYPED_OWNERS: [(ItemId, NewActivityType); 6] = [
    (ItemId(115), NewActivityType::SeaLampNew),
    (ItemId(127), NewActivityType::BlitzRush),
    (ItemId(128), NewActivityType::BlitzRush),
    (ItemId(137), NewActivityType::SeaLamp24),
    (ItemId(138), NewActivityType::SeaLamp24),
    (ItemId(139), NewActivityType::SeaLamp24),
];

/// Official `fillActivityCoinInfo` for `ActivityCoins`: every coin the row owns, held or not.
pub(crate) fn owned_coins(
    row: &NewActivityRow,
    held: impl Fn(ItemId) -> u32,
) -> BTreeMap<u32, u32> {
    let owned = ActivityCoins::IDS
        .into_iter()
        .filter(|&coin| owns(row, coin));
    owned.map(|coin| (coin.0, held(coin))).collect()
}

/// Official `findOpenningActivity<T>` for a typed coin, `findActivityIdByCoinType` for the rest.
fn owns(row: &NewActivityRow, coin: ItemId) -> bool {
    let typed = TYPED_OWNERS.iter().find(|(typed, _)| *typed == coin);
    match typed {
        Some(&(_, owner)) => row.activity_type == TypeName::Known(owner),
        None => row.coins.contains(&coin),
    }
}

/// Official `notifyActivityCoinInfo` after `addActivityCoin` and `subActivityCoin`.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let changed: Vec<ItemId> = match &event.kind {
        PlayerEventKind::ItemsObtained { items, .. } => {
            items.iter().map(|item| item.item_id).collect()
        }
        PlayerEventKind::ItemsLost { items, .. } => items.iter().map(|item| item.item).collect(),
        _ => return,
    };
    let coins: Vec<ItemId> = changed
        .into_iter()
        .filter(|&item| ActivityCoins::holds(item))
        .collect();
    if coins.is_empty() {
        return;
    }

    for activity in opening_owners(world, event.player, &coins) {
        send_coin_info(world, event.player, activity);
    }
}

fn opening_owners(world: &World, player: Entity, coins: &[ItemId]) -> Vec<ActivityId> {
    let Some(activities) = world.get::<Activities>(player) else {
        return Vec::new();
    };
    let rows = &world.resource::<GameData>().0.activity().activities;
    let now = world.resource::<WallClock>().now();

    let mut owners = Vec::new();
    for (&activity, record) in activities.iter() {
        let Some(row) = rows.get(activity.0) else {
            continue;
        };
        if record.is_opening(now) && coins.iter().any(|&coin| owns(row, coin)) {
            owners.push(activity);
        }
    }

    owners
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{self, ActionReason, Cost};
    use open_shen_proto::game::{ActionReasonType, ActivityCoinInfoNotify};
    use open_shen_resources::{Area, ResourcePack, ResourcesConfig, Table};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const LANTERN_TOKEN: ItemId = ItemId(190);
    const LANTERN_RITE: u32 = 2045;
    const TREASURE_HUNT_TOKEN: ItemId = ItemId(168);
    const TREASURE_HUNT: u32 = 5174;
    const BLITZ_TOKEN: ItemId = ItemId(127);

    fn row(activity_type: NewActivityType, coins: Vec<ItemId>) -> NewActivityRow {
        NewActivityRow {
            activity_type: TypeName::Known(activity_type),
            coins,
            ..NewActivityRow::default()
        }
    }

    fn held(coins: &[(ItemId, u32)]) -> Harness {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        let banner = activities.iter_mut().find(|row| row.activity_id == BANNER);
        banner.expect("the banner has a row").coins = vec![LANTERN_TOKEN];
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let mut pack = test_pack();
        pack.set_activity(tables);
        let mut harness = Harness::open_in(BANNER, pack);

        let items: Vec<ItemCount> = coins
            .iter()
            .map(|&(item, count)| ItemCount { item, count })
            .collect();
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();

        harness
    }

    #[test]
    fn a_typed_coin_belongs_to_its_class_and_a_listed_coin_to_its_row() {
        let counts = BTreeMap::from([(ItemId(137), 5), (LANTERN_TOKEN, 9)]);
        let held = |coin| counts.get(&coin).copied().unwrap_or(0);
        let lantern_rite = row(NewActivityType::SeaLamp24, Vec::new());
        let listed = row(NewActivityType::General, vec![LANTERN_TOKEN]);
        let banner = row(NewActivityType::GeneralBanner, Vec::new());

        assert_eq!(
            owned_coins(&lantern_rite, held),
            BTreeMap::from([(137, 5), (138, 0), (139, 0)])
        );
        assert_eq!(owned_coins(&listed, held), BTreeMap::from([(190, 9)]));
        assert_eq!(owned_coins(&listed, |_| 0), BTreeMap::from([(190, 0)]));
        assert!(owned_coins(&banner, held).is_empty());
    }

    #[test]
    fn the_owner_s_info_carries_its_held_coins() {
        let harness = held(&[(LANTERN_TOKEN, 4)]);

        let info = activity_info(&harness.world, harness.player, ActivityId(BANNER));

        let coins = BTreeMap::from([(LANTERN_TOKEN.0, 4)]);
        assert_eq!(info.unwrap().activity_coin_map, coins);
    }

    #[test]
    fn a_grant_or_a_payment_of_an_owned_coin_notifies_the_owner() {
        let mut harness = held(&[(LANTERN_TOKEN, 4)]);
        let granted: Vec<ActivityCoinInfoNotify> = harness.sent_of();
        let lines = vec![ItemCount {
            item: LANTERN_TOKEN,
            count: 3,
        }];
        let player = harness.player;
        let reason = ActionReasonType::GM;
        let token = item::check_cost(&harness.world, player, &Cost(lines), reason).unwrap();
        item::pay(&mut harness.world, token);
        harness.settle();

        let paid: Vec<ActivityCoinInfoNotify> = harness.sent_of();

        assert_eq!(granted.len(), 1);
        assert_eq!(
            (granted[0].activity_id, granted[0].schedule_id),
            (BANNER, 1)
        );
        assert_eq!(granted[0].activity_coin_map, BTreeMap::from([(190, 4)]));
        assert_eq!(paid.len(), 1);
        assert_eq!(paid[0].activity_coin_map, BTreeMap::from([(190, 1)]));
    }

    #[test]
    fn every_activity_coin_has_a_7_2_owner_and_the_client_s_lookup_owners_hold_theirs() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: path.into() };
        let pack = ResourcePack::load(&config, &[Area::Activity]).unwrap();
        let rows = &pack.activity().activities;

        let unowned: Vec<ItemId> = ActivityCoins::IDS
            .into_iter()
            .filter(|&coin| !rows.iter().any(|row| owns(row, coin)))
            .collect();
        let lantern_rite = rows.get(LANTERN_RITE).unwrap();
        let treasure_hunt = rows.get(TREASURE_HUNT).unwrap();

        assert!(unowned.is_empty(), "no 7.2 activity owns {unowned:?}");
        assert!(owns(lantern_rite, LANTERN_TOKEN));
        assert!(owns(treasure_hunt, TREASURE_HUNT_TOKEN));
    }

    #[test]
    fn a_coin_no_open_activity_owns_notifies_nothing() {
        let mut harness = held(&[(BLITZ_TOKEN, 2)]);

        assert!(harness.sent_of::<ActivityCoinInfoNotify>().is_empty());
    }
}
