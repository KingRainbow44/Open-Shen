//! Chapter states and `ChapterStateNotify`, official `setChapterStateByParentQuestId`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_types::{ChapterId, MainQuestId};

use crate::event::ChapterStateChanged;
use crate::notify::uid;
use crate::state::{Chapter, ChapterState, Notified, QuestBook};
use crate::tables;

/// Set on the player while the `Login` refresh runs, whose packets the login drops.
#[derive(Component, Debug)]
pub(crate) struct Refreshing;

/// Forward only; the client hears now, or at the login burst when this runs inside `Login`.
pub(crate) fn set_state(
    world: &mut World,
    player: Entity,
    chapter: ChapterId,
    state: ChapterState,
) {
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };
    let entry = book.chapters.entry(chapter).or_insert(Chapter {
        id: chapter,
        state: ChapterState::Invalid,
        notified: Notified::No,
    });
    if entry.state > state {
        return;
    }
    let changed = entry.state != state;
    if changed {
        entry.notified = Notified::No;
    }
    entry.state = state;

    if changed && let Some(uid) = uid(world, player) {
        let changed = ChapterStateChanged {
            uid,
            chapter_id: chapter,
            state,
        };
        emit(world, changed);
    }
    if world.get::<Refreshing>(player).is_none() {
        send_chapter(world, player, chapter, state);
    }
}

/// Official `canStartParentQuest` on the chapter's level gate; the begin time is not read.
pub(crate) fn begin_state(
    world: &World,
    player: Entity,
    main: MainQuestId,
) -> Option<(ChapterId, ChapterState)> {
    let data = tables(world);
    let chapter = data.quest().chapter_begun_by(main)?;
    let need = data.quest().chapters.get(chapter)?.need_player_level;
    let level = open_shen_player_core::basic::level(world, player);
    let state = if level >= need {
        ChapterState::Begin
    } else {
        ChapterState::UnableToBegin
    };
    Some((chapter, state))
}

/// Official `tryNotifyAllBeginChapter`: every chapter the client has not heard yet.
pub(crate) fn notify_unsent(world: &mut World, player: Entity) {
    let unsent: Vec<Chapter> = world
        .get::<QuestBook>(player)
        .map(|book| {
            book.chapters
                .values()
                .filter(|chapter| chapter.notified == Notified::No)
                .copied()
                .collect()
        })
        .unwrap_or_default();
    for chapter in unsent {
        send_chapter(world, player, chapter.id, chapter.state);
    }
}

fn send_chapter(world: &mut World, player: Entity, chapter: ChapterId, state: ChapterState) {
    let Some(uid) = uid(world, player) else {
        return;
    };
    let notify = wire::ChapterStateNotify {
        chapter_id: chapter.0,
        chapter_state: wire::ChapterState(state.code() as i32),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
    if let Some(mut book) = world.get_mut::<QuestBook>(player)
        && let Some(entry) = book.chapters.get_mut(&chapter)
    {
        entry.notified = Notified::Yes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{CHAPTER, Harness};

    #[test]
    fn a_chapter_never_moves_back() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, CHAPTER, ChapterState::End);
        set_state(world, player, CHAPTER, ChapterState::Begin);

        assert_eq!(
            harness.book().chapter(CHAPTER).unwrap().state,
            ChapterState::End
        );
        let notify: wire::ChapterStateNotify = harness.only_sent();
        assert_eq!(notify.chapter_state, wire::ChapterState(3));
    }

    #[test]
    fn begin_chapter_notifies_are_sent_once_at_login() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(Refreshing);
        set_state(&mut harness.world, player, CHAPTER, ChapterState::Begin);
        harness.world.entity_mut(player).remove::<Refreshing>();
        assert!(harness.sent().is_empty());

        notify_unsent(&mut harness.world, player);
        let notify: wire::ChapterStateNotify = harness.only_sent();
        assert_eq!(notify.chapter_id, CHAPTER.0);
        notify_unsent(&mut harness.world, player);
        assert!(harness.sent().is_empty());
    }
}
