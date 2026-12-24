//! The book of clues and evidence a trial or case keeps, and the questions they answer.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_types::Retcode;
use tracing::debug;

use crate::exec::state::{ExecState, exec_state};
use crate::notify::{audience, uid};
use crate::tables;

fn info(world: &World, player: Entity, event_id: u32) -> wire::QuestEventsInfo {
    let state = world.get::<ExecState>(player).cloned().unwrap_or_default();
    let unlocked = state
        .events_items
        .iter()
        .filter(|(event, _)| *event == event_id);

    let data = tables(world);
    let givings = data
        .quest()
        .events_givings
        .iter()
        .filter(|row| row.event_id == event_id);
    // The client can only answer a giving it finds listed here.
    let giving_list = givings.map(|row| {
        let given = state.events_givings.get(&row.id).copied();
        wire::QuestEventsGiving {
            giving_id: row.id,
            given_item_id_list: given.into_iter().collect(),
            is_finished: given.is_some(),
            ..Default::default()
        }
    });

    wire::QuestEventsInfo {
        event_id,
        unlocked_item_id_list: unlocked.map(|(_, item)| *item).collect(),
        giving_list: giving_list.collect(),
        ..Default::default()
    }
}

/// The login burst: every event, as the client keeps nothing of its own.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let data = tables(world);
    let rows = data.quest().events.iter();
    let events: Vec<_> = rows.map(|row| info(world, player, row.id)).collect();
    if events.is_empty() {
        return;
    }

    if let Some(uid) = uid(world, player) {
        let notify = wire::QuestEventsInfoNotify { event_info_list: events, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }
}

pub(crate) fn notify(world: &mut World, player: Entity, event_id: u32) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    let notify = wire::QuestEventsInfoNotify {
        event_info_list: vec![info(world, player, event_id)],
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// On success the client goes on with the giving's right talk, on any refusal with its wrong one.
pub(crate) fn on_give_item(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestEventsGiveItemReq,
) -> wire::QuestEventsGiveItemRsp {
    let answered = answer(world, ctx.player, req.giving_id, req.item_id);
    if let Err(retcode) = answered {
        debug!(
            "{}: entry {} does not answer giving {}: {retcode}",
            ctx.uid, req.item_id, req.giving_id
        );
    }

    wire::QuestEventsGiveItemRsp {
        retcode: answered.err().unwrap_or(Retcode::SUCC).0,
        giving_id: req.giving_id,
        item_id: req.item_id,
        ..Default::default()
    }
}

fn answer(world: &mut World, player: Entity, giving_id: u32, item: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data
        .quest()
        .events_givings
        .get(giving_id)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;

    let mut state = exec_state(world, player);
    let unlocked = state.events_items.contains(&(row.event_id, item));
    if !unlocked || !row.answers.contains(&item) {
        return Err(Retcode::FAIL);
    }

    state.events_givings.insert(giving_id, item);
    notify(world, player, row.event_id);

    Ok(())
}

/// Only the red point of an entry looked at; no message carries it back to the client.
pub(crate) fn on_view_item(
    _: &mut World,
    _: &HandlerCtx,
    _: wire::QuestEventsViewItemReq,
) -> wire::QuestEventsViewItemRsp {
    wire::QuestEventsViewItemRsp { retcode: Retcode::SUCC.0, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{EVENTS_GIVING, Harness, of};

    const EVENT: u32 = 4001;
    const RIGHT: u32 = 10110;
    const WRONG: u32 = 10108;

    /// Two entries of `EVENT` unlocked, `RIGHT` one of them.
    fn with_clues() -> Harness {
        let mut harness = Harness::new();
        exec_state(&mut harness.world, harness.player)
            .events_items
            .extend([(EVENT, RIGHT), (EVENT, WRONG)]);

        harness
    }

    fn give(harness: &mut Harness, item_id: u32) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::QuestEventsGiveItemReq {
            giving_id: EVENTS_GIVING,
            item_id,
            ..Default::default()
        };

        Retcode(on_give_item(&mut harness.world, &ctx, req).retcode)
    }

    #[test]
    fn the_burst_lists_an_event_with_its_entries_and_open_questions() {
        let mut harness = with_clues();
        notify_all(&mut harness.world, harness.player);

        let sent: Vec<wire::QuestEventsInfoNotify> = of(&harness.sent());

        let event = &sent[0].event_info_list[0];
        assert_eq!(event.unlocked_item_id_list, [WRONG, RIGHT]);
        let giving = &event.giving_list[0];
        assert_eq!(
            (giving.giving_id, giving.is_finished),
            (EVENTS_GIVING, false)
        );
    }

    #[test]
    fn only_an_unlocked_right_entry_answers_the_question() {
        let mut locked = Harness::new();
        let mut harness = with_clues();

        assert_eq!(give(&mut locked, RIGHT), Retcode::FAIL);
        assert_eq!(give(&mut harness, WRONG), Retcode::FAIL);
        assert_eq!(give(&mut harness, RIGHT), Retcode::SUCC);
        let state = harness.world.get::<ExecState>(harness.player).unwrap();
        assert_eq!(state.events_givings.get(&EVENTS_GIVING), Some(&RIGHT));
    }
}
