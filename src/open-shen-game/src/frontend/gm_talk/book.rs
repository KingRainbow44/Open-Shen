//! The `quest_book` and `quest_main` replies: every main the pack knows, and one main in full.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::World;
use open_shen_player_quest::gate::report::describe;
use open_shen_player_quest::random::{is_random_parent, is_random_quest};
use open_shen_player_quest::state::{
    ChapterState, ParentQuestState, QuestBook, QuestState, SubQuest,
};
use open_shen_player_quest::{QuestScripts, Startability};
use open_shen_resources::{
    AcceptData, ChapterRow, Lang, LogicType, NameKind, OverlaySource, QuestCond, QuestCondType,
    QuestContent, QuestContentType, QuestExec, QuestExecType, QuestShowType, ResourcePack,
    SubQuestRow,
};
use open_shen_types::{MainQuestId, QuestId};
use serde::Serialize;

use super::{
    GlobalVar, QuestSnapshot, localized, main_row, main_type, parent_state, quest_state, type_name,
};

#[derive(Debug, Serialize)]
pub(super) struct QuestBookList {
    mains: Vec<BookMain>,
    chapters: Vec<BookChapter>,
    cities: Vec<BookCity>,
    global_vars: Vec<GlobalVar>,
}

#[derive(Debug, Serialize)]
struct BookMain {
    id: u32,
    title: String,
    title_hash: u32,
    desc_hash: u32,
    #[serde(rename = "type")]
    kind: &'static str,
    hidden: bool,
    chapter: u32,
    series: u32,
    state: &'static str,
    step: u32,
    steps: usize,
    startable: bool,
    blocked: Vec<String>,
}

#[derive(Debug, Serialize)]
struct BookChapter {
    id: u32,
    city: u32,
    num_hash: u32,
    title_hash: u32,
    order: u32,
    icon: String,
    act_icon: String,
    begin: u32,
    end: u32,
    level: u32,
    state: &'static str,
}

#[derive(Debug, Serialize)]
struct BookCity {
    id: u32,
    name_hash: u32,
}

#[derive(Debug, Serialize)]
pub(super) struct MainDetail {
    id: u32,
    state: &'static str,
    vars: Vec<i32>,
    finish_exec: Vec<ExecEntry>,
    fail_exec: Vec<ExecEntry>,
    cancel_exec: Vec<ExecEntry>,
    steps: Vec<StepDetail>,
}

#[derive(Debug, Serialize)]
struct StepDetail {
    id: u32,
    order: u32,
    desc_hash: u32,
    step_hash: u32,
    state: &'static str,
    hidden: bool,
    rewind: bool,
    mp_block: bool,
    finish_parent: bool,
    fail_parent: bool,
    accept: Option<AcceptEntry>,
    finish: StepConds,
    fail: StepConds,
    finish_exec: Vec<ExecEntry>,
    fail_exec: Vec<ExecEntry>,
}

#[derive(Debug, Serialize)]
struct AcceptEntry {
    source: &'static str,
    comb: &'static str,
    conds: Vec<AcceptCond>,
    begin_exec: Vec<ExecEntry>,
}

#[derive(Debug, Serialize)]
struct AcceptCond {
    #[serde(rename = "type")]
    kind: String,
    params: Vec<i64>,
    param_str: Box<str>,
}

#[derive(Debug, Serialize)]
struct StepConds {
    comb: &'static str,
    conds: Vec<StepCond>,
}

#[derive(Debug, Serialize)]
struct StepCond {
    #[serde(rename = "type")]
    kind: String,
    params: Vec<i64>,
    param_str: Box<str>,
    progress: u32,
    count: u32,
}

#[derive(Debug, Serialize)]
struct ExecEntry {
    #[serde(rename = "type")]
    kind: String,
    params: Vec<Box<str>>,
}

/// The main's own server execs from its share config, read off the world.
#[derive(Default)]
pub(super) struct EndExecs {
    finish: Vec<QuestExec>,
    fail: Vec<QuestExec>,
    cancel: Vec<QuestExec>,
}

