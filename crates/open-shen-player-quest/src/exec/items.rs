//! Execs that take items from the bag, as official `subItem` with what is held.

use open_shen_player_core::item::{Cost, ItemClass, check_cost, classify, count, pay};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::QuestExec;
use open_shen_types::{ItemCount, ItemId, Retcode};

use super::{ExecCx, ExecError, ExecParams};
use crate::tables;

pub(super) fn del_pack_item(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let item = ItemId(params.u32(0)?);
    let count = params.u32(1)?;

    take(cx, &[ItemCount { item, count }])
}

pub(super) fn del_pack_item_batch(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let list = params.list(0, &[',', ':'])?;
    let (pairs, []) = list.as_chunks::<2>() else {
        return Err(params.bad(0, "id:count pairs"));
    };

    let lines: Vec<ItemCount> = pairs
        .iter()
        .map(|&[item, count]| ItemCount {
            item: ItemId(item),
            count,
        })
        .collect();
    take(cx, &lines)
}

pub(super) fn del_all_specific_pack_item(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let ids = ExecParams::of(exec).list(0, &[','])?;

    let lines: Vec<ItemCount> = ids
        .into_iter()
        .map(|id| ItemCount {
            item: ItemId(id),
            count: u32::MAX,
        })
        .collect();
    take(cx, &lines)
}

/// Each line capped at the held material count; what is not held is skipped.
fn take(cx: &mut ExecCx, lines: &[ItemCount]) -> Result<(), ExecError> {
    let data = tables(cx.world);
    let held = |item| match classify(&data, item) {
        Some(ItemClass::Material) => count(cx.world, cx.player, item),
        _ => 0,
    };

    let cost: Vec<ItemCount> = lines
        .iter()
        .map(|line| ItemCount {
            item: line.item,
            count: line.count.min(held(line.item)),
        })
        .filter(|line| line.count > 0)
        .collect();
    if cost.is_empty() {
        return Ok(());
    }

    let reason = ActionReasonType::QUEST_ACTION;
    let token = check_cost(cx.world, cx.player, &Cost(cost), reason)
        .map_err(|code| ExecError::Refused(Retcode(code.0)))?;
    pay(cx.world, token);
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{count, grant};
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::ItemId;

    use super::*;
    use crate::testing::{Harness, MAIN, MATERIAL, QUEST, run_exec};

    fn hold(harness: &mut Harness, held: u32) {
        let line = ItemCount {
            item: MATERIAL,
            count: held,
        };
        grant(
            &mut harness.world,
            harness.player,
            &[line],
            ActionReasonType::GM.into(),
        );
        harness.settle();
    }

    fn held(harness: &Harness) -> u32 {
        count(&harness.world, harness.player, MATERIAL)
    }

    #[test]
    fn del_pack_item_removes_what_is_held_when_short() {
        let mut harness = Harness::new();
        hold(&mut harness, 3);
        let material = MATERIAL.0.to_string();

        run_exec(&mut harness, QUEST, MAIN, del_pack_item, &[&material, "2"]).unwrap();
        assert_eq!(held(&harness), 1);
        run_exec(&mut harness, QUEST, MAIN, del_pack_item, &[&material, "5"]).unwrap();
        assert_eq!(held(&harness), 0);
        run_exec(&mut harness, QUEST, MAIN, del_pack_item, &[&material, "5"]).unwrap();
    }

    #[test]
    fn del_pack_item_batch_takes_id_count_pairs_and_skips_what_is_not_held() {
        let mut harness = Harness::new();
        hold(&mut harness, 3);
        let batch = format!("{}:2,{}:1", MATERIAL.0, ItemId(100306).0);

        run_exec(&mut harness, QUEST, MAIN, del_pack_item_batch, &[&batch]).unwrap();
        assert_eq!(held(&harness), 1);

        let odd = format!("{}:2,7", MATERIAL.0);
        let refused = run_exec(&mut harness, QUEST, MAIN, del_pack_item_batch, &[&odd]);
        assert!(matches!(refused, Err(ExecError::BadParam { index: 0, .. })));
        assert_eq!(held(&harness), 1);
    }

    #[test]
    fn del_all_specific_pack_item_takes_every_held_one() {
        let mut harness = Harness::new();
        hold(&mut harness, 3);
        let ids = format!("{},{}", MATERIAL.0, ItemId(100306).0);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            del_all_specific_pack_item,
            &[&ids],
        )
        .unwrap();

        assert_eq!(held(&harness), 0);
    }
}
