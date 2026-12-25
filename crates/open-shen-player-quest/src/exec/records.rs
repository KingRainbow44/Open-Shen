//! Post-3.4 execs on player records with no system on main, and `OPEN_BORED`.

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestExec, train_figure_key};
use open_shen_types::AvatarId;

use super::{ExecCx, ExecError, ExecParams};
use crate::content::ContentEvent;
use crate::exec::state::{ExecState, exec_state};
use crate::intent::{ChangeCurrentAvatar, ShowTrainFigure};
use crate::pages::{events_book, glasses_chat, notebook};
use crate::trigger::update;

/// `["4004", "10106,10102"]`: a `QuestEventsConfigData` event, then the entries it unlocks.
pub(super) fn unlock_events_item(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    unlock_events_item_of(cx.world, cx.player, ExecParams::of(exec))
}

/// Shared with the talk exec of the same name and params.
pub(crate) fn unlock_events_item_of(
    world: &mut World,
    player: Entity,
    params: ExecParams,
) -> Result<(), ExecError> {
    let event = params.u32(0)?;
    let entries = params.list(1, &[','])?;

    let mut state = exec_state(world, player);
    for entry in entries {
        state.events_items.insert((event, entry));
    }

    events_book::notify(world, player, event);
    update(world, player, ContentEvent::ExecState);

    Ok(())
}

/// `["1010102", "1"]`: an entry of the Field Notes and the value it gets.
pub(crate) fn set_notebook_value(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (entry, value) = (params.u32(0)?, params.u32(1)?);

    exec_state(cx.world, cx.player)
        .notebook
        .insert(entry, value);
    notebook::notify(cx.world, cx.player, entry, value);

    Ok(())
}

/// `["17", "1"]`: a topic of the glasses' chat and the step it is shown up to.
pub(crate) fn set_glasses_chat_progress(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (topic, step) = (params.u32(0)?, params.u32(1)?);

    glasses_chat::show(cx.world, cx.player, topic, step).map_err(ExecError::Refused)
}

/// `["3", "2", "1"]`: the train's scene, unread, a figure in the train and 1 to show it.
pub(super) fn change_player_train_figure(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (figure, is_shown) = (params.u32(1)?, params.flag(2)?);
    if train_figure_key(figure).is_none() {
        return Err(params.bad(1, "a figure of the player's train"));
    }

    let was_shown = cx
        .world
        .get::<ExecState>(cx.player)
        .is_some_and(|state| state.train_figures.contains(&figure));
    if was_shown == is_shown {
        return Ok(());
    }

    let mut state = exec_state(cx.world, cx.player);
    if is_shown {
        state.train_figures.insert(figure);
    } else {
        state.train_figures.remove(&figure);
    }

    request(cx.world, ShowTrainFigure { uid: cx.uid, figure, is_shown });

    Ok(())
}

/// No 7.2 row.
///
/// An avatar id, whose team member the world makes current as a `ChangeAvatarReq`.
pub(super) fn change_current_avatar(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let change = ChangeCurrentAvatar {
        uid: cx.uid,
        avatar_id: AvatarId(ExecParams::of(exec).u32(0)?),
    };
    request(cx.world, change);

    Ok(())
}

/// No 7.2 row.
///
/// Agent pick: the quest checks of the exec's own parent quest.
pub(super) fn clear_quest_check_data(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    crate::pages::check::clear(cx.world, cx.player, cx.main);
    Ok(())
}

/// The bored play the switch enables is not built.
pub(super) fn open_bored(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    exec_state(cx.world, cx.player).bored_open = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::api;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{EVENTS_QUEST, Harness, MAIN, QUEST, UID, run_exec};

    fn state(harness: &Harness) -> ExecState {
        harness
            .world
            .get::<ExecState>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn unlocking_events_items_records_the_event_and_each_listed_entry() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unlock_events_item,
            &["4001", "10107"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unlock_events_item,
            &["4004", "10107"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unlock_events_item,
            &["4001", "10107"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unlock_events_item,
            &["4004", "10106,10102"],
        )
        .unwrap();
        let short = run_exec(&mut harness, QUEST, MAIN, unlock_events_item, &["4001"]);

        let wanted = BTreeSet::from([(4001, 10107), (4004, 10102), (4004, 10106), (4004, 10107)]);
        assert_eq!(state(&harness).events_items, wanted);
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn unlocking_the_last_listed_events_item_finishes_the_step_waiting_on_them() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: EVENTS_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });

        let unlock = unlock_events_item;

        run_exec(&mut harness, QUEST, MAIN, unlock, &["4004", "10101"]).unwrap();
        let waiting = api::state(&harness.world, harness.player, EVENTS_QUEST);
        run_exec(&mut harness, QUEST, MAIN, unlock, &["4004", "10107"]).unwrap();

        assert_eq!(waiting, QuestState::Unfinished);
        assert_eq!(
            api::state(&harness.world, harness.player, EVENTS_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn change_current_avatar_asks_for_the_avatar_by_id() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            change_current_avatar,
            &["10000005"],
        )
        .unwrap();
        let bad = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            change_current_avatar,
            &["lumine"],
        );

        let change = ChangeCurrentAvatar { uid: UID, avatar_id: AvatarId(10000005) };
        assert_eq!(harness.intents(), [format!("{change:?}")]);
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
    }

    #[test]
    fn a_train_figure_is_kept_and_shown_once_until_a_quest_takes_it_back() {
        let mut harness = Harness::new();
        let change = change_player_train_figure;

        for value in ["1", "1"] {
            run_exec(&mut harness, QUEST, MAIN, change, &["3", "18", value]).unwrap();
        }
        let kept = state(&harness).train_figures;
        run_exec(&mut harness, QUEST, MAIN, change, &["3", "18", "0"]).unwrap();
        let unknown = run_exec(&mut harness, QUEST, MAIN, change, &["3", "19", "1"]);

        assert_eq!(kept, BTreeSet::from([18]));
        assert!(state(&harness).train_figures.is_empty());
        let told = [true, false].map(|is_shown| {
            let show = ShowTrainFigure { uid: UID, figure: 18, is_shown };
            format!("{show:?}")
        });
        assert_eq!(harness.intents(), told);
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 1, .. })));
    }

    #[test]
    fn open_bored_switches_the_bored_play_on() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, open_bored, &["1"]).unwrap();

        assert!(state(&harness).bored_open);
    }
}
