//! Plot contents: the only ones official `isQuestContentProcessedByClient` lets the client move.

use open_shen_resources::{QuestContent, QuestContentType};

use super::{ContentCx, ContentEvent, Step, first_is};

fn plot(kind: QuestContentType, content: &QuestContent, event: &ContentEvent) -> Option<Step> {
    let ContentEvent::Plot {
        kind: sent,
        param,
        add,
    } = *event
    else {
        return None;
    };
    (sent == kind && first_is(content, param)).then_some(Step::Add(add))
}

pub(super) fn finish_plot(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    plot(QuestContentType::FinishPlot, content, event)
}

pub(super) fn not_finish_plot(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    plot(QuestContentType::NotFinishPlot, content, event)
}