/// One player's book over the pack, the live steps grouped by main.
pub(super) struct BookReader<'a> {
    data: &'a ResourcePack,
    book: &'a QuestBook,
    random_rows: &'a BTreeMap<QuestId, SubQuestRow>,
    live: BTreeMap<MainQuestId, Vec<&'a SubQuest>>,
}

impl EndExecs {
    pub(super) fn of(world: &World, main: MainQuestId) -> Self {
        let Some(scripts) = world.get_resource::<QuestScripts>() else {
            return Self::default();
        };

        let execs = |end| scripts.end_execs(main, end).to_vec();

        Self {
            finish: execs(ParentQuestState::Finished),
            fail: execs(ParentQuestState::Failed),
            cancel: execs(ParentQuestState::Canceled),
        }
    }
}

/// Every main in the pack and each random one the player holds, then chapters and cities.
pub(super) fn quest_book(
    data: &ResourcePack,
    lang: Lang,
    startability: impl Fn(MainQuestId) -> Startability,
    snapshot: &QuestSnapshot,
) -> QuestBookList {
    let reader = BookReader::new(data, snapshot);
    let quests = data.quest();

    let held = snapshot.book.parents().map(|parent| parent.id);
    let held = held.chain(reader.live.keys().copied());
    let mains: BTreeSet<MainQuestId> = quests
        .mains
        .iter()
        .map(|row| row.id)
        .chain(held.filter(|&main| is_random_parent(main)))
        .collect();

    let chapters = quests.chapters.iter();
    let cities = data.scene().cities.iter().map(|row| BookCity {
        id: row.city_id,
        name_hash: row.city_name_text_map_hash,
    });

    QuestBookList {
        mains: mains
            .into_iter()
            .map(|main| reader.book_main(main, lang, &startability))
            .collect(),
        chapters: chapters
            .map(|row| book_chapter(row, &snapshot.book))
            .collect(),
        cities: cities.collect(),
        global_vars: snapshot.global_vars.clone(),
    }
}

/// `None` for a main neither in the pack nor held.
pub(super) fn quest_main(
    data: &ResourcePack,
    main: MainQuestId,
    snapshot: &QuestSnapshot,
    end: EndExecs,
) -> Option<MainDetail> {
    let reader = BookReader::new(data, snapshot);
    if !reader.knows(main) {
        return None;
    }

    let parent = snapshot.book.parent(main);
    let mut steps: Vec<StepDetail> = reader
        .steps_of(main)
        .into_iter()
        .map(|quest| reader.step(main, quest))
        .collect();
    steps.sort_by_key(|step| (step.order, step.id));

    Some(MainDetail {
        id: main.0,
        state: reader.main_state(main),
        vars: parent.map_or_else(Vec::new, |parent| parent.quest_vars.to_vec()),
        finish_exec: execs(&end.finish),
        fail_exec: execs(&end.fail),
        cancel_exec: execs(&end.cancel),
        steps,
    })
}

impl<'a> BookReader<'a> {
    pub(super) fn new(data: &'a ResourcePack, snapshot: &'a QuestSnapshot) -> Self {
        let mut live: BTreeMap<MainQuestId, Vec<&SubQuest>> = BTreeMap::new();
        for quest in snapshot.book.quests() {
            live.entry(quest.main).or_default().push(quest);
        }

        Self {
            data,
            book: &snapshot.book,
            random_rows: &snapshot.random_rows,
            live,
        }
    }

