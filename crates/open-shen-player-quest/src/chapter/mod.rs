//! Chapter states and `ChapterStateNotify`.

pub(crate) mod tribal;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{ChapterRow, QuestShowType, QuestTables};
use open_shen_types::{ChapterId, MainQuestId, QuestId};
use tracing::warn;

use crate::event::ChapterStateChanged;
use crate::notify::{audience, uid};
use crate::reads::WorldReads;
use crate::state::{Chapter, ChapterState, Notified, QuestBook};
use crate::tables;

/// A backward move is applied with a warn.
///
/// A changed state is told again.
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
        let changed = ChapterStateChanged { uid, chapter_id: chapter, state };
        emit(world, changed);
    }

    send_chapter(world, player, chapter);

    if changed {
        crate::chapter::tribal::chapter_changed(world, player, chapter, state);
    }
}

/// The chapter the main row names.
pub(crate) fn chapter_of(quests: &QuestTables, main: MainQuestId) -> Option<&ChapterRow> {
    let chapter = quests.mains.get(main)?.chapter_id?;
    quests.chapters.get(chapter)
}

/// The chapter that `main` begins, if any.
pub(crate) fn begun_by_main(quests: &QuestTables, main: MainQuestId) -> Option<ChapterId> {
    let chapter = chapter_of(quests, main)?;
    let begin = quests.subs.get(chapter.begin_quest_id)?;

    (begin.main == main).then_some(chapter.id)
}

/// The chapter that `quest` begins, if any.
pub(crate) fn begun_by_quest(
    quests: &QuestTables,
    main: MainQuestId,
    quest: QuestId,
) -> Option<ChapterId> {
    let chapter = chapter_of(quests, main)?;
    (chapter.begin_quest_id == quest).then_some(chapter.id)
}

/// Whether the chapter's level lets the parent quest start.
pub(crate) fn can_start_parent(world: &World, player: Entity, main: MainQuestId) -> bool {
    let data = tables(world);
    let Some(chapter) = chapter_of(data.quest(), main) else {
        return true;
    };

    open_shen_player_core::basic::level(world, player) >= need_level(world, player, chapter)
}

/// Accepted into while pre-open, or its activity is open.
pub(crate) fn is_pre_open(world: &World, player: Entity, chapter: &ChapterRow) -> bool {
    let book = world.get::<QuestBook>(player);
    if book.is_some_and(|book| book.pre_open_chapters.contains(&chapter.id)) {
        return true;
    }

    let activity_open = WorldReads::of(world).activity_open;

    chapter.activity_id != 0 && activity_open(world, player, chapter.activity_id)
}

/// The level that counts: `in_activity_need_player_level` while pre-open.
pub(crate) fn need_level(world: &World, player: Entity, chapter: &ChapterRow) -> u32 {
    if is_pre_open(world, player, chapter) {
        chapter.in_activity_need_player_level
    } else {
        chapter.need_player_level
    }
}

/// A pre-open chapter stays so once accepted into.
pub(crate) fn record_pre_open(world: &mut World, player: Entity, main: MainQuestId) {
    let data = tables(world);
    let Some(chapter) = chapter_of(data.quest(), main) else {
        return;
    };

    if !is_pre_open(world, player, chapter) {
        return;
    }

    if let Some(mut book) = world.get_mut::<QuestBook>(player) {
        book.pre_open_chapters.insert(chapter.id);
    }
}

/// Every begun chapter the client has not heard yet.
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

