//! Accept conds on the bag and the obtain history.

use open_shen_player_core::item::{self, ItemHistory};
use open_shen_resources::QuestCond;
use open_shen_types::ItemId;

use crate::cond::CondCx;
use crate::reads::WorldReads;

/// Official `getPackMaterialCount` against `params[1]`.
fn held(cx: &CondCx, cond: &QuestCond) -> Option<(i64, i64)> {
    let [item, count, ..] = cond.params[..] else {
        return None;
    };
    let have = u32::try_from(item).map_or(0, |item| item::count(cx.world, cx.player, ItemId(item)));
    Some((i64::from(have), count))
}

pub(super) fn pack_have_item(cx: &CondCx, cond: &QuestCond) -> bool {
    held(cx, cond).is_some_and(|(have, count)| have >= count)
}

pub(super) fn item_num_less_than(cx: &CondCx, cond: &QuestCond) -> bool {
    held(cx, cond).is_some_and(|(have, count)| have < count)
}

pub(super) fn item_num_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    held(cx, cond).is_some_and(|(have, count)| have == count)
}

pub(super) fn item_num_greater(cx: &CondCx, cond: &QuestCond) -> bool {
    held(cx, cond).is_some_and(|(have, count)| have > count)
}

pub(super) fn item_num_less(cx: &CondCx, cond: &QuestCond) -> bool {
    held(cx, cond).is_some_and(|(have, count)| have < count)
}

/// Recovered: the 7.2 client's talk cond evaluator has no case for it, so its default fails.
pub(super) fn pack_have_any_item(_: &CondCx, _: &QuestCond) -> bool {
    false
}

/// Recovered: the quick-use widget is `params[0]` when `params[1]` is 1, else it is not.
pub(super) fn pack_have_item_with_id(cx: &CondCx, cond: &QuestCond) -> bool {
    let param = |index: usize| cond.params.get(index).copied().unwrap_or(0);
    let held = (WorldReads::of(cx.world).quick_use_widget)(cx.world, cx.player);
    let is_it = held.is_some_and(|material| i64::from(material.0) == param(0));

    is_it == (param(1) == 1)
}

