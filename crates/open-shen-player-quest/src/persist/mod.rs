//! The `player-quest/quests` save part.

pub(crate) mod tasks;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::QuestTables;
use open_shen_types::{ChapterId, DungeonId, MainQuestId, QuestId};
use tracing::warn;

use crate::ops::QuestOps;
use crate::proto::{
    ChapterBin, InferenceWordBin, ParentQuestBin, QuestCheckRecordBin, QuestCompBin, SubQuestBin,
};
use crate::state::{
    Chapter, ChapterState, CheckRecord, DungeonSettle, Notified, ParentQuest, ParentQuestState,
    QUEST_VAR_COUNT, QuestBook, QuestState, SubQuest, WordState,
};
use crate::{random, tables};

pub const QUEST_BOOK: PersistEntry = PersistEntry {
    tag: "player-quest/quests",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<QuestBook>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let book = cx.root().get::<QuestBook>().cloned().unwrap_or_default();
    to_bin(&book).encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let bin = QuestCompBin::decode(bytes)?;
    let data = tables(world);
    let book = from_bin(bin, data.quest())?;
    world.entity_mut(root).insert((book, QuestOps::default()));
    crate::occupancy::hold_unfinished(world, root);

    Ok(())
}

pub(crate) fn to_bin(book: &QuestBook) -> QuestCompBin {
    QuestCompBin {
        quests: book
            .quests
            .values()
            .filter(|quest| !random::is_random_quest(quest.id))
            .map(quest_to_bin)
            .collect(),
        parents: book
            .parents
            .values()
            .filter(|parent| !random::is_random_parent(parent.id))
            .map(parent_to_bin)
            .collect(),
        chapters: book
            .chapters
            .values()
            .map(|chapter| ChapterBin {
                chapter_id: chapter.id.0,
                state: chapter.state.code(),
                notified: chapter.notified == Notified::Yes,
                ..Default::default()
            })
            .collect(),
        global_vars: book
            .global_vars
            .iter()
            .map(|(&key, &value)| (key, value))
            .collect(),
        last_dungeon_settle: last_dungeon_settle(book),
        pre_open_chapters: book
            .pre_open_chapters
            .iter()
            .map(|chapter| chapter.0)
            .collect(),
        focus_main_id: book.focus.map_or(0, |main| main.0),
        ..Default::default()
    }
}

/// Saving it as failed has the same effect.
fn last_dungeon_settle(book: &QuestBook) -> BTreeMap<u32, u32> {
    let mut saved: BTreeMap<u32, u32> = book
        .last_dungeon_settle
        .iter()
        .map(|(dungeon, settle)| (dungeon.0, settle.code()))
        .collect();
    if let Some(dungeon) = book.unsettled_dungeon {
        saved.insert(dungeon.0, DungeonSettle::Failed.code());
    }

    saved
}

fn quest_to_bin(quest: &SubQuest) -> SubQuestBin {
    SubQuestBin {
        quest_id: quest.id.0,
        state: quest.state.code(),
        finish_progress: quest.finish_progress.clone(),
        fail_progress: quest.fail_progress.clone(),
        accept_time_secs: quest.accept_time_secs,
        start_time_secs: quest.start_time_secs,
        start_game_minutes: quest.start_game_minutes,
        ..Default::default()
    }
}

fn parent_to_bin(parent: &ParentQuest) -> ParentQuestBin {
    ParentQuestBin {
        main_id: parent.id.0,
        state: parent.state.code(),
        children: parent
            .children
            .iter()
            .map(|(id, state)| (id.0, state.code()))
            .collect(),
        quest_vars: parent.quest_vars.to_vec(),
        quest_var_seq: parent.quest_var_seq,
        time_vars_secs: parent
            .time_vars
            .iter()
            .map(|(&key, &secs)| (key, secs))
            .collect(),
        reward_index: parent.reward_index,
        total_finish_count: parent.total_finish_count,
        today_finish_count: parent.today_finish_count,
        last_finish_time_secs: parent.last_finish_time_secs,
        accept_time_secs: parent.accept_time_secs,
        inference_words: parent
            .inference_words
            .iter()
            .map(|(&word_id, word)| InferenceWordBin {
                word_id,
                unlocked_by: word.unlocked_by.unwrap_or(0),
                interpreted: word.interpreted.is_yes(),
                associated: word.associated.is_yes(),
                submitted: word.submitted.is_yes(),
                associated_with: word.associated_with.unwrap_or(0),
                ..Default::default()
            })
            .collect(),
        inference_conclusions: parent.inference_conclusions.iter().copied().collect(),
        check_records: parent.check_records.iter().map(check_to_bin).collect(),
        ..Default::default()
    }
}

