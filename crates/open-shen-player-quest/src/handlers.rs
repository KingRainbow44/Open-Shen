//! The quest requests that only touch quest state, with the var request living in `vars/mod.rs`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::QuestContentType;
use open_shen_types::{MainQuestId, Retcode};

use crate::content::ContentEvent;
use crate::notify::video_key_text;
use crate::state::{ParentQuestState, QuestBook};
use crate::tables;
use crate::trigger::update;

/// Plot types only, the rest the client does not process.
fn client_plot(content_type: u32, param: u32, add: u32) -> Option<ContentEvent> {
    let kind = QuestContentType::from_code(content_type).filter(|kind| {
        matches!(
            kind,
            QuestContentType::FinishPlot | QuestContentType::NotFinishPlot
        )
    })?;

    Some(ContentEvent::Plot { kind, param, add })
}

pub(crate) fn on_add_content_progress(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AddQuestContentProgressReq,
) -> wire::AddQuestContentProgressRsp {
    let Some(plot) = client_plot(req.content_type, req.param, req.add_progress) else {
        return wire::AddQuestContentProgressRsp { retcode: Retcode::FAIL.0, ..Default::default() };
    };

    update(world, ctx.player, plot);

    wire::AddQuestContentProgressRsp {
        retcode: Retcode::SUCC.0,
        content_type: req.content_type,
        ..Default::default()
    }
}

/// Moves every plot entry, and fails when any entry was not a plot.
pub(crate) fn on_add_content_progress_batch(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AddQuestContentProgressBatchReq,
) -> wire::AddQuestContentProgressBatchRsp {
    let mut retcode = Retcode::SUCC;
    for info in req.progress_info_list {
        match client_plot(info.content_type, info.param, info.add_progress) {
            Some(plot) => update(world, ctx.player, plot),
            None => retcode = Retcode::FAIL,
        }
    }

    wire::AddQuestContentProgressBatchRsp { retcode: retcode.0, ..Default::default() }
}

/// A running parent's keys, 0 and empty when it has none.
fn parent_video_keys(
    world: &World,
    player: Entity,
    main: MainQuestId,
) -> Result<(u64, String), Retcode> {
    let running = world
        .get::<QuestBook>(player)
        .and_then(|book| book.parent(main))
        .is_some_and(|parent| parent.state == ParentQuestState::None);
    if !running {
        return Err(Retcode::FAIL);
    }

    let data = tables(world);
    let row = data.quest().mains.get(main).ok_or(Retcode::FAIL)?;

    Ok((row.video_key, row.aes_key.to_string()))
}

pub(crate) fn on_get_video_key(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::GetParentQuestVideoKeyReq,
) -> wire::GetParentQuestVideoKeyRsp {
    let main = MainQuestId(req.parent_quest_id);
    let (retcode, (video_key, aes_key_text)) = match parent_video_keys(world, ctx.player, main) {
        Ok(keys) => (Retcode::SUCC, keys),
        Err(retcode) => (retcode, (0, String::new())),
    };

    wire::GetParentQuestVideoKeyRsp {
        retcode: retcode.0,
        parent_quest_id: req.parent_quest_id,
        video_key,
        video_key_text: video_key_text(video_key),
        aes_key_text,
        ..Default::default()
    }
}

/// The 7.2 Paimon menu clock opens only on an empty list.
///
/// No exec keeps a per-main lock yet.
pub(crate) fn on_get_game_time_locked_quest_list(
    _: &mut World,
    _: &HandlerCtx,
    _: wire::GetGameTimeLockedQuestListReq,
) -> wire::GetGameTimeLockedQuestListRsp {
    wire::GetGameTimeLockedQuestListRsp { retcode: Retcode::SUCC.0, ..Default::default() }
}

/// Nothing ever puts a player in focus mode, so there is none to quit.
pub(crate) fn on_focus_quit(
    _: &mut World,
    _: &HandlerCtx,
    req: wire::QuestFocusQuitReq,
) -> wire::QuestFocusQuitRsp {
    wire::QuestFocusQuitRsp {
        retcode: Retcode::QUEST_NOT_IN_FOCUS_MODE.0,
        reason: req.reason,
        ..Default::default()
    }
}

/// Quick launch is not built, so every launch is refused as closed.
pub(crate) fn on_quick_launch(
    _: &mut World,
    _: &HandlerCtx,
    req: wire::QuestQuickLaunchReq,
) -> wire::QuestQuickLaunchRsp {
    wire::QuestQuickLaunchRsp {
        retcode: Retcode::QUEST_QUICK_LAUNCH_OPENSTATE_OFF.0,
        quest_id: req.quest_id,
        is_enter_focus_mode: req.is_enter_focus_mode,
        ..Default::default()
    }
}