    fn row(&self, quest: QuestId) -> Option<&'a SubQuestRow> {
        match is_random_quest(quest) {
            true => self.random_rows.get(&quest),
            false => self.data.quest().subs.get(quest),
        }
    }

    /// The pack's steps, plus any live or recorded one it lacks, such as a random main's.
    fn steps_of(&self, main: MainQuestId) -> BTreeSet<QuestId> {
        let pack = self.data.quest().subs_of(main).iter().copied();
        let live = self
            .live
            .get(&main)
            .into_iter()
            .flatten()
            .map(|quest| quest.id);
        let parent = self.book.parent(main);
        let recorded = parent
            .into_iter()
            .flat_map(|parent| parent.children.keys().copied());

        pack.chain(live).chain(recorded).collect()
    }

    /// Is the main in the pack or held by the player?
    pub(super) fn knows(&self, main: MainQuestId) -> bool {
        let held = self.book.parent(main).is_some() || self.live.contains_key(&main);

        held || self.data.quest().mains.get(main).is_some()
    }

    pub(super) fn main_state(&self, main: MainQuestId) -> &'static str {
        match self.book.parent(main) {
            Some(parent) => parent_state(parent.state),
            None if self.live.contains_key(&main) => "running",
            None => "none",
        }
    }

    /// The running step with the lowest order, 0 for none.
    fn running_step(&self, main: MainQuestId) -> u32 {
        let live = self.live.get(&main).into_iter().flatten();
        let running = live.filter(|quest| quest.state == QuestState::Unfinished);
        let first = running.min_by_key(|quest| {
            let order = self.row(quest.id).map_or(0, |row| row.order);
            (order, quest.id)
        });

        first.map_or(0, |quest| quest.id.0)
    }

    fn book_main(
        &self,
        main: MainQuestId,
        lang: Lang,
        startability: impl Fn(MainQuestId) -> Startability,
    ) -> BookMain {
        let row = main_row(self.data, main);
        let (startable, blocked) = match is_random_parent(main) {
            true => (true, Vec::new()),
            false => match startability(main) {
                Startability::Startable => (true, Vec::new()),
                Startability::Blocked(reasons) => (false, reasons.iter().map(describe).collect()),
            },
        };

        BookMain {
            id: main.0,
            title: localized(self.data.names(), NameKind::Quest, lang, main.0).to_owned(),
            title_hash: row.map_or(0, |row| row.title_text_map_hash),
            desc_hash: row.map_or(0, |row| row.desc_text_map_hash),
            kind: row.map_or("", main_type),
            hidden: row.is_some_and(|row| row.show_type == QuestShowType::Hidden),
            chapter: row
                .and_then(|row| row.chapter_id)
                .map_or(0, |chapter| chapter.0),
            series: row.map_or(0, |row| row.series),
            state: self.main_state(main),
            step: self.running_step(main),
            steps: self.steps_of(main).len(),
            startable,
            blocked,
        }
    }

    /// A step with no row reads as a blank one.
    fn step(&self, main: MainQuestId, quest: QuestId) -> StepDetail {
        let blank = SubQuestRow::default();
        let row = self.row(quest).unwrap_or(&blank);
        let live = self.book.quest(quest);
        let finish_progress = live.map_or(&[][..], |live| &live.finish_progress[..]);
        let fail_progress = live.map_or(&[][..], |live| &live.fail_progress[..]);

        StepDetail {
            id: quest.0,
            order: row.order,
            desc_hash: row.desc_text_map_hash,
            step_hash: row.step_desc_text_map_hash,
            state: quest_state(self.book.state(quest, main)),
            hidden: row.show_type == QuestShowType::Hidden,
            rewind: row.is_rewind,
            mp_block: row.is_mp_block,
            finish_parent: row.finish_parent,
            fail_parent: row.fail_parent,
            accept: row.accept.as_ref().map(accept_entry),
            finish: step_conds(row.finish_cond_comb, &row.finish_cond, finish_progress),
            fail: step_conds(row.fail_cond_comb, &row.fail_cond, fail_progress),
            finish_exec: execs(&row.finish_exec),
            fail_exec: execs(&row.fail_exec),
        }
    }
}

fn book_chapter(row: &ChapterRow, book: &QuestBook) -> BookChapter {
    let state = book.chapter(row.id).map(|chapter| chapter.state);

    BookChapter {
        id: row.id.0,
        city: row.city_id,
        num_hash: row.chapter_num_text_map_hash,
        title_hash: row.chapter_title_text_map_hash,
        order: row.sort,
        icon: row.chapter_icon.clone(),
        act_icon: row.chapter_serial_number_icon.clone(),
        begin: row.begin_quest_id.0,
        end: row.end_quest_id.0,
        level: row.need_player_level,
        state: match state {
            None | Some(ChapterState::Invalid) => "none",
            Some(ChapterState::UnableToBegin) => "locked",
            Some(ChapterState::Begin) => "begun",
            Some(ChapterState::End) => "ended",
        },
    }
}

