//! Anecdotes: the states the 7.2 client draws their NPCs and offers their talks from.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_types::Retcode;

use crate::exec_state::ExecState;
use crate::notify::audience;
use crate::tables;

/// The states 7.2's `QUEST_COND_ANECDOTE_STATE_EQUALS` talk conds wait for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum AnecdoteState {
    /// Its opening talks begin here; the 7.2 client lists an anecdote at 2 as new.
    Open = 2,
    /// `FINISH_ANECDOTE` leaves it here, where its closing talks begin.
    Finished = 3,
}

impl AnecdoteState {
    pub(crate) const fn code(self) -> u32 {
        self as u32
    }
}

fn info(id: u32, finished: &BTreeSet<u32>) -> wire::AnecdoteInfo {
    let (state, finish_count) = if finished.contains(&id) {
        (AnecdoteState::Finished, 1)
    } else {
        (AnecdoteState::Open, 0)
    };

    wire::AnecdoteInfo {
        id,
        state: state.code(),
        finish_count,
        ..Default::default()
    }
}

/// Agent: every row open until finished, as the refresh that picks the open ones is server-only.
pub(crate) fn on_get_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::AnecdoteGetDataReq,
) -> wire::AnecdoteGetDataRsp {
    let data = tables(world);
    let quest = data.quest();

    let none = BTreeSet::new();
    let held = world.get::<ExecState>(ctx.player);
    let finished = held.map_or(&none, |state| &state.finished_anecdotes);
    let anecdote_info_list = quest
        .anecdotes
        .iter()
        .map(|row| info(row.id, finished))
        .collect();
    let unlock_area_list = quest.anecdote_areas.iter().map(|row| row.area_id).collect();

    wire::AnecdoteGetDataRsp {
        retcode: Retcode::SUCC.0,
        anecdote_info_list,
        anecdote_area_info: Some(wire::AnecdoteAreaInfo {
            unlock_area_list,
            ..Default::default()
        }),
        anecdote_wish_info: Some(wire::AnecdoteWishInfo::default()),
        anecdote_reward_info: Some(wire::AnecdoteRewardInfo::default()),
        ..Default::default()
    }
}

/// After `FINISH_ANECDOTE`; the 7.2 client updates the one anecdote it names.
pub(crate) fn notify_finished(world: &mut World, player: Entity, id: u32) {
    let Some(to) = audience(world, player) else {
        return;
    };

    let finished = BTreeSet::from([id]);
    let notify = wire::AnecdoteInfoUpdateNotify {
        anecdote_info_list: vec![info(id, &finished)],
        ..Default::default()
    };
    send(world, Recipient::Player(to), notify);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_state::exec_state;
    use crate::testing::{ANECDOTE, ANECDOTE_AREA, Harness, OTHER_ANECDOTE, of};

    fn anecdote(id: u32, state: AnecdoteState, finish_count: u32) -> wire::AnecdoteInfo {
        wire::AnecdoteInfo {
            id,
            state: state.code(),
            finish_count,
            ..Default::default()
        }
    }

    fn get_data(harness: &mut Harness) -> wire::AnecdoteGetDataRsp {
        let ctx = harness.ctx();
        on_get_data(
            &mut harness.world,
            &ctx,
            wire::AnecdoteGetDataReq::default(),
        )
    }

    #[test]
    fn the_reply_opens_every_anecdote_row_and_unlocks_every_area() {
        let mut harness = Harness::new();

        let rsp = get_data(&mut harness);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            rsp.anecdote_info_list,
            [
                anecdote(ANECDOTE, AnecdoteState::Open, 0),
                anecdote(OTHER_ANECDOTE, AnecdoteState::Open, 0)
            ]
        );
        let areas = rsp.anecdote_area_info.unwrap().unlock_area_list;
        assert_eq!(areas, [ANECDOTE_AREA]);
    }

    #[test]
    fn the_reply_carries_the_wish_and_reward_the_7_2_client_throws_without() {
        let mut harness = Harness::new();

        let rsp = get_data(&mut harness);

        assert!(rsp.anecdote_wish_info.is_some());
        assert!(rsp.anecdote_reward_info.is_some());
    }

    #[test]
    fn a_finished_anecdote_reads_finished_once() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        exec_state(world, player)
            .finished_anecdotes
            .insert(ANECDOTE);

        let rsp = get_data(&mut harness);

        assert_eq!(
            rsp.anecdote_info_list[0],
            anecdote(ANECDOTE, AnecdoteState::Finished, 1)
        );
        assert_eq!(rsp.anecdote_info_list[1].state, AnecdoteState::Open.code());
    }

    #[test]
    fn a_finish_sends_only_the_finished_anecdote() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        exec_state(world, player)
            .finished_anecdotes
            .insert(ANECDOTE);
        harness.settle();
        harness.sent();

        notify_finished(&mut harness.world, harness.player, ANECDOTE);

        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Finished, 1)]
        );
    }
}
