//! The content on feature-gcg's settles.

use open_shen_resources::QuestContent;

use super::{ContentCx, ContentEvent, Step};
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

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_resources::QuestContentType;

    use super::*;
    use crate::testing::{MAIN, QUEST, content};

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
}
