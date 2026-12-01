//! The content on feature-gcg's settles.

use open_shen_resources::QuestContent;

use super::{ContentCx, ContentEvent, Step};
use crate::tables;
use crate::trigger::QuestTrigger;

/// Official `onGCGLevelSettleEvent`'s win flag.
const WON: i64 = 1;
const LOST: i64 = 2;

/// Official `isQuestContentParamMatch`: exactly the level and the win flag, so a loss can fail.
pub(super) fn gcg_level_win(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::GcgLevelSettle { level_id, won }) = *event else {
        return None;
    };
    let [level, flag] = content.params[..] else {
        return None;
    };
    let settled = if won { WON } else { LOST };

    (level == i64::from(level_id) && flag == settled).then_some(Step::Add(1))
}

/// Assumed: `[1, 0]`, set to the place a won level holds in tutorial group `params[0]`, from 1.
pub(super) fn gcg_guide_progress(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::GcgLevelSettle {
        level_id,
        won: true,
    }) = *event
    else {
        return None;
    };
    let group = u32::try_from(*content.params.first()?).ok()?;

    let data = tables(cx.world);
    let levels = &data.gcg().game_groups.get(group)?.level_list;
    let place = levels.iter().position(|&level| level == level_id)?;

    Some(Step::Set(u32::try_from(place + 1).ok()?))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_resources::QuestContentType;

    use super::*;
    use crate::testing::{GCG_GUIDE_GROUP, Harness, MAIN, QUEST, content};

    fn step(params: &[i64], level_id: u32, won: bool) -> Option<Step> {
        let world = World::new();
        let cx = ContentCx {
            world: &world,
            player: Entity::PLACEHOLDER,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let settle = ContentEvent::World(QuestTrigger::GcgLevelSettle { level_id, won });
        gcg_level_win(
            &cx,
            &content(QuestContentType::GcgLevelWin, params),
            &settle,
        )
    }

    #[test]
    fn a_level_settle_moves_contents_of_its_level_and_its_result() {
        assert_eq!(step(&[20001, 1], 20001, true), Some(Step::Add(1)));
        assert_eq!(step(&[20001, 2], 20001, false), Some(Step::Add(1)));
        assert_eq!(step(&[20001, 1], 20001, false), None);
        assert_eq!(step(&[20001, 2], 20001, true), None);
        assert_eq!(step(&[20002, 1], 20001, true), None);
        assert_eq!(step(&[20001], 20001, true), None);
        assert_eq!(step(&[20001, 1, 0], 20001, true), None);
    }

    #[test]
    fn a_won_tutorial_level_sets_guide_progress_to_its_place_in_the_group() {
        let harness = Harness::new();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let guide = content(QuestContentType::GcgGuideProgress, &[GCG_GUIDE_GROUP, 0]);
        let other = content(
            QuestContentType::GcgGuideProgress,
            &[GCG_GUIDE_GROUP + 1, 0],
        );
        let settle =
            |level_id, won| ContentEvent::World(QuestTrigger::GcgLevelSettle { level_id, won });

        assert_eq!(
            gcg_guide_progress(&cx, &guide, &settle(30101, true)),
            Some(Step::Set(1))
        );
        assert_eq!(
            gcg_guide_progress(&cx, &guide, &settle(30104, true)),
            Some(Step::Set(3))
        );
        assert_eq!(gcg_guide_progress(&cx, &guide, &settle(30104, false)), None);
        assert_eq!(gcg_guide_progress(&cx, &guide, &settle(30103, true)), None);
        assert_eq!(gcg_guide_progress(&cx, &other, &settle(30101, true)), None);
    }
}