fn check_to_bin((&check_id, record): (&u32, &CheckRecord)) -> QuestCheckRecordBin {
    QuestCheckRecordBin {
        check_id,
        is_success: record.is_success,
        dice_point: record.dice_point,
        total_point: record.total_point,
        bonus_ids: record.bonus_ids.clone(),
        ..Default::default()
    }
}

fn check_from_bin(saved: QuestCheckRecordBin) -> (u32, CheckRecord) {
    let record = CheckRecord {
        is_success: saved.is_success,
        dice_point: saved.dice_point,
        total_point: saved.total_point,
        bonus_ids: saved.bonus_ids,
    };
    (saved.check_id, record)
}

/// A quest whose row vanished is dropped.
///
/// Progress follows the row's content count.
pub(crate) fn from_bin(bin: QuestCompBin, quests: &QuestTables) -> Result<QuestBook, PartError> {
    let mut book = QuestBook::default();
    for saved in bin.quests {
        let id = QuestId(saved.quest_id);
        let state = QuestState::from_code(saved.state).ok_or(PartError::Invalid("quest state"))?;
        let Some(row) = quests.subs.get(id) else {
            warn!("saved quest {id} has no row in this pack, dropped");
            continue;
        };

        let quest = SubQuest {
            id,
            main: row.main,
            state,
            finish_progress: fit(id, saved.finish_progress, row.finish_cond.len()),
            fail_progress: fit(id, saved.fail_progress, row.fail_cond.len()),
            accept_time_secs: saved.accept_time_secs,
            start_time_secs: saved.start_time_secs,
            start_game_minutes: saved.start_game_minutes,
            mp_block: row.is_mp_block,
            client_mp_ban: row.ban_type.is_some(),
        };

        book.quests.insert(id, quest);
    }

    for saved in bin.parents {
        let parent = parent_from_bin(saved)?;
        book.parents.insert(parent.id, parent);
    }

    for saved in bin.chapters {
        let state =
            ChapterState::from_code(saved.state).ok_or(PartError::Invalid("chapter state"))?;
        let id = ChapterId(saved.chapter_id);
        let notified = if saved.notified {
            Notified::Yes
        } else {
            Notified::No
        };

        book.chapters.insert(id, Chapter { id, state, notified });
    }

    book.global_vars = bin.global_vars.into_iter().collect();
    book.pre_open_chapters = bin.pre_open_chapters.into_iter().map(ChapterId).collect();
    book.focus = (bin.focus_main_id != 0).then_some(MainQuestId(bin.focus_main_id));
    for (dungeon, code) in bin.last_dungeon_settle {
        let settle = DungeonSettle::from_code(code).ok_or(PartError::Invalid("dungeon settle"))?;
        book.last_dungeon_settle.insert(DungeonId(dungeon), settle);
    }

    Ok(book)
}

fn parent_from_bin(saved: ParentQuestBin) -> Result<ParentQuest, PartError> {
    let state =
        ParentQuestState::from_code(saved.state).ok_or(PartError::Invalid("parent quest state"))?;
    let mut children = BTreeMap::new();
    for (id, code) in saved.children {
        let child = QuestState::from_code(code).ok_or(PartError::Invalid("child quest state"))?;
        children.insert(QuestId(id), child);
    }

    let mut quest_vars = [0; QUEST_VAR_COUNT];
    for (slot, value) in quest_vars.iter_mut().zip(saved.quest_vars) {
        *slot = value;
    }

    let inference_words = saved
        .inference_words
        .into_iter()
        .map(|word| {
            let state = WordState {
                unlocked_by: (word.unlocked_by != 0).then_some(word.unlocked_by),
                interpreted: word.interpreted.into(),
                associated: word.associated.into(),
                associated_with: (word.associated_with != 0).then_some(word.associated_with),
                submitted: word.submitted.into(),
            };
            (word.word_id, state)
        })
        .collect();

    Ok(ParentQuest {
        id: MainQuestId(saved.main_id),
        state,
        children,
        quest_vars,
        quest_var_seq: saved.quest_var_seq,
        reward_index: saved.reward_index,
        total_finish_count: saved.total_finish_count,
        today_finish_count: saved.today_finish_count,
        last_finish_time_secs: saved.last_finish_time_secs,
        accept_time_secs: saved.accept_time_secs,
        time_vars: saved.time_vars_secs.into_iter().collect(),
        inference_words,
        inference_conclusions: saved.inference_conclusions.into_iter().collect(),
        lock_team: false,
        check_records: saved
            .check_records
            .into_iter()
            .map(check_from_bin)
            .collect(),
    })
}

