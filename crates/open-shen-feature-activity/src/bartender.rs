//! Official `BartenderActivity`'s order cancel; its orders and formulas are not built (079).

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{BartenderCancelOrderReq, BartenderCancelOrderRsp};
use open_shen_resources::NewActivityType;
use open_shen_types::Retcode;

use crate::dungeon_context::opening_of_type;
use crate::record::Activities;

/// Official `onBartenderCancelOrderReq`: nothing to undo, so an open content answers 0.
pub(crate) fn on_cancel_order(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BartenderCancelOrderReq,
) -> BartenderCancelOrderRsp {
    let retcode = cancel_order(world, ctx.player);

    BartenderCancelOrderRsp {
        retcode: retcode.0,
        quest_id: if retcode == Retcode::ACTIVITY_CLOSE {
            0
        } else {
            req.quest_id
        },
        ..BartenderCancelOrderRsp::default()
    }
}

fn cancel_order(world: &World, player: Entity) -> Retcode {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Bartender) else {
        return Retcode::ACTIVITY_CLOSE;
    };
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    if record.is_some_and(|record| record.content_closed) {
        return Retcode::FAIL;
    }

    Retcode::SUCC
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{NewActivityRow, ResourcePack, Table, TypeName};

    use super::*;
    use crate::ids::ActivityId;
    use crate::testing::*;

    const BARTENDER: u32 = 5062;
    const QUEST: u32 = 70_502;

    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: BARTENDER,
            activity_type: TypeName::Known(NewActivityType::Bartender),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn cancel(harness: &mut Harness) -> BartenderCancelOrderRsp {
        let req = BartenderCancelOrderReq {
            quest_id: QUEST,
            ..BartenderCancelOrderReq::default()
        };
        harness.request(req.into())
    }

    #[test]
    fn a_cancel_answers_success_while_the_content_is_open_and_fail_once_closed() {
        let mut harness = Harness::open_in(BARTENDER, pack());

        let open = cancel(&mut harness);
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(BARTENDER)).unwrap();
        record.content_closed = true;
        let closed = cancel(&mut harness);

        assert_eq!((open.retcode, open.quest_id), (0, QUEST));
        assert_eq!((closed.retcode, closed.quest_id), (Retcode::FAIL.0, QUEST));
    }

    #[test]
    fn a_cancel_without_the_opening_activity_answers_activity_close() {
        let mut harness = Harness::open_in(BANNER, pack());

        let closed = cancel(&mut harness);

        assert_eq!(
            (closed.retcode, closed.quest_id),
            (Retcode::ACTIVITY_CLOSE.0, 0)
        );
    }
}
