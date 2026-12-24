//! The Field Notes of the Snezhnayan mines: entries quests write and the player reads.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_types::Retcode;
use tracing::debug;

use crate::exec::state::{ExecState, exec_state};
use crate::notify::{audience, uid};

const WRITTEN: u32 = 1;
const READ: u32 = 2;

fn message(entries: impl IntoIterator<Item = (u32, u32)>) -> wire::WorkerNotebookDataNotify {
    let pair = |(key, value)| wire::Uint32Pair { key, value, ..Default::default() };

    wire::WorkerNotebookDataNotify {
        data_list: entries.into_iter().map(pair).collect(),
        ..Default::default()
    }
}

/// The login burst. The client shows no toast for the first one, so we send an empty one too.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let state = world.get::<ExecState>(player);
    let entries = state.map(|state| state.notebook.clone());
    let notify = message(entries.unwrap_or_default());

    if let Some(uid) = uid(world, player) {
        send(world, Recipient::Player(uid), notify);
    }
}

pub(crate) fn notify(world: &mut World, player: Entity, entry: u32, value: u32) {
    if let Some(uid) = audience(world, player) {
        send(world, Recipient::Player(uid), message([(entry, value)]));
    }
}

/// The page marks an entry read once it was shown.
pub(crate) fn on_set(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::SetWorkerNotebookDataReq,
) -> wire::SetWorkerNotebookDataRsp {
    let read = read(world, ctx.player, req.data_id, req.value);
    if let Err(retcode) = read {
        debug!(
            "{}: notebook entry {} not set to {}: {retcode}",
            ctx.uid, req.data_id, req.value
        );
    }

    wire::SetWorkerNotebookDataRsp {
        retcode: read.err().unwrap_or(Retcode::SUCC).0,
        data_id: req.data_id,
        value: req.value,
        ..Default::default()
    }
}

fn read(world: &mut World, player: Entity, entry: u32, value: u32) -> Result<(), Retcode> {
    let mut state = exec_state(world, player);
    let held = state.notebook.get_mut(&entry).ok_or(Retcode::FAIL)?;
    if value != READ || !(WRITTEN..=READ).contains(held) {
        return Err(Retcode::FAIL);
    }
    *held = READ;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::set_notebook_value;
    use crate::testing::{Harness, MAIN, QUEST, of, run_exec};

    const ENTRY: u32 = 1_010_102;

    fn set(harness: &mut Harness, data_id: u32, value: u32) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::SetWorkerNotebookDataReq { data_id, value, ..Default::default() };

        Retcode(on_set(&mut harness.world, &ctx, req).retcode)
    }

    fn sent_entries(harness: &mut Harness) -> Vec<Vec<(u32, u32)>> {
        let sent: Vec<wire::WorkerNotebookDataNotify> = of(&harness.sent());
        let entries = |notify: wire::WorkerNotebookDataNotify| {
            let pairs = notify.data_list.into_iter();
            pairs.map(|pair| (pair.key, pair.value)).collect()
        };

        sent.into_iter().map(entries).collect()
    }

    #[test]
    fn a_quest_writes_an_entry_the_player_can_then_only_read() {
        let mut harness = Harness::new();
        let unwritten = set(&mut harness, ENTRY, READ);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_notebook_value,
            &["1010102", "1"],
        )
        .unwrap();

        assert_eq!(unwritten, Retcode::FAIL);
        assert_eq!(sent_entries(&mut harness), [[(ENTRY, WRITTEN)]]);
        assert_eq!(set(&mut harness, ENTRY, 3), Retcode::FAIL);
        assert_eq!(set(&mut harness, ENTRY, READ), Retcode::SUCC);
    }

    #[test]
    fn the_burst_lists_the_entries_even_when_there_are_none() {
        let mut harness = Harness::new();
        notify_all(&mut harness.world, harness.player);
        exec_state(&mut harness.world, harness.player)
            .notebook
            .insert(ENTRY, READ);
        notify_all(&mut harness.world, harness.player);

        assert_eq!(sent_entries(&mut harness), [vec![], vec![(ENTRY, READ)]]);
    }
}