fn accept_entry(accept: &AcceptData) -> AcceptEntry {
    let cond = |cond: &QuestCond| AcceptCond {
        kind: type_name(&cond.kind, QuestCondType::excel_name),
        params: cond.params.clone(),
        param_str: cond.param_str.clone(),
    };

    AcceptEntry {
        source: source_name(accept.source),
        comb: accept.cond_comb.excel_name(),
        conds: accept.conds.iter().map(cond).collect(),
        begin_exec: execs(&accept.begin_exec),
    }
}

fn step_conds(comb: LogicType, conds: &[QuestContent], progress: &[u32]) -> StepConds {
    let entry = |(index, cond): (usize, &QuestContent)| StepCond {
        kind: type_name(&cond.kind, QuestContentType::excel_name),
        params: cond.params.clone(),
        param_str: cond.param_str.clone(),
        progress: progress.get(index).copied().unwrap_or(0),
        count: cond.count,
    };

    StepConds {
        comb: comb.excel_name(),
        conds: conds.iter().enumerate().map(entry).collect(),
    }
}

fn execs(execs: &[QuestExec]) -> Vec<ExecEntry> {
    let entry = |exec: &QuestExec| ExecEntry {
        kind: type_name(&exec.kind, QuestExecType::excel_name),
        params: exec.params.clone(),
    };

    execs.iter().map(entry).collect()
}