/// No external system unlocks quests yet.
pub(crate) fn on_unlock_external_system(
    _: &mut World,
    _: &HandlerCtx,
    req: wire::UnlockExternalSystemQuestReq,
) -> wire::UnlockExternalSystemQuestRsp {
    wire::UnlockExternalSystemQuestRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        external_system_unlock_type: req.external_system_unlock_type,
        parent_quest_id: req.parent_quest_id,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{AES_KEY, Harness, MAIN, QUEST, TIME_MAIN, TIME_QUEST, VIDEO_KEY, plot};

    fn req(kind: QuestContentType) -> wire::AddQuestContentProgressReq {
        wire::AddQuestContentProgressReq {
            content_type: kind.code(),
            param: u32::try_from(plot(QUEST)).unwrap(),
            add_progress: 1,
            ..Default::default()
        }
    }

    #[test]
    fn only_plot_contents_are_accepted_from_the_client() {
        let mut harness = Harness::with_live_quest();
        let ctx = harness.ctx();

        let refused =
            on_add_content_progress(&mut harness.world, &ctx, req(QuestContentType::TeamDead));
        assert_eq!(refused.retcode, Retcode::FAIL.0);
        assert_eq!(refused.content_type, 0);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Unfinished
        );

        let other = on_add_content_progress(
            &mut harness.world,
            &ctx,
            req(QuestContentType::NotFinishPlot),
        );
        assert_eq!(other.retcode, Retcode::SUCC.0);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Unfinished
        );

        let plot =
            on_add_content_progress(&mut harness.world, &ctx, req(QuestContentType::FinishPlot));
        assert_eq!(plot.retcode, Retcode::SUCC.0);
        assert_eq!(plot.content_type, QuestContentType::FinishPlot.code());
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Finished
        );
    }

    fn batch(kinds: &[QuestContentType]) -> wire::AddQuestContentProgressBatchReq {
        let entry = |kind: &QuestContentType| wire::QuestProgressInfo {
            content_type: kind.code(),
            param: u32::try_from(plot(QUEST)).unwrap(),
            add_progress: 1,
            ..Default::default()
        };

        wire::AddQuestContentProgressBatchReq {
            progress_info_list: kinds.iter().map(entry).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_batch_moves_each_plot_entry_and_fails_on_any_other() {
        let mut harness = Harness::with_live_quest();
        let ctx = harness.ctx();

        let plots = batch(&[QuestContentType::NotFinishPlot]);
        let plots = on_add_content_progress_batch(&mut harness.world, &ctx, plots);
        assert_eq!(plots.retcode, Retcode::SUCC.0);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Unfinished
        );

        let mixed = batch(&[QuestContentType::TeamDead, QuestContentType::FinishPlot]);
        let mixed = on_add_content_progress_batch(&mut harness.world, &ctx, mixed);
        assert_eq!(mixed.retcode, Retcode::FAIL.0);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Finished
        );
    }

    fn ask(harness: &mut Harness, main: MainQuestId) -> wire::GetParentQuestVideoKeyRsp {
        let ctx = harness.ctx();
        let req = wire::GetParentQuestVideoKeyReq { parent_quest_id: main.0, ..Default::default() };

        on_get_video_key(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_running_parent_gets_its_main_s_video_key() {
        let mut harness = Harness::with_live_quest();
        let rsp = ask(&mut harness, MAIN);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.parent_quest_id, rsp.video_key), (MAIN.0, VIDEO_KEY));
        assert_eq!(rsp.video_key_text, VIDEO_KEY.to_string());
        assert_eq!(rsp.aes_key_text, AES_KEY);
    }

    #[test]
    fn a_running_parent_without_a_key_gets_zero() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: TIME_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });

        let rsp = ask(&mut harness, TIME_MAIN);
        assert_eq!((rsp.retcode, rsp.video_key), (Retcode::SUCC.0, 0));
        assert_eq!(rsp.video_key_text, "");
        assert_eq!(rsp.aes_key_text, "");
    }

    #[test]
    fn an_unknown_or_finished_parent_is_refused_without_a_key() {
        let mut harness = Harness::with_finished_parent();
        let never_accepted = MainQuestId(1);

        let finished = ask(&mut harness, MAIN);
        let unknown = ask(&mut harness, never_accepted);

        assert_eq!((finished.retcode, finished.video_key), (Retcode::FAIL.0, 0));
        assert_eq!(finished.aes_key_text, "");
        assert_eq!(
            (unknown.retcode, unknown.parent_quest_id),
            (Retcode::FAIL.0, never_accepted.0)
        );
    }

    #[test]
    fn the_game_time_locked_quest_list_is_empty_with_a_quest_running() {
        let mut harness = Harness::with_live_quest();
        let ctx = harness.ctx();

        let req = wire::GetGameTimeLockedQuestListReq::default();
        let rsp = on_get_game_time_locked_quest_list(&mut harness.world, &ctx, req);

        assert_eq!(rsp, wire::GetGameTimeLockedQuestListRsp::default());
    }
}
