//! The Quest Overview's Event Quests: ended events' stories, started again from the menu.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::is_open;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game as wire;
use open_shen_proto::game::QuestEventArchiveState as State;
use open_shen_resources::QuestEventArchiveRow;
use open_shen_types::{MainQuestId, Retcode};
use tracing::debug;

use crate::event::ParentQuestStateChanged;
use crate::gate::Gate;
use crate::lifecycle::{finished_once, parent_live};
use crate::state::QuestBook;
use crate::{api, focus, notify, tables};

/// The states last sent, absent until the login burst.
#[derive(Component, Debug, PartialEq)]
struct SentArchives(Vec<(u32, State)>);

fn state(world: &World, player: Entity, row: &QuestEventArchiveRow) -> State {
    let Some(book) = world.get::<QuestBook>(player) else {
        return State::NONE;
    };

    let started = |&main: &MainQuestId| parent_live(book, main) || finished_once(book, main);
    if row.mains.iter().all(|&main| finished_once(book, main)) {
        return State::FINISH;
    }
    if row.mains.iter().any(started) {
        return State::RUNNING;
    }

    let mut quests = row.pre_quest_id_list.iter();
    let mut open_states = row.open_states.iter();
    let ready = quests.all(|&quest| api::is_quest_finished(world, player, quest))
        && open_states.all(|&id| is_open(world, player, OpenStateId(id)));
    if ready { State::AVALIABLE } else { State::NONE }
}

fn states(world: &World, player: Entity) -> Vec<(u32, State)> {
    let data = tables(world);
    let rows = data.quest().event_archives.iter();
    rows.map(|row| (row.id, state(world, player, row)))
        .collect()
}

pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let states = states(world, player);
    if !states.is_empty() {
        send_states(world, player, states);
    }
}

/// Sends the states again when one changed since the burst.
pub(crate) fn refresh(world: &mut World, player: Entity) {
    let Some(sent) = world.get::<SentArchives>(player) else {
        return;
    };

    let states = states(world, player);
    if sent.0 != states {
        send_states(world, player, states);
    }
}

fn send_states(world: &mut World, player: Entity, states: Vec<(u32, State)>) {
    let Some(uid) = notify::uid(world, player) else {
        return;
    };

    let archive = |&(id, state): &(u32, State)| wire::QuestEventArchive {
        quest_event_archive_id: id,
        state,
        ..Default::default()
    };
    let info = wire::QuestEventArchiveInfo {
        quest_event_archive: states.iter().map(archive).collect(),
        ..Default::default()
    };
    let notify = wire::QuestEventArchiveInfoUpdateNotify {
        quest_event_archive_info: Some(info),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
    world.entity_mut(player).insert(SentArchives(states));
}

pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        refresh(world, player);
    }
}

