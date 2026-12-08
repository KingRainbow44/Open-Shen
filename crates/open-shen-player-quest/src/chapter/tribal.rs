//! Tribal Chronicles chapter states, post-3.4: the rule is assumed.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::QuestTables;
use open_shen_types::ChapterId;

use crate::notify::{audience, uid};
use crate::state::{ChapterState, QuestBook};
use crate::tables;

/// An ended chapter is finished, a begun one unlocked.
///
/// No `NOT_OPEN` or `LOCK` rule is known.
fn tribal_state(state: ChapterState) -> Option<wire::TribalChapterState> {
    match state {
        ChapterState::Begin => Some(wire::TribalChapterState::TRIBAL_CHAPTER_UNLOCK),
        ChapterState::End => Some(wire::TribalChapterState::TRIBAL_CHAPTER_FINISH),
        ChapterState::Invalid | ChapterState::UnableToBegin => None,
    }
}

fn info(row: u32, state: wire::TribalChapterState) -> wire::TribalChapterInfo {
    wire::TribalChapterInfo {
        tribal_chapter_id: row,
        state,
        ..Default::default()
    }
}

/// Every row whose quest chapter has a tribal state.
fn infos(quests: &QuestTables, book: &QuestBook) -> Vec<wire::TribalChapterInfo> {
    quests
        .tribal_chapters
        .iter()
        .filter_map(|row| {
            let state = tribal_state(book.chapter(row.chapter_id)?.state)?;
            Some(info(row.id, state))
        })
        .collect()
}

/// The whole list, in the burst after the quest data.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };

    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    let notify = wire::TribalChapterDataNotify {
        chapter_list: infos(tables(world).quest(), book),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// A changed chapter's rows, each in its own update.
pub(crate) fn chapter_changed(
    world: &mut World,
    player: Entity,
    chapter: ChapterId,
    state: ChapterState,
) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    let Some(state) = tribal_state(state) else {
        return;
    };

    let data = tables(world);
    let rows = data.quest().tribal_chapters.iter();

    for row in rows.filter(|row| row.chapter_id == chapter) {
        let notify = wire::TribalChapterUpdateNotify {
            chapter: Some(info(row.id, state)),
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chapter::set_state;
    use crate::notify::Refreshing;
    use crate::testing::{CHAPTER, Harness, TRIBAL_CHAPTER, TRIBAL_ROW, of};

    fn finished() -> wire::TribalChapterInfo {
        wire::TribalChapterInfo {
            tribal_chapter_id: TRIBAL_ROW,
            state: wire::TribalChapterState::TRIBAL_CHAPTER_FINISH,
            ..Default::default()
        }
    }

    #[test]
    fn a_begun_chapter_is_unlocked_and_an_ended_one_finished() {
        use wire::TribalChapterState as Tribal;

        assert_eq!(tribal_state(ChapterState::Invalid), None);
        assert_eq!(tribal_state(ChapterState::UnableToBegin), None);
        assert_eq!(
            tribal_state(ChapterState::Begin),
            Some(Tribal::TRIBAL_CHAPTER_UNLOCK)
        );
        assert_eq!(
            tribal_state(ChapterState::End),
            Some(Tribal::TRIBAL_CHAPTER_FINISH)
        );
    }

    #[test]
    fn a_changed_chapter_sends_its_tribal_row() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, TRIBAL_CHAPTER, ChapterState::Begin);
        set_state(world, player, TRIBAL_CHAPTER, ChapterState::End);

        let sent: Vec<wire::TribalChapterUpdateNotify> = of(&harness.sent());
        let states: Vec<_> = sent
            .iter()
            .map(|notify| {
                let info = notify.chapter.as_ref().unwrap();
                (info.tribal_chapter_id, info.state)
            })
            .collect();
        assert_eq!(
            states,
            [
                (TRIBAL_ROW, wire::TribalChapterState::TRIBAL_CHAPTER_UNLOCK),
                (TRIBAL_ROW, wire::TribalChapterState::TRIBAL_CHAPTER_FINISH),
            ]
        );
    }

    #[test]
    fn a_chapter_with_no_tribal_row_sends_no_update() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, CHAPTER, ChapterState::Begin);

        let sent: Vec<wire::TribalChapterUpdateNotify> = of(&harness.sent());
        assert!(sent.is_empty());
    }

    #[test]
    fn the_login_list_carries_the_rows_with_a_known_state() {
        let mut harness = Harness::new();
        let player = harness.player;
        notify_all(&mut harness.world, player);
        let empty: wire::TribalChapterDataNotify = harness.only_sent();
        assert!(empty.chapter_list.is_empty());

        harness.world.entity_mut(player).insert(Refreshing);
        set_state(
            &mut harness.world,
            player,
            TRIBAL_CHAPTER,
            ChapterState::End,
        );
        harness.world.entity_mut(player).remove::<Refreshing>();
        assert!(harness.sent().is_empty());

        notify_all(&mut harness.world, player);
        let list: wire::TribalChapterDataNotify = harness.only_sent();
        assert_eq!(list.chapter_list, [finished()]);
    }
}
