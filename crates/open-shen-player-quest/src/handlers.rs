//! The quest requests that only touch quest state; the var request lives in `vars.rs`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::QuestContentType;
use open_shen_types::Retcode;

use crate::content::ContentEvent;
use crate::trigger::update;

/// Official `onAddQuestContentProgressReq`: plot types only (`isQuestContentProcessedByClient`).
pub(crate) fn on_add_content_progress(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AddQuestContentProgressReq,
) -> wire::AddQuestContentProgressRsp {
    let kind = QuestContentType::from_code(req.content_type).filter(|kind| {
        matches!(
            kind,
            QuestContentType::FinishPlot | QuestContentType::NotFinishPlot
        )
    });
    let retcode = match kind {
        Some(kind) => {
            let plot = ContentEvent::Plot {
                kind,
                param: req.param,
                add: req.add_progress,
            };
            update(world, ctx.player, plot);
            Retcode::SUCC
        }
        None => Retcode::FAIL,
    };

    wire::AddQuestContentProgressRsp {
        retcode: retcode.0,
        content_type: req.content_type,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::state;
    use crate::state::QuestState;
    use crate::testing::{Harness, QUEST, plot};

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
        assert_eq!(refused.content_type, QuestContentType::TeamDead.code());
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
}
