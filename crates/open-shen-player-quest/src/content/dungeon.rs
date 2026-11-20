//! Contents on dungeons: entering one, and the last settle of each.

use open_shen_resources::QuestContent;
use open_shen_types::DungeonId;

use super::{ContentCx, ContentEvent, Step, first_is};
use crate::notify::Refreshing;
use crate::reads::WorldReads;
use crate::state::{DungeonSettle, QuestBook};
use crate::trigger::QuestTrigger;

pub(super) fn enter_dungeon(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::EnterDungeon { dungeon_id }) = *event else {
        return None;
    };
    first_is(content, dungeon_id.0).then_some(Step::Add(1))
}

pub(super) fn finish_dungeon(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::FinishDungeon { dungeon_id }) = *event else {
        return None;
    };
    first_is(content, dungeon_id.0).then_some(Step::Add(1))
}

pub(super) fn finish_dungeon_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    settled_now(cx, content, DungeonSettle::Finished)
}

pub(super) fn fail_dungeon(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::FailDungeon { dungeon_id }) = *event else {
        return None;
    };
    first_is(content, dungeon_id.0).then_some(Step::Add(1))
}

pub(super) fn fail_dungeon_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    settled_now(cx, content, DungeonSettle::Failed)
}

/// Official `isLastDungeonFinished` and `isLastDungeonFailed`; never for a quest just started.
fn settled_now(cx: &ContentCx, content: &QuestContent, settle: DungeonSettle) -> Option<u32> {
    cx.world.get::<Refreshing>(cx.player)?;
    let dungeon = DungeonId(u32::try_from(*content.params.first()?).ok()?);
    if (WorldReads::of(cx.world).cur_dungeon)(cx.world, cx.player) == Some(dungeon) {
        return None;
    }

    let book = cx.world.get::<QuestBook>(cx.player)?;
    (book.last_dungeon_settle.get(&dungeon) == Some(&settle)).then_some(1)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::QuestContentType;

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST, content};

    const TEMPLE: DungeonId = DungeonId(1001);

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    fn world(trigger: QuestTrigger) -> ContentEvent {
        ContentEvent::World(trigger)
    }

    fn settled(harness: &mut Harness, dungeon: DungeonId, settle: DungeonSettle) {
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.last_dungeon_settle.insert(dungeon, settle);
    }

    #[test]
    fn dungeon_contents_count_their_own_dungeon_and_event() {
        let harness = Harness::new();
        let enter = content(QuestContentType::EnterDungeon, &[1001, 20]);
        let finish = content(QuestContentType::FinishDungeon, &[1001, 0]);
        let fail = content(QuestContentType::FailDungeon, &[1001, 0]);
        let entered = |id| {
            world(QuestTrigger::EnterDungeon {
                dungeon_id: DungeonId(id),
            })
        };
        let finished = world(QuestTrigger::FinishDungeon { dungeon_id: TEMPLE });
        let failed = world(QuestTrigger::FailDungeon { dungeon_id: TEMPLE });

        let cx = cx(&harness);
        assert_eq!(
            enter_dungeon(&cx, &enter, &entered(1001)),
            Some(Step::Add(1))
        );
        assert_eq!(enter_dungeon(&cx, &enter, &entered(1003)), None);
        assert_eq!(enter_dungeon(&cx, &enter, &finished), None);
        assert_eq!(finish_dungeon(&cx, &finish, &finished), Some(Step::Add(1)));
        assert_eq!(finish_dungeon(&cx, &finish, &failed), None);
        assert_eq!(fail_dungeon(&cx, &fail, &failed), Some(Step::Add(1)));
        assert_eq!(fail_dungeon(&cx, &fail, &finished), None);
    }

    #[test]
    fn a_recorded_settle_counts_only_in_the_login_refresh_and_outside_the_dungeon() {
        let mut harness = Harness::new();
        settled(&mut harness, TEMPLE, DungeonSettle::Finished);
        let finish = content(QuestContentType::FinishDungeon, &[1001, 0]);
        let fail = content(QuestContentType::FailDungeon, &[1001, 0]);

        assert_eq!(finish_dungeon_now(&cx(&harness), &finish), None);
        harness.world.entity_mut(harness.player).insert(Refreshing);
        assert_eq!(finish_dungeon_now(&cx(&harness), &finish), Some(1));
        assert_eq!(fail_dungeon_now(&cx(&harness), &fail), None);
        harness.world.insert_resource(WorldReads {
            cur_dungeon: |_, _| Some(TEMPLE),
            ..WorldReads::default()
        });
        assert_eq!(finish_dungeon_now(&cx(&harness), &finish), None);
    }

    #[test]
    fn a_settle_is_recorded_and_the_login_refresh_clears_it() {
        let mut harness = Harness::new();

        crate::trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::FailDungeon { dungeon_id: TEMPLE },
        );
        crate::trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::FinishDungeon { dungeon_id: TEMPLE },
        );
        harness.settle();
        let recorded = harness.book().last_dungeon_settle.get(&TEMPLE).copied();
        harness.login();

        assert_eq!(recorded, Some(DungeonSettle::Finished));
        assert!(harness.book().last_dungeon_settle.is_empty());
    }
}
