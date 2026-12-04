//! Anecdotes: the states the 7.2 client draws their NPCs and offers their talks from.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{AnecdoteAreaRow, AnecdoteRow, ResourcePack};
use open_shen_types::Retcode;

use crate::api::parent_state;
use crate::event::ParentQuestStateChanged;
use crate::exec_state::{ExecState, exec_state};
use crate::notify::audience;
use crate::occupancy::is_place_held;
use crate::state::ParentQuestState;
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

/// Whether the guide parent quest has opened anecdotes for `player`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guide {
    Finished,
    Pending,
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

/// Agent: nothing before the guide quest, then every row no started step's place holds.
fn listed<'a>(
    rows: impl IntoIterator<Item = &'a AnecdoteRow>,
    guide: Guide,
    place_held: impl Fn(u32) -> bool,
) -> Vec<&'a AnecdoteRow> {
    if guide == Guide::Pending {
        return Vec::new();
    }

    let free = |row: &&AnecdoteRow| !row.places.iter().any(|place| place_held(*place));
    rows.into_iter().filter(free).collect()
}

/// The areas, in table order, that hold at least one listed anecdote.
fn unlocked_areas<'a>(
    areas: impl IntoIterator<Item = &'a AnecdoteAreaRow>,
    listed: &[&AnecdoteRow],
) -> Vec<u32> {
    let used: BTreeSet<u32> = listed.iter().map(|row| row.area_id).collect();
    let areas = areas.into_iter().map(|row| row.area_id);

    areas.filter(|area| used.contains(area)).collect()
}

fn guide(world: &World, player: Entity) -> Guide {
    let Some(main) = tables(world).quest().anecdote_guide else {
        return Guide::Finished;
    };

    match parent_state(world, player, main) {
        Some(ParentQuestState::Finished) => Guide::Finished,
        _ => Guide::Pending,
    }
}

fn listed_for<'a>(world: &World, player: Entity, data: &'a ResourcePack) -> Vec<&'a AnecdoteRow> {
    let rows = data.quest().anecdotes.iter();
    listed(rows, guide(world, player), |place| {
        is_place_held(world, player, place)
    })
}

fn infos(world: &World, player: Entity, listed: &[&AnecdoteRow]) -> Vec<wire::AnecdoteInfo> {
    let none = BTreeSet::new();
    let held = world.get::<ExecState>(player);
    let finished = held.map_or(&none, |state| &state.finished_anecdotes);

    listed.iter().map(|row| info(row.id, finished)).collect()
}

pub(crate) fn on_get_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::AnecdoteGetDataReq,
) -> wire::AnecdoteGetDataRsp {
    let data = tables(world);
    let listed = listed_for(world, ctx.player, &data);
    let anecdote_info_list = infos(world, ctx.player, &listed);
    let unlock_area_list = unlocked_areas(data.quest().anecdote_areas.iter(), &listed);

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

/// The 7.2 client sends it when an anecdote's last talk ends; without it the talk replays.
pub(crate) fn on_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AnecdoteFinishReq,
) -> wire::AnecdoteFinishRsp {
    let id = req.anecdote_id;
    let retcode = if tables(world).quest().anecdotes.contains(id) {
        finish(world, ctx.player, id);
        Retcode::SUCC
    } else {
        Retcode::FAIL
    };

    wire::AnecdoteFinishRsp {
        retcode: retcode.0,
        anecdote_id: id,
        ..Default::default()
    }
}