fn source_name(source: OverlaySource) -> &'static str {
    match source {
        OverlaySource::Official => "official",
        OverlaySource::FanSeed => "fan_seed",
        OverlaySource::Curated => "curated",
        OverlaySource::Inferred => "inferred",
        OverlaySource::Extracted => "extracted",
        OverlaySource::Recorded => "recorded",
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::startability;
    use open_shen_player_quest::state::{Chapter, Notified, ParentQuest};
    use open_shen_resources::{
        CityRow, MainQuestRow, MainQuestType, NameIndex, NameRow, QuestTables, SceneTables, Table,
        TypeName,
    };
    use open_shen_types::ChapterId;
    use serde_json::{Value, json};

    use super::*;
    use crate::runtime::testing::test_pack;

    const BOOK_MAIN: MainQuestId = MainQuestId(351);
    const RANDOM_MAIN: MainQuestId = MainQuestId(100_001);
    const RANDOM_STEP: QuestId = QuestId(10_000_001);

    fn set_var() -> QuestExec {
        QuestExec {
            kind: TypeName::Known(QuestExecType::SetQuestVar),
            params: vec!["0".into(), "1".into()],
        }
    }

    fn plot(count: u32) -> QuestContent {
        QuestContent {
            kind: TypeName::Known(QuestContentType::FinishPlot),
            params: vec![123],
            count,
            ..QuestContent::default()
        }
    }

    fn book_step(id: u32, main: u32, order: u32, accept: Option<AcceptData>) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(main),
            order,
            accept,
            finish_cond_comb: LogicType::And,
            finish_cond: vec![plot(1)],
            ..SubQuestRow::default()
        }
    }

    /// Main 351 in two steps, chapter 1001 in city 1, and hidden 352 with no accept row.
    ///
    /// 353's second row is its first step, chapters 1002-1004 are bare, 30000 is a template.
    fn book_pack() -> ResourcePack {
        let after_first = QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![35101, 3, 0, 0, 0],
            ..QuestCond::default()
        };
        let accept = |conds, begin_exec| AcceptData {
            cond_comb: LogicType::And,
            conds,
            begin_exec,
            source: OverlaySource::FanSeed,
        };
        let second = SubQuestRow {
            desc_text_map_hash: 573649119,
            ..book_step(
                35102,
                351,
                2,
                Some(accept(vec![after_first], vec![set_var()])),
            )
        };
        let two_conds = SubQuestRow {
            finish_cond: vec![plot(1), plot(3)],
            ..book_step(35301, 353, 2, None)
        };
        let subs = vec![
            book_step(35101, 351, 1, Some(accept(Vec::new(), Vec::new()))),
            second,
            book_step(35201, 352, 1, None),
            two_conds,
            book_step(35302, 353, 1, None),
        ];

        let main = MainQuestRow {
            id: BOOK_MAIN,
            title_text_map_hash: 597412161,
            desc_text_map_hash: 1008400655,
            chapter_id: Some(ChapterId(1001)),
            series: 1001,
            ..MainQuestRow::default()
        };
        let hidden = MainQuestRow {
            id: MainQuestId(352),
            kind: MainQuestType::World,
            show_type: QuestShowType::Hidden,
            ..MainQuestRow::default()
        };
        let chapter = ChapterRow {
            id: ChapterId(1001),
            begin_quest_id: QuestId(36301),
            end_quest_id: QuestId(31101),
            city_id: 1,
            chapter_num_text_map_hash: 988250,
            chapter_title_text_map_hash: 4069653889,
            chapter_icon: "UI_ChapterIcon_Mengde".to_owned(),
            chapter_serial_number_icon: "UI_QuestType_Chapter_1".to_owned(),
            sort: 1001,
            ..ChapterRow::default()
        };
        let city = CityRow {
            city_id: 1,
            city_name_text_map_hash: 3559383185,
            ..CityRow::default()
        };

        let bare = |id| ChapterRow { id: ChapterId(id), ..ChapterRow::default() };
        let chapters = vec![chapter, bare(1002), bare(1003), bare(1004)];
        let bare_main = |id| MainQuestRow { id: MainQuestId(id), ..MainQuestRow::default() };

        let mut quests = QuestTables::new(
            Table::from_rows("mains", vec![main, hidden, bare_main(353)]).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::from_rows("chapters", chapters).unwrap(),
            Table::default(),
        );
        quests.random_mains = Table::from_rows("random mains", vec![bare_main(30000)]).unwrap();

        let mut pack = test_pack();
        pack.set_quest(quests);
        pack.set_scene(SceneTables {
            cities: Table::from_rows("cities", vec![city]).unwrap(),
            ..SceneTables::default()
        });
        let title = NameRow {
            kind: NameKind::Quest,
            id: 351,
            name: "Wanderer's Trail".to_owned(),
            alias: false,
        };
        pack.set_names(NameIndex::from_rows(BTreeMap::from([(
            Lang::En,
            vec![title],
        )])));

        pack
    }

    /// 351 finished with both steps recorded and quest var 1 at 1.
    fn finished_book() -> QuestSnapshot {
        let mut parent = ParentQuest::new(BOOK_MAIN);
        parent.state = ParentQuestState::Finished;
        parent.children = BTreeMap::from([
            (QuestId(35101), QuestState::Finished),
            (QuestId(35102), QuestState::Finished),
        ]);
        parent.quest_vars[1] = 1;

        QuestSnapshot {
            book: QuestBook::with_parents([parent]),
            global_vars: vec![GlobalVar { id: 1001, value: 2 }],
            ..QuestSnapshot::default()
        }
    }

    fn running(id: u32, main: u32, finish_progress: Vec<u32>) -> SubQuest {
        SubQuest {
            id: QuestId(id),
            main: MainQuestId(main),
            state: QuestState::Unfinished,
            finish_progress,
            ..SubQuest::default()
        }
    }

    /// 351 running past its record, 353 running with none, and random 100001 held.
    ///
    /// Chapters 1002, 1003 and 1004 are locked, begun and ended, 1001 never seen.
    fn live_book() -> QuestSnapshot {
        let mut parent = ParentQuest::new(BOOK_MAIN);
        parent.children = BTreeMap::from([
            (QuestId(35101), QuestState::Finished),
            (QuestId(35102), QuestState::Failed),
        ]);

        let live = [
            running(35101, 351, vec![1]),
            running(35301, 353, vec![1, 2]),
            running(35302, 353, vec![0]),
            running(RANDOM_STEP.0, RANDOM_MAIN.0, Vec::new()),
        ];
        let chapter = |id, state| Chapter { id: ChapterId(id), state, notified: Notified::Yes };
        let chapters = [
            chapter(1002, ChapterState::UnableToBegin),
            chapter(1003, ChapterState::Begin),
            chapter(1004, ChapterState::End),
        ];
        let random_row = book_step(RANDOM_STEP.0, RANDOM_MAIN.0, 1, None);

        QuestSnapshot {
            book: QuestBook::with_parents([parent]).with_live(live, chapters),
            random_rows: BTreeMap::from([(RANDOM_STEP, random_row)]),
            ..QuestSnapshot::default()
        }
    }

    #[test]
    fn the_quest_book_lists_every_pack_main_with_the_gate_s_verdict_and_the_player_s_state() {
        let (pack, plugins) = (book_pack(), [open_shen_player_quest::PLUGIN.name]);
        let gate = |main| startability(&pack, main, &plugins);

        let book = quest_book(&pack, Lang::En, gate, &finished_book());

        let book = serde_json::to_value(&book).unwrap();
        let finished = json!({
            "id": 351, "title": "Wanderer's Trail", "title_hash": 597412161,
            "desc_hash": 1008400655, "type": "AQ", "hidden": false, "chapter": 1001,
            "series": 1001, "state": "finished", "step": 0, "steps": 2, "startable": true,
            "blocked": []
        });
        let never_held = json!({
            "id": 352, "title": "", "title_hash": 0, "desc_hash": 0, "type": "WQ",
            "hidden": true, "chapter": 0, "series": 0, "state": "none", "step": 0, "steps": 1,
            "startable": false, "blocked": ["NoAcceptData(35201)"]
        });
        let chapter = json!({
            "id": 1001, "city": 1, "num_hash": 988250, "title_hash": 4069653889u32, "order": 1001,
            "icon": "UI_ChapterIcon_Mengde", "act_icon": "UI_QuestType_Chapter_1",
            "begin": 36301, "end": 31101, "level": 0, "state": "none"
        });
        assert_eq!(book["mains"][0], finished);
        assert_eq!(book["mains"][1], never_held);
        assert_eq!(book["chapters"][0], chapter);
        assert_eq!(
            book["cities"],
            json!([{ "id": 1, "name_hash": 3559383185u32 }])
        );
        assert_eq!(book["global_vars"], json!([{ "id": 1001, "value": 2 }]));
    }

    #[test]
    fn a_quest_main_merges_its_rows_with_the_recorded_steps_and_its_share_config_execs() {
        let (pack, snapshot) = (book_pack(), finished_book());
        let end = EndExecs { finish: vec![set_var()], ..EndExecs::default() };

        let held = quest_main(&pack, BOOK_MAIN, &snapshot, end).unwrap();
        let unheld = quest_main(&pack, MainQuestId(352), &snapshot, EndExecs::default());
        let unknown = quest_main(&pack, MainQuestId(999), &snapshot, EndExecs::default());
        let template = quest_main(&pack, MainQuestId(30000), &snapshot, EndExecs::default());

        let held = serde_json::to_value(&held).unwrap();
        let second = json!({
            "id": 35102, "order": 2, "desc_hash": 573649119, "step_hash": 0,
            "state": "finished", "hidden": false, "rewind": false, "mp_block": false,
            "finish_parent": false, "fail_parent": false,
            "accept": { "source": "fan_seed", "comb": "LOGIC_AND",
                        "conds": [ { "type": "QUEST_COND_STATE_EQUAL",
                                     "params": [35101, 3, 0, 0, 0], "param_str": "" } ],
                        "begin_exec": [ { "type": "QUEST_EXEC_SET_QUEST_VAR",
                                          "params": ["0", "1"] } ] },
            "finish": { "comb": "LOGIC_AND",
                        "conds": [ { "type": "QUEST_CONTENT_FINISH_PLOT", "params": [123],
                                     "param_str": "", "progress": 0, "count": 1 } ] },
            "fail": { "comb": "LOGIC_NONE", "conds": [] },
            "finish_exec": [], "fail_exec": []
        });
        assert_eq!(held["state"], "finished");
        assert_eq!(held["vars"][1], 1);
        assert_eq!(
            held["finish_exec"],
            json!([{ "type": "QUEST_EXEC_SET_QUEST_VAR", "params": ["0", "1"] }])
        );
        assert_eq!(held["steps"][0]["id"], 35101);
        assert_eq!(held["steps"][1], second);

        let unheld = serde_json::to_value(unheld.unwrap()).unwrap();
        assert_eq!(
            (&unheld["state"], &unheld["vars"]),
            (&json!("none"), &json!([]))
        );
        assert_eq!(unheld["steps"][0]["state"], "unstarted");
        assert_eq!(unheld["steps"][0]["accept"], Value::Null);
        assert!(unknown.is_none());
        assert!(template.is_none());
    }

    #[test]
    fn the_quest_book_reads_each_main_s_lowest_running_step_and_each_chapter_s_state() {
        let pack = book_pack();

        let book = quest_book(&pack, Lang::En, |_| Startability::Startable, &live_book());

        let book = serde_json::to_value(&book).unwrap();
        let mains = book["mains"].as_array().unwrap();
        let ids: Vec<&Value> = mains.iter().map(|main| &main["id"]).collect();
        assert_eq!(ids, [351, 352, 353, 100_001]);
        assert_eq!(
            (&mains[0]["state"], &mains[0]["step"]),
            (&json!("running"), &json!(35101))
        );
        assert_eq!(
            (&mains[2]["state"], &mains[2]["step"]),
            (&json!("running"), &json!(35302))
        );
        assert_eq!(
            (&mains[3]["state"], &mains[3]["step"], &mains[3]["steps"]),
            (&json!("running"), &json!(RANDOM_STEP.0), &json!(1))
        );
        let chapters: Vec<&Value> = book["chapters"]
            .as_array()
            .unwrap()
            .iter()
            .map(|chapter| &chapter["state"])
            .collect();
        assert_eq!(chapters, ["none", "locked", "begun", "ended"]);
    }

    #[test]
    fn a_quest_main_shows_a_live_step_over_its_record_and_a_record_over_the_pack_row() {
        let (pack, snapshot) = (book_pack(), live_book());

        let story = quest_main(&pack, BOOK_MAIN, &snapshot, EndExecs::default());

        let story = serde_json::to_value(story.unwrap()).unwrap();
        assert_eq!(story["state"], "running");
        assert_eq!(story["steps"][0]["state"], "running");
        assert_eq!(story["steps"][1]["state"], "failed");
    }

    #[test]
    fn a_quest_main_lines_progress_up_with_each_cond_and_orders_steps_by_order() {
        let (pack, snapshot) = (book_pack(), live_book());

        let two_steps = quest_main(&pack, MainQuestId(353), &snapshot, EndExecs::default());
        let random = quest_main(&pack, RANDOM_MAIN, &snapshot, EndExecs::default());

        let two_steps = serde_json::to_value(two_steps.unwrap()).unwrap();
        let conds = &two_steps["steps"][1]["finish"]["conds"];
        let progress = [&conds[0]["progress"], &conds[1]["progress"]];
        let counts = [&conds[0]["count"], &conds[1]["count"]];
        assert_eq!(two_steps["steps"][0]["id"], 35302);
        assert_eq!(two_steps["steps"][1]["id"], 35301);
        assert_eq!(
            (progress, counts),
            ([&json!(1), &json!(2)], [&json!(1), &json!(3)])
        );
        let random = serde_json::to_value(random.unwrap()).unwrap();
        assert_eq!(random["steps"][0]["id"], RANDOM_STEP.0);
        assert_eq!(random["steps"][0]["order"], 1);
        assert_eq!(random["steps"][0]["state"], "running");
    }
}
