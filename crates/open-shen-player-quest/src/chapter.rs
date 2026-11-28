//! Chapter states and `ChapterStateNotify`, official `setChapterStateByParentQuestId`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{ChapterRow, QuestTables};
use open_shen_types::{ChapterId, MainQuestId, QuestId};
use tracing::warn;

use crate::event::ChapterStateChanged;
use crate::notify::{audience, uid};
use crate::state::{Chapter, ChapterState, Notified, QuestBook};
use crate::tables;

/// A backward move is applied with a warn, as official does; a changed state is told again.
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
        warn!(
            "chapter {chapter} falls back from {:?} to {state:?}",
            entry.state
        );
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
    send_chapter(world, player, chapter);
    if changed {
        crate::tribal::chapter_changed(world, player, chapter, state);
    }
}

/// Official `findChapterConfigByParentQuestId`: the chapter the main row names.
pub(crate) fn chapter_of(quests: &QuestTables, main: MainQuestId) -> Option<&ChapterRow> {
    let chapter = quests.mains.get(main)?.chapter_id?;
    quests.chapters.get(chapter)
}

/// Official `isChapterBeginMainQuest`.
pub(crate) fn begun_by_main(quests: &QuestTables, main: MainQuestId) -> Option<ChapterId> {
    let chapter = chapter_of(quests, main)?;
    let begin = quests.subs.get(chapter.begin_quest_id)?;
    (begin.main == main).then_some(chapter.id)
}

/// Official `isChapterBeginQuest`.
pub(crate) fn begun_by_quest(
    quests: &QuestTables,
    main: MainQuestId,
    quest: QuestId,
) -> Option<ChapterId> {
    let chapter = chapter_of(quests, main)?;
    (chapter.begin_quest_id == quest).then_some(chapter.id)
}

/// Official `canStartParentQuest` on the chapter's level; the activity pre-open is not read.
pub(crate) fn can_start_parent(world: &World, player: Entity, main: MainQuestId) -> bool {
    let data = tables(world);
    let Some(chapter) = chapter_of(data.quest(), main) else {
        return true;
    };
    open_shen_player_core::basic::level(world, player) >= chapter.need_player_level
}

/// Official `tryNotifyAllBeginChapter`: every begun chapter the client has not heard yet.
pub(crate) fn notify_unsent(world: &mut World, player: Entity) {
    let unsent: Vec<ChapterId> = world
        .get::<QuestBook>(player)
        .map(|book| {
            book.chapters
                .values()
                .filter(|chapter| chapter.state == ChapterState::Begin)
                .map(|chapter| chapter.id)
                .collect()
        })
        .unwrap_or_default();
    for chapter in unsent {
        send_chapter(world, player, chapter);
    }
}

/// Official `Chapter::notifyChapter`: a chapter already told stays silent.
fn send_chapter(world: &mut World, player: Entity, chapter: ChapterId) {
    let Some(uid) = audience(world, player) else {
        return;
    };
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };
    let Some(entry) = book.chapters.get_mut(&chapter) else {
        return;
    };
    if entry.notified == Notified::Yes {
        return;
    }
    entry.notified = Notified::Yes;
    let state = entry.state;

    let notify = wire::ChapterStateNotify {
        chapter_id: chapter.0,
        chapter_state: wire::ChapterState(state.code() as i32),
        need_player_level: need_player_level(world, player, chapter, state),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `notifyChapter` names the level lock only while the chapter cannot begin.
fn need_player_level(
    world: &World,
    player: Entity,
    chapter: ChapterId,
    state: ChapterState,
) -> Option<wire::chapter_state_notify::NeedPlayerLevel> {
    if state != ChapterState::UnableToBegin {
        return None;
    }

    let need = tables(world)
        .quest()
        .chapters
        .get(chapter)?
        .need_player_level;
    let level = open_shen_player_core::basic::level(world, player);

    (need > level).then(|| wire::chapter_state_notify::NeedPlayerLevel {
        is_limit: true,
        config_need_player_level: need,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::Refreshing;
    use crate::testing::{CHAPTER, HIGH_CHAPTER, HIGH_LEVEL, Harness};

    #[test]
    fn a_chapter_moving_back_takes_the_new_state_and_is_told_again() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, CHAPTER, ChapterState::End);
        set_state(world, player, CHAPTER, ChapterState::Begin);

        assert_eq!(
            harness.book().chapter(CHAPTER).unwrap().state,
            ChapterState::Begin
        );
        let sent: Vec<wire::ChapterStateNotify> = crate::testing::of(&harness.sent());
        let states: Vec<i32> = sent.iter().map(|notify| notify.chapter_state.0).collect();
        assert_eq!(states, [3, 2]);
    }

    #[test]
    fn a_chapter_already_told_its_state_is_not_told_again() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, CHAPTER, ChapterState::Begin);
        set_state(world, player, CHAPTER, ChapterState::Begin);

        let notify: wire::ChapterStateNotify = harness.only_sent();
        assert_eq!(notify.chapter_id, CHAPTER.0);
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

    #[test]
    fn an_unsent_chapter_that_is_not_begun_stays_silent_at_login() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(Refreshing);
        set_state(&mut harness.world, player, CHAPTER, ChapterState::End);
        harness.world.entity_mut(player).remove::<Refreshing>();

        notify_unsent(&mut harness.world, player);

        assert!(harness.sent().is_empty());
    }

    #[test]
    fn an_under_level_chapter_names_the_level_it_needs() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, HIGH_CHAPTER, ChapterState::UnableToBegin);

        let notify: wire::ChapterStateNotify = harness.only_sent();
        let need = notify.need_player_level.expect("the level lock is named");
        assert!(need.is_limit);
        assert_eq!(need.config_need_player_level, HIGH_LEVEL);
        assert_eq!(notify.need_begin_time, None);
    }

    #[test]
    fn an_unable_to_begin_chapter_whose_level_is_met_names_no_level_lock() {
        let mut harness = Harness::new();
        harness.set_level(HIGH_LEVEL);
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, HIGH_CHAPTER, ChapterState::UnableToBegin);

        let notify: wire::ChapterStateNotify = harness.only_sent();
        assert_eq!(notify.need_player_level, None);
    }

    #[test]
    fn a_begun_chapter_names_no_requirement() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, HIGH_CHAPTER, ChapterState::Begin);

        let notify: wire::ChapterStateNotify = harness.only_sent();
        assert_eq!(notify.need_player_level, None);
    }
}