/// Records `id` finished and tells the client, which updates only the anecdote it names.
pub(crate) fn finish(world: &mut World, player: Entity, id: u32) {
    exec_state(world, player).finished_anecdotes.insert(id);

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

/// The guide quest's finish sends the anecdotes it opened; their areas unlock at the next login.
pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    let guide = tables(world).quest().anecdote_guide;
    if event.state != ParentQuestState::Finished || guide != Some(event.main_id) {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(to) = audience(world, player) else {
        return;
    };

    let data = tables(world);
    let listed = listed_for(world, player, &data);
    let notify = wire::AnecdoteInfoUpdateNotify {
        anecdote_info_list: infos(world, player, &listed),
        ..Default::default()
    };
    send(world, Recipient::Player(to), notify);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_state::exec_state;
    use crate::state::{ParentQuest, QuestBook};
    use crate::testing::{
        ANECDOTE, ANECDOTE_AREA, ANECDOTE_GUIDE, Harness, OTHER_ANECDOTE, UID, of,
    };

    fn anecdote(id: u32, state: AnecdoteState, finish_count: u32) -> wire::AnecdoteInfo {
        wire::AnecdoteInfo {
            id,
            state: state.code(),
            finish_count,
            ..Default::default()
        }
    }

    fn row(id: u32, area_id: u32, places: &[u32]) -> AnecdoteRow {
        AnecdoteRow {
            id,
            area_id,
            places: places.to_vec(),
        }
    }

    fn ids(rows: &[&AnecdoteRow]) -> Vec<u32> {
        rows.iter().map(|row| row.id).collect()
    }

    fn get_data(harness: &mut Harness) -> wire::AnecdoteGetDataRsp {
        let ctx = harness.ctx();
        on_get_data(
            &mut harness.world,
            &ctx,
            wire::AnecdoteGetDataReq::default(),
        )
    }

    fn finish_guide(harness: &mut Harness) {
        let mut guide = ParentQuest::new(ANECDOTE_GUIDE);
        guide.state = ParentQuestState::Finished;
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.parents.insert(ANECDOTE_GUIDE, guide);
    }

    fn finish_req(harness: &mut Harness, anecdote_id: u32) -> wire::AnecdoteFinishRsp {
        let ctx = harness.ctx();
        let req = wire::AnecdoteFinishReq {
            anecdote_id,
            ..Default::default()
        };
        on_finish(&mut harness.world, &ctx, req)
    }

    #[test]
    fn nothing_is_listed_before_the_guide_quest_finishes() {
        let rows = [row(1, 1, &[]), row(2, 2, &[])];

        let listed = listed(&rows, Guide::Pending, |_| false);

        assert!(listed.is_empty());
    }

    #[test]
    fn after_the_guide_quest_every_row_lists_but_one_whose_place_a_step_holds() {
        let rows = [
            row(1, 1, &[300404]),
            row(2, 1, &[]),
            row(3, 2, &[7, 300406]),
        ];

        let listed = listed(&rows, Guide::Finished, |place| place == 300406);

        assert_eq!(ids(&listed), [1, 2]);
    }

    #[test]
    fn only_areas_holding_a_listed_anecdote_unlock_in_table_order() {
        let areas = [3, 1, 2].map(|area_id| AnecdoteAreaRow { area_id });
        let rows = [row(1, 2, &[]), row(2, 3, &[]), row(3, 2, &[])];
        let listed: Vec<&AnecdoteRow> = rows.iter().collect();

        assert_eq!(unlocked_areas(&areas, &listed), [3, 2]);
        assert!(unlocked_areas(&areas, &[]).is_empty());
    }

    #[test]
    fn a_fresh_player_gets_no_anecdote_and_no_area() {
        let mut harness = Harness::new();

        let rsp = get_data(&mut harness);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.anecdote_info_list.is_empty());
        assert!(rsp.anecdote_area_info.unwrap().unlock_area_list.is_empty());
    }

    #[test]
    fn after_the_guide_quest_the_reply_opens_the_rows_and_unlocks_their_area() {
        let mut harness = Harness::new();
        finish_guide(&mut harness);

        let rsp = get_data(&mut harness);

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
        finish_guide(&mut harness);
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
        harness.settle();
        harness.sent();

        finish(&mut harness.world, harness.player, ANECDOTE);

        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Finished, 1)]
        );
    }

    #[test]
    fn the_client_finish_request_moves_the_anecdote_past_open_and_answers() {
        let mut harness = Harness::new();
        finish_guide(&mut harness);
        harness.sent();

        let rsp = finish_req(&mut harness, ANECDOTE);

        assert_eq!((rsp.retcode, rsp.anecdote_id), (Retcode::SUCC.0, ANECDOTE));
        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(
            sent[0].anecdote_info_list,
            [anecdote(ANECDOTE, AnecdoteState::Finished, 1)]
        );
        let listed = get_data(&mut harness).anecdote_info_list;
        assert_eq!(listed[0], anecdote(ANECDOTE, AnecdoteState::Finished, 1));
    }

    #[test]
    fn the_client_finish_request_refuses_an_unknown_anecdote() {
        let mut harness = Harness::new();

        let rsp = finish_req(&mut harness, 100101);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let state = harness.world.get::<ExecState>(harness.player);
        assert!(state.is_none_or(|state| state.finished_anecdotes.is_empty()));
    }

    #[test]
    fn the_guide_quest_finish_sends_the_anecdotes_it_opened() {
        let mut harness = Harness::new();
        finish_guide(&mut harness);
        harness.sent();
        let event = |main_id| ParentQuestStateChanged {
            uid: UID,
            main_id,
            state: ParentQuestState::Finished,
        };

        on_parent_quest_changed(&mut harness.world, &event(crate::testing::MAIN));
        assert!(of::<wire::AnecdoteInfoUpdateNotify>(&harness.sent()).is_empty());
        on_parent_quest_changed(&mut harness.world, &event(ANECDOTE_GUIDE));

        let sent: Vec<wire::AnecdoteInfoUpdateNotify> = of(&harness.sent());
        assert_eq!(sent[0].anecdote_info_list.len(), 2);
    }
}