/// Pads or cuts saved counters to the row's content count.
///
/// A pack update can change it.
fn fit(quest: QuestId, mut progress: Vec<u32>, len: usize) -> Vec<u32> {
    if progress.len() != len {
        warn!(
            "quest {quest}: {} saved counters for {len} contents",
            progress.len()
        );
        progress.resize(len, 0);
    }
    progress
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestBanGroup, SubQuestRow, Table};

    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::Done;
    use crate::testing::{
        CHAPTER, DUNGEON_QUEST, HIGH_CHAPTER, Harness, MAIN, NEXT, QUEST, ROWLESS_REWIND,
        ROWLESS_STEP, test_tables,
    };
    use crate::trigger::{QuestTrigger, trigger};

    fn sample() -> QuestBook {
        let mut book = QuestBook::default();
        book.quests.insert(
            NEXT,
            SubQuest {
                id: NEXT,
                main: MAIN,
                state: QuestState::Unfinished,
                finish_progress: vec![1],
                fail_progress: Vec::new(),
                accept_time_secs: 1_795_003_200,
                start_time_secs: 1_795_003_201,
                start_game_minutes: 480,
                mp_block: false,
                client_mp_ban: false,
            },
        );
        let mut parent = ParentQuest::new(MAIN);
        parent.children = BTreeMap::from([(QUEST, QuestState::Finished)]);
        parent.quest_vars[..5].copy_from_slice(&[1, -2, 0, 0, 3]);
        parent.quest_var_seq = 4;
        let words = [
            (7, None, [Done::Yes, Done::No, Done::No], None),
            (8, Some(7), [Done::No, Done::Yes, Done::No], Some(7)),
            (10, Some(8), [Done::No, Done::No, Done::Yes], None),
        ];
        for (word, unlocked_by, [interpreted, associated, submitted], associated_with) in words {
            let state = WordState {
                unlocked_by,
                interpreted,
                associated,
                associated_with,
                submitted,
            };
            parent.inference_words.insert(word, state);
        }

        parent.inference_conclusions.insert(9);
        parent.total_finish_count = 2;
        parent.today_finish_count = 1;
        parent.last_finish_time_secs = 1_795_000_000;
        parent.accept_time_secs = 1_794_000_000;
        parent.time_vars = BTreeMap::from([(0, 1_795_003_100), (9, 1_795_003_150)]);
        let record = CheckRecord {
            is_success: true,
            dice_point: 13,
            total_point: 18,
            bonus_ids: vec![100501],
        };

        parent.check_records.insert(1005, record);
        book.parents.insert(MAIN, parent);
        book.chapters.insert(
            CHAPTER,
            Chapter {
                id: CHAPTER,
                state: ChapterState::Begin,
                notified: Notified::Yes,
            },
        );
        book.global_vars.insert(9002, -7);
        book.pre_open_chapters.insert(HIGH_CHAPTER);
        book.focus = Some(MAIN);
        book.last_dungeon_settle
            .insert(DungeonId(1001), DungeonSettle::Finished);
        book.last_dungeon_settle
            .insert(DungeonId(1003), DungeonSettle::Failed);

        book
    }

    #[test]
    fn a_dungeon_left_unsettled_is_saved_as_failed_and_fails_its_quest_at_login() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: DUNGEON_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });

        let entered = QuestTrigger::EnterDungeon { dungeon_id: DungeonId(1002) };
        trigger(&mut harness.world, harness.player, entered);
        harness.settle();

        let bin = to_bin(harness.book());
        let book = from_bin(bin, &test_tables()).unwrap();
        harness.world.entity_mut(harness.player).insert(book);
        harness.login();

        let failed = state(&harness.world, harness.player, DUNGEON_QUEST);
        assert_eq!(failed, QuestState::Failed);
        assert!(harness.book().last_dungeon_settle.is_empty());
    }

    /// Forces `quest`, counts it to 1 of 2, then saves, loads and logs in again.
    fn force_count_and_relog(quest: QuestId) -> Harness {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept { quest, source: AcceptSource::Gm, gate: Gate::Skip });
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.quests.get_mut(&quest).unwrap().finish_progress = vec![1];

        let book = from_bin(to_bin(harness.book()), &test_tables()).unwrap();
        harness.world.entity_mut(player).insert(book);
        harness.login();

        harness
    }

    #[test]
    fn a_forced_step_with_no_accept_row_keeps_its_progress_through_a_relog() {
        let harness = force_count_and_relog(ROWLESS_STEP);

        let quest = harness.book().quest(ROWLESS_STEP).unwrap();
        assert_eq!(
            (quest.state, &quest.finish_progress[..]),
            (QuestState::Unfinished, &[1][..])
        );
    }

    /// A login rollback accepts a running step past its conds, even with no row to ask.
    #[test]
    fn a_forced_rewind_step_with_no_accept_row_starts_over_at_the_next_login() {
        let harness = force_count_and_relog(ROWLESS_REWIND);

        let step = harness.book().quest(ROWLESS_REWIND).unwrap();
        assert_eq!(step.state, QuestState::Unfinished);
    }

    #[test]
    fn quest_book_round_trips_through_its_save_bin() {
        let book = sample();
        let mut bytes = Vec::new();
        to_bin(&book).encode(&mut bytes);

        let decoded = from_bin(QuestCompBin::decode(&bytes).unwrap(), &test_tables()).unwrap();

        assert_eq!(decoded, book);
    }

    #[test]
    fn a_saved_quest_whose_row_vanished_is_dropped_on_load() {
        let mut bin = to_bin(&sample());
        bin.quests.push(SubQuestBin {
            quest_id: 4_242_424,
            state: QuestState::Unfinished.code(),
            ..Default::default()
        });

        let book = from_bin(bin, &test_tables()).unwrap();

        assert!(book.quest(QuestId(4_242_424)).is_none());
        assert!(book.quest(NEXT).is_some());
    }

    #[test]
    fn a_loaded_quest_carries_its_rows_mp_block_flag() {
        let row = SubQuestRow {
            id: NEXT,
            main: MAIN,
            is_mp_block: true,
            ..SubQuestRow::default()
        };

        let subs = Table::from_rows("subs", vec![row]).unwrap();
        let tables = QuestTables::new(Table::default(), subs, Table::default(), Table::default());

        let book = from_bin(to_bin(&sample()), &tables).unwrap();

        assert!(book.quest(NEXT).unwrap().mp_block);
    }

    #[test]
    fn a_loaded_quest_carries_whether_its_row_has_a_ban_group() {
        let row = SubQuestRow {
            id: NEXT,
            main: MAIN,
            ban_type: Some(QuestBanGroup::TransportMap),
            ..SubQuestRow::default()
        };

        let subs = Table::from_rows("subs", vec![row]).unwrap();
        let tables = QuestTables::new(Table::default(), subs, Table::default(), Table::default());

        let banned = from_bin(to_bin(&sample()), &tables).unwrap();
        let plain = from_bin(to_bin(&sample()), &test_tables()).unwrap();

        assert!(banned.quest(NEXT).unwrap().client_mp_ban);
        assert!(!plain.quest(NEXT).unwrap().client_mp_ban);
    }

    #[test]
    fn short_progress_vectors_are_padded_on_load() {
        let mut bin = to_bin(&sample());
        bin.quests[0].finish_progress.clear();
        bin.quests[0].fail_progress = vec![0, 5, 5];

        let book = from_bin(bin, &test_tables()).unwrap();

        let quest = book.quest(NEXT).unwrap();
        assert_eq!(quest.finish_progress, [0]);
        assert!(quest.fail_progress.is_empty());
    }

    #[test]
    fn a_state_outside_the_enum_fails_the_part() {
        let mut bin = to_bin(&sample());
        bin.quests[0].state = 9;

        assert!(matches!(
            from_bin(bin, &test_tables()),
            Err(PartError::Invalid(_))
        ));
    }

    #[test]
    fn a_first_login_loads_an_empty_book() {
        let book = from_bin(QuestCompBin::default(), &test_tables()).unwrap();

        assert_eq!(book, QuestBook::default());
    }
}