pub(super) fn history_got_any_item(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(history) = cx.world.get::<ItemHistory>(cx.player) else {
        return false;
    };
    cond.params
        .iter()
        .filter_map(|&item| u32::try_from(item).ok())
        .any(|item| history.contains(ItemId(item)))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{Cost, check_cost, grant, pay};
    use open_shen_proto::game::ActionReasonType;
    use open_shen_resources::{QuestCondType, TypeName};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::testing::{Harness, MAIN, MATERIAL, QUEST};

    fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestCond::default()
        }
    }

    fn line(count: u32) -> ItemCount {
        ItemCount {
            item: MATERIAL,
            count,
        }
    }

    #[test]
    fn pack_have_item_needs_the_full_count() {
        let mut harness = Harness::new();
        grant(
            &mut harness.world,
            harness.player,
            &[line(2)],
            ActionReasonType::GM.into(),
        );
        let (world, player) = (&harness.world, harness.player);
        let cx = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };
        let item = i64::from(MATERIAL.0);

        assert!(pack_have_item(
            &cx,
            &cond(QuestCondType::PackHaveItem, &[item, 2])
        ));
        assert!(!pack_have_item(
            &cx,
            &cond(QuestCondType::PackHaveItem, &[item, 3])
        ));
        assert!(item_num_less_than(
            &cx,
            &cond(QuestCondType::ItemNumLessThan, &[item, 3])
        ));
        assert!(!item_num_less_than(
            &cx,
            &cond(QuestCondType::ItemNumLessThan, &[item, 2])
        ));
        assert!(!pack_have_item(
            &cx,
            &cond(QuestCondType::PackHaveItem, &[item])
        ));
    }

    #[test]
    fn pack_have_any_item_never_holds_whatever_is_held() {
        let mut harness = Harness::new();
        grant(
            &mut harness.world,
            harness.player,
            &[line(2)],
            ActionReasonType::GM.into(),
        );
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        };
        let item = i64::from(MATERIAL.0);

        assert!(!pack_have_any_item(
            &cx,
            &cond(QuestCondType::PackHaveAnyItem, &[item])
        ));
        assert!(!pack_have_any_item(
            &cx,
            &cond(QuestCondType::PackHaveAnyItem, &[])
        ));
    }

    #[test]
    fn pack_have_item_with_id_asks_whether_the_quick_use_widget_is_the_item() {
        let mut harness = Harness::new();
        let holds = |harness: &Harness, params: &[i64]| {
            let cx = CondCx {
                world: &harness.world,
                player: harness.player,
                quest: QUEST,
                main: MAIN,
            };
            pack_have_item_with_id(&cx, &cond(QuestCondType::PackHaveItemWithId, params))
        };
        assert!(!holds(&harness, &[220122, 1]));
        assert!(holds(&harness, &[220122, 0]));

        harness.world.insert_resource(WorldReads {
            quick_use_widget: |_, _| Some(ItemId(220122)),
            ..WorldReads::default()
        });
        assert!(holds(&harness, &[220122, 1]));
        assert!(!holds(&harness, &[220122, 0]));
        assert!(!holds(&harness, &[220114, 1]));
        assert!(holds(&harness, &[220114, 0]));
        assert!(holds(&harness, &[220114, 2]));
        assert!(holds(&harness, &[]));
    }

    #[test]
    fn item_num_conds_compare_the_held_count_strictly() {
        let mut harness = Harness::new();
        grant(
            &mut harness.world,
            harness.player,
            &[line(2)],
            ActionReasonType::GM.into(),
        );
        let (world, player) = (&harness.world, harness.player);
        let cx = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };
        let item = i64::from(MATERIAL.0);
        let equal = |count| item_num_equal(&cx, &cond(QuestCondType::ItemNumEqual, &[item, count]));
        let greater =
            |count| item_num_greater(&cx, &cond(QuestCondType::ItemNumGreater, &[item, count]));
        let less = |count| item_num_less(&cx, &cond(QuestCondType::ItemNumLess, &[item, count]));

        assert!(equal(2) && !equal(1) && !equal(3));
        assert!(greater(1) && !greater(2));
        assert!(less(3) && !less(2));
        let unheld = cond(QuestCondType::ItemNumEqual, &[220026, 0]);
        assert!(item_num_equal(&cx, &unheld));
        for short in [
            item_num_equal(&cx, &cond(QuestCondType::ItemNumEqual, &[item])),
            item_num_greater(&cx, &cond(QuestCondType::ItemNumGreater, &[item])),
            item_num_less(&cx, &cond(QuestCondType::ItemNumLess, &[item])),
        ] {
            assert!(!short);
        }
    }

    #[test]
    fn history_got_any_item_holds_after_the_item_is_spent() {
        let mut harness = Harness::new();
        grant(
            &mut harness.world,
            harness.player,
            &[line(1)],
            ActionReasonType::GM.into(),
        );
        let cost = Cost(vec![line(1)]);
        let token = check_cost(
            &harness.world,
            harness.player,
            &cost,
            ActionReasonType::QUEST_ITEM,
        )
        .unwrap();
        pay(&mut harness.world, token);
        let (world, player) = (&harness.world, harness.player);
        let cx = CondCx {
            world,
            player,
            quest: QUEST,
            main: MAIN,
        };

        assert_eq!(item::count(world, player, MATERIAL), 0);
        let any = cond(
            QuestCondType::HistoryGotAnyItem,
            &[7, i64::from(MATERIAL.0)],
        );
        assert!(history_got_any_item(&cx, &any));
        assert!(!history_got_any_item(
            &cx,
            &cond(QuestCondType::HistoryGotAnyItem, &[7])
        ));
    }
}