pub(crate) fn on_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestEventArchiveStartReq,
) -> wire::QuestEventArchiveStartRsp {
    let started = start(world, ctx.player, req.quest_event_archive_id);
    if let Err(retcode) = started {
        debug!(
            "{} cannot start event story {}: {retcode}",
            ctx.uid, req.quest_event_archive_id
        );
    }

    wire::QuestEventArchiveStartRsp {
        retcode: started.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

fn start(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::BAN_OPEARATE_FOCUS);
    }

    let data = tables(world);
    let quests = data.quest();
    let row = quests
        .event_archives
        .get(id)
        .ok_or(Retcode::QUEST_NOT_EXIST)?;
    if state(world, player, row) != State::AVALIABLE {
        return Err(Retcode::FAIL);
    }

    // Its first step has no accept conds of its own: this request is what starts it.
    let main = *row.mains.first().ok_or(Retcode::QUEST_NOT_EXIST)?;
    let entry = quests
        .event_story_start(row)
        .ok_or(Retcode::QUEST_NOT_EXIST)?;
    api::force_accept(world, player, entry, Gate::Honour).map_err(|error| {
        debug!("event story {id}: its first step {entry} was refused: {error:?}");
        Retcode::FAIL
    })?;

    if focus::can_focus(world, player, main).is_ok() {
        focus::enter(world, player, main);
    }
    // Only a main that ends raises 'ParentQuestStateChanged', so we send its start ourselves.
    refresh(world, player);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::open_state;

    use super::*;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{
        EVENT_ARCHIVE, Harness, PRE_ARCHIVE_QUEST, STORY_MAIN, STORY_NEXT, STORY_QUEST, of,
    };

    const STATE: u32 = 6017;

    fn open(harness: &mut Harness, id: u32) {
        open_state::set(&mut harness.world, harness.player, OpenStateId(id), 1);
        harness.settle();
    }

    fn finish_the_quest_before(harness: &mut Harness) {
        harness.push(QuestOp::Accept {
            quest: PRE_ARCHIVE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
        harness.push(QuestOp::Finish { quest: PRE_ARCHIVE_QUEST });
    }

    /// The open state and the quest before it done, the burst sent.
    fn ready() -> Harness {
        let mut harness = Harness::new();
        finish_the_quest_before(&mut harness);
        open(&mut harness, STATE);
        notify_all(&mut harness.world, harness.player);
        harness.sent();

        harness
    }

    fn start_story(harness: &mut Harness, id: u32) -> Result<(), Retcode> {
        let started = start(&mut harness.world, harness.player, id);
        harness.settle();

        started
    }

    fn sent_states(harness: &mut Harness) -> Vec<State> {
        let sent: Vec<wire::QuestEventArchiveInfoUpdateNotify> = of(&harness.sent());
        let infos = sent
            .into_iter()
            .filter_map(|notify| notify.quest_event_archive_info);
        infos
            .flat_map(|info| info.quest_event_archive)
            .map(|archive| archive.state)
            .collect()
    }

    #[test]
    fn a_story_opens_with_its_open_state_and_the_quest_before_it() {
        let mut harness = Harness::new();
        notify_all(&mut harness.world, harness.player);
        open(&mut harness, STATE);
        let early = sent_states(&mut harness);

        finish_the_quest_before(&mut harness);
        refresh(&mut harness.world, harness.player);

        assert_eq!(early, [State::NONE]);
        assert_eq!(sent_states(&mut harness), [State::AVALIABLE]);
    }

    #[test]
    fn a_start_accepts_the_first_step_and_a_finished_story_reads_finished() {
        let mut harness = ready();

        assert_eq!(start_story(&mut harness, EVENT_ARCHIVE), Ok(()));
        assert!(harness.book().quest(STORY_QUEST).is_some());
        assert_eq!(sent_states(&mut harness), [State::RUNNING]);

        harness.push(QuestOp::Finish { quest: STORY_QUEST });
        harness.push(QuestOp::Finish { quest: STORY_NEXT });
        assert_eq!(sent_states(&mut harness), [State::FINISH]);
    }

    #[test]
    fn a_start_focuses_the_story_where_focus_mode_is_open() {
        let mut harness = ready();
        open(&mut harness, focus::OPEN_STATE_QUEST_FOCUS.0);

        start_story(&mut harness, EVENT_ARCHIVE).unwrap();

        assert_eq!(harness.book().focus, Some(STORY_MAIN));
    }

    #[test]
    fn a_story_not_open_running_or_unknown_is_refused() {
        let mut closed = Harness::new();
        let mut harness = ready();
        start_story(&mut harness, EVENT_ARCHIVE).unwrap();

        assert_eq!(start_story(&mut closed, EVENT_ARCHIVE), Err(Retcode::FAIL));
        assert_eq!(start_story(&mut harness, EVENT_ARCHIVE), Err(Retcode::FAIL));
        assert_eq!(start_story(&mut harness, 1), Err(Retcode::QUEST_NOT_EXIST));
    }
}