/// A chapter already told stays silent, and so does one the player never sees.
fn send_chapter(world: &mut World, player: Entity, chapter: ChapterId) {
    if is_hidden(tables(world).quest(), chapter) {
        return;
    }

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

/// Is all of `chapter` one hidden main? The client would show its banner anyway.
fn is_hidden(quests: &QuestTables, chapter: ChapterId) -> bool {
    let Some(row) = quests.chapters.get(chapter) else {
        return false;
    };

    // The prologue's chapter begins and ends hidden too, but in two mains with the story between.
    let main_of = |quest| quests.subs.get(quest).map(|step| step.main);
    let first = main_of(row.begin_quest_id);

    first == main_of(row.end_quest_id)
        && first
            .and_then(|main| quests.mains.get(main))
            .is_some_and(|main| main.show_type == QuestShowType::Hidden)
}

/// The level lock is named only while the chapter cannot begin.
fn need_player_level(
    world: &World,
    player: Entity,
    chapter: ChapterId,
    state: ChapterState,
) -> Option<wire::chapter_state_notify::NeedPlayerLevel> {
    if state != ChapterState::UnableToBegin {
        return None;
    }

    let data = tables(world);
    let row = data.quest().chapters.get(chapter)?;
    let need = need_level(world, player, row);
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
    use crate::gate::Gate;
    use crate::notify::Refreshing;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        CHAPTER, HIDDEN_CHAPTER, HIDDEN_ENDS_CHAPTER, HIGH_CHAPTER, HIGH_LEVEL, HIGH_MAIN,
        HIGH_QUEST, Harness, IN_ACTIVITY_LEVEL,
    };

    fn accept_high(harness: &mut Harness) {
        harness.push(QuestOp::Accept {
            quest: HIGH_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
    }

    fn high_state(harness: &Harness) -> QuestState {
        harness.book().quest(HIGH_QUEST).unwrap().state
    }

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
    fn a_hidden_chapter_keeps_its_state_and_is_never_told() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, HIDDEN_CHAPTER, ChapterState::Begin);
        notify_unsent(world, player);

        assert!(harness.sent().is_empty());
        let state = harness.book().chapter(HIDDEN_CHAPTER).unwrap().state;
        assert_eq!(state, ChapterState::Begin);
    }

    #[test]
    fn a_chapter_hidden_only_at_its_ends_is_told() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, HIDDEN_ENDS_CHAPTER, ChapterState::Begin);

        let notify: wire::ChapterStateNotify = harness.only_sent();
        assert_eq!(notify.chapter_id, HIDDEN_ENDS_CHAPTER.0);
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

    #[test]
    fn an_open_activity_starts_its_chapter_at_the_in_activity_level() {
        let mut harness = Harness::new();
        harness.set_level(IN_ACTIVITY_LEVEL);
        harness.open_high_activity();

        accept_high(&mut harness);

        assert_eq!(high_state(&harness), QuestState::Unfinished);
    }

    #[test]
    fn a_gm_accept_past_the_gate_starts_under_its_chapters_level_and_marks_no_lock() {
        let mut harness = Harness::new();

        harness.push(QuestOp::Accept {
            quest: HIGH_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        assert_eq!(high_state(&harness), QuestState::Unfinished);
        let sent: Vec<wire::ChapterStateNotify> = crate::testing::of(&harness.sent());
        assert!(sent.iter().all(|notify| notify.need_player_level.is_none()));
    }

    #[test]
    fn a_gm_accept_honouring_the_gate_waits_for_its_chapters_level() {
        let mut harness = Harness::new();

        accept_high(&mut harness);

        assert_eq!(high_state(&harness), QuestState::Unstarted);
    }

    #[test]
    fn a_closed_activity_leaves_its_chapter_at_the_need_level() {
        let mut harness = Harness::new();
        harness.set_level(IN_ACTIVITY_LEVEL);

        accept_high(&mut harness);

        assert_eq!(high_state(&harness), QuestState::Unstarted);
    }

    #[test]
    fn a_pre_open_chapter_under_its_in_activity_level_names_that_level() {
        let mut harness = Harness::new();
        harness.open_high_activity();
        let (world, player) = (&mut harness.world, harness.player);

        set_state(world, player, HIGH_CHAPTER, ChapterState::UnableToBegin);

        let notify: wire::ChapterStateNotify = harness.only_sent();
        let need = notify.need_player_level.expect("the level lock is named");
        assert_eq!(need.config_need_player_level, IN_ACTIVITY_LEVEL);
    }

    #[test]
    fn a_chapter_accepted_into_while_pre_open_stays_so_after_its_activity_closes() {
        let mut harness = Harness::new();
        harness.open_high_activity();
        accept_high(&mut harness);
        assert_eq!(high_state(&harness), QuestState::Unstarted);

        harness.world.insert_resource(WorldReads::default());
        harness.set_level(IN_ACTIVITY_LEVEL);

        assert!(harness.book().pre_open_chapters.contains(&HIGH_CHAPTER));
        assert!(can_start_parent(&harness.world, harness.player, HIGH_MAIN));
    }

    #[test]
    fn a_chapter_accepted_into_while_closed_is_not_recorded() {
        let mut harness = Harness::new();

        accept_high(&mut harness);

        assert!(harness.book().pre_open_chapters.is_empty());
    }
}
