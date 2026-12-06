//! The task save parts: talks, givings, daily tasks, rand tasks, personal lines and coop.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::{DailyTaskTables, GivingTables};
use open_shen_types::{DropId, ItemId, QuestId, RewardId, TalkId, UnixMillis};
use tracing::warn;

use crate::bargain::Bargains;
use crate::cond_meet::CondMeet;
use crate::coop::{CoopBook, CoopChapter, CoopPoint, MainCoop, MainCoopStatus, PointState};
use crate::daily::{Attendance, DailyTask, DailyTasks};
use crate::giving::{GadgetGiving, GivingRecord, Givings};
use crate::personal_line::{Locked, PersonalLines};
use crate::proto::{
    CoopChapterBin, CoopCompBin, CoopPointBin, DailyTaskBin, DailyTaskCompBin, DailyTaskPoolBin,
    DailyTaskVarBin, GivingCompBin, GivingRecordBin, MainCoopBin, PersonalLineCompBin,
    RandTaskCompBin, TalkCompBin,
};
use crate::rand_task::RandTasks;
use crate::tables;
use crate::talk::TalkBook;

/// Also seeds the runtime-only cond-meet set and bargains.
pub const TALKS: PersistEntry = PersistEntry {
    tag: "player-quest/talks",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<TalkBook>(cx),
    save: save_talks,
    load: load_talks,
};

pub const GIVINGS: PersistEntry = PersistEntry {
    tag: "player-quest/givings",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Givings>(cx),
    save: save_givings,
    load: load_givings,
};

pub const DAILY_TASKS: PersistEntry = PersistEntry {
    tag: "player-quest/daily-tasks",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<DailyTasks>(cx),
    save: save_daily,
    load: load_daily,
};

/// Also seeds the runtime-only locked set.
pub const PERSONAL_LINES: PersistEntry = PersistEntry {
    tag: "player-quest/personal-lines",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<PersonalLines>(cx),
    save: save_personal_lines,
    load: load_personal_lines,
};

pub const RAND_TASKS: PersistEntry = PersistEntry {
    tag: "player-quest/rand-tasks",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<RandTasks>(cx),
    save: save_rand_tasks,
    load: load_rand_tasks,
};

pub const COOP: PersistEntry = PersistEntry {
    tag: "player-quest/coop",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<CoopBook>(cx),
    save: save_coop,
    load: load_coop,
};

fn save_talks(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let book = cx.root().get::<TalkBook>().cloned().unwrap_or_default();
    talks_to_bin(&book).encode(out);
    Ok(())
}

fn load_talks(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let book = talks_from_bin(TalkCompBin::decode(bytes)?);
    let parts = (book, CondMeet::default(), Bargains::default());
    cx.world().entity_mut(root).insert(parts);
    Ok(())
}

fn save_givings(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let givings = cx.root().get::<Givings>().cloned().unwrap_or_default();
    givings_to_bin(&givings).encode(out);
    Ok(())
}

fn load_givings(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let data = tables(world);
    let givings = givings_from_bin(GivingCompBin::decode(bytes)?, &data.quest().giving);
    world.entity_mut(root).insert(givings);
    Ok(())
}

fn save_daily(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let tasks = cx.root().get::<DailyTasks>().cloned().unwrap_or_default();
    daily_to_bin(&tasks).encode(out);
    Ok(())
}

fn load_daily(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let data = tables(world);
    let tasks = daily_from_bin(DailyTaskCompBin::decode(bytes)?, &data.quest().daily);
    world.entity_mut(root).insert(tasks);
    Ok(())
}

pub(crate) fn daily_to_bin(daily: &DailyTasks) -> DailyTaskCompBin {
    let tasks = daily.tasks.iter().map(|(&task_id, task)| DailyTaskBin {
        task_id,
        progress: task.progress,
        finished: task.finished,
        drop_id: task.drop_id.0,
        preview_reward_id: task.preview_reward_id.0,
        ..Default::default()
    });
    let vars = daily.vars.iter().map(|(&task_id, values)| DailyTaskVarBin {
        task_id,
        values: values.clone(),
        ..Default::default()
    });
    let possible = daily.possible_pools.iter().map(|pool| DailyTaskPoolBin {
        task_ids: pool.iter().copied().collect(),
        ..Default::default()
    });
    DailyTaskCompBin {
        tasks: tasks.collect(),
        vars: vars.collect(),
        last_refresh_ms: daily.last_refresh.0,
        refresh_times: daily.refresh_times,
        total_reward_num: daily.total_reward_num,
        score_level: daily.score_level,
        score_taken: daily.score_taken,
        finished_num: daily.finished_num,
        filter_city: daily.filter_city,
        random_city: daily.random_city,
        attendance_points: daily.attendance.points,
        attendance_taken: daily.attendance.taken,
        attendance_long_term: daily.attendance.long_term,
        attendance_day_ms: daily.attendance.day.0,
        attendance_resin_carry: daily.attendance.resin_carry,
        sure_pool: daily.sure_pool.iter().copied().collect(),
        possible_pools: possible.collect(),
        cycle_counts: daily.cycle_counts.clone().into_iter().collect(),
        ..Default::default()
    }
}

/// A task the pack no longer has is dropped; its vars stay, as official keys them by id only.
pub(crate) fn daily_from_bin(bin: DailyTaskCompBin, tables: &DailyTaskTables) -> DailyTasks {
    let mut daily = DailyTasks {
        last_refresh: UnixMillis(bin.last_refresh_ms),
        refresh_times: bin.refresh_times,
        total_reward_num: bin.total_reward_num,
        score_level: bin.score_level,
        score_taken: bin.score_taken,
        finished_num: bin.finished_num,
        filter_city: bin.filter_city,
        random_city: bin.random_city,
        attendance: Attendance {
            points: bin.attendance_points,
            taken: bin.attendance_taken,
            long_term: bin.attendance_long_term,
            day: UnixMillis(bin.attendance_day_ms),
            resin_carry: bin.attendance_resin_carry,
        },
        sure_pool: bin.sure_pool.into_iter().collect(),
        possible_pools: bin
            .possible_pools
            .into_iter()
            .map(|pool| pool.task_ids.into_iter().collect())
            .collect(),
        cycle_counts: bin.cycle_counts.into_iter().collect(),
        ..DailyTasks::default()
    };
    for saved in bin.tasks {
        if !tables.tasks.contains(saved.task_id) {
            warn!(
                "dropped saved daily task {}, which the pack lacks",
                saved.task_id
            );
            continue;
        }
        let task = DailyTask {
            progress: saved.progress,
            finished: saved.finished,
            drop_id: DropId(saved.drop_id),
            preview_reward_id: RewardId(saved.preview_reward_id),
        };
        daily.tasks.insert(saved.task_id, task);
    }
    for saved in bin.vars {
        daily.vars.insert(saved.task_id, saved.values);
    }
    daily
}

fn save_personal_lines(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let lines = cx
        .root()
        .get::<PersonalLines>()
        .cloned()
        .unwrap_or_default();
    personal_lines_to_bin(&lines).encode(out);
    Ok(())
}

fn load_personal_lines(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let lines = personal_lines_from_bin(PersonalLineCompBin::decode(bytes)?);
    cx.world()
        .entity_mut(root)
        .insert((lines, Locked::default()));
    Ok(())
}

pub(crate) fn personal_lines_to_bin(lines: &PersonalLines) -> PersonalLineCompBin {
    PersonalLineCompBin {
        unlocked: lines.unlocked.iter().copied().collect(),
        finished_daily_tasks: lines.finished_daily_tasks,
        ..Default::default()
    }
}

pub(crate) fn personal_lines_from_bin(bin: PersonalLineCompBin) -> PersonalLines {
    PersonalLines {
        unlocked: bin.unlocked.into_iter().collect(),
        finished_daily_tasks: bin.finished_daily_tasks,
    }
}

fn save_rand_tasks(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let tasks = cx.root().get::<RandTasks>().copied().unwrap_or_default();
    rand_tasks_to_bin(tasks).encode(out);
    Ok(())
}

fn load_rand_tasks(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let tasks = rand_tasks_from_bin(RandTaskCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(tasks);
    Ok(())
}

pub(crate) fn rand_tasks_to_bin(tasks: RandTasks) -> RandTaskCompBin {
    RandTaskCompBin {
        reward_num: tasks.reward_num,
        last_reward_ms: tasks.last_reward.0,
        ..Default::default()
    }
}

pub(crate) fn rand_tasks_from_bin(bin: RandTaskCompBin) -> RandTasks {
    RandTasks {
        reward_num: bin.reward_num,
        last_reward: UnixMillis(bin.last_reward_ms),
    }
}

fn save_coop(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let book = cx.root().get::<CoopBook>().cloned().unwrap_or_default();
    coop_to_bin(&book).encode(out);
    Ok(())
}

fn load_coop(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let book = coop_from_bin(CoopCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(book);
    Ok(())
}

/// Official `CoopChapter::State::STATE_ACCEPT`, the only state a saved chapter has.
const CHAPTER_ACCEPT: u32 = 3;

pub(crate) fn coop_to_bin(book: &CoopBook) -> CoopCompBin {
    let chapters = book
        .chapters
        .iter()
        .map(|(&chapter_id, chapter)| CoopChapterBin {
            chapter_id,
            state: CHAPTER_ACCEPT,
            taken_rewards: chapter.taken_rewards.iter().copied().collect(),
            cgs: chapter.cgs.iter().copied().collect(),
            points: chapter
                .points
                .iter()
                .map(|(&id, point)| (id, point_to_bin(point)))
                .collect(),
            seen_endings: chapter.seen_endings.iter().map(|(&k, &v)| (k, v)).collect(),
            ..Default::default()
        });
    CoopCompBin {
        chapters: chapters.collect(),
        viewed: book.viewed.iter().copied().collect(),
        point: book.point,
        main: book.main.as_ref().map(main_coop_to_bin),
        snapshots: book
            .snapshots
            .iter()
            .map(|(quest, main)| (quest.0, main_coop_to_bin(main)))
            .collect(),
        ..Default::default()
    }
}

fn point_to_bin(point: &CoopPoint) -> CoopPointBin {
    CoopPointBin {
        state: point.state.code(),
        start: Some(main_coop_to_bin(&point.start)),
        ..Default::default()
    }
}

fn main_coop_to_bin(main: &MainCoop) -> MainCoopBin {
    MainCoopBin {
        id: main.id,
        status: main.status.code(),
        save_points: main.save_points.clone(),
        self_confidence: main.self_confidence,
        normal_vars: main.normal_vars.iter().map(|(&k, &v)| (k, v)).collect(),
        temp_vars: main.temp_vars.iter().map(|(&k, &v)| (k, v)).collect(),
        ..Default::default()
    }
}

pub(crate) fn coop_from_bin(bin: CoopCompBin) -> CoopBook {
    let chapters = bin.chapters.into_iter().map(|chapter| {
        let points = chapter.points.into_iter().map(|(id, point)| {
            let state = CoopPoint {
                state: PointState::from_code(point.state),
                start: main_coop_from_bin(point.start.unwrap_or_default()),
            };
            (id, state)
        });
        let state = CoopChapter {
            points: points.collect(),
            seen_endings: chapter.seen_endings.into_iter().collect(),
            taken_rewards: chapter.taken_rewards.into_iter().collect(),
            cgs: chapter.cgs.into_iter().collect(),
        };
        (chapter.chapter_id, state)
    });

    CoopBook {
        chapters: chapters.collect(),
        viewed: bin.viewed.into_iter().collect(),
        point: bin.point,
        main: bin.main.map(main_coop_from_bin),
        snapshots: bin
            .snapshots
            .into_iter()
            .map(|(quest, main)| (QuestId(quest), main_coop_from_bin(main)))
            .collect(),
    }
}

fn main_coop_from_bin(bin: MainCoopBin) -> MainCoop {
    MainCoop {
        id: bin.id,
        status: MainCoopStatus::from_code(bin.status),
        save_points: bin.save_points,
        self_confidence: bin.self_confidence,
        normal_vars: bin.normal_vars.into_iter().collect(),
        temp_vars: bin.temp_vars.into_iter().collect(),
    }
}

pub(crate) fn talks_to_bin(book: &TalkBook) -> TalkCompBin {
    TalkCompBin {
        finished_talks: book.finished.iter().map(|talk| talk.0).collect(),
        met_npcs: book.met_npcs.iter().copied().collect(),
        ..Default::default()
    }
}

pub(crate) fn talks_from_bin(bin: TalkCompBin) -> TalkBook {
    TalkBook {
        finished: bin.finished_talks.into_iter().map(TalkId).collect(),
        met_npcs: bin.met_npcs.into_iter().collect(),
        current: None,
    }
}

pub(crate) fn givings_to_bin(givings: &Givings) -> GivingCompBin {
    let records = givings.0.iter().map(|(&giving_id, record)| {
        let gadget = record.gadget.clone().unwrap_or_default();
        GivingRecordBin {
            giving_id,
            finished: record.finished,
            last_group: record.last_group,
            group_id: gadget.group_id,
            config_id: gadget.config_id,
            materials: gadget
                .materials
                .into_iter()
                .map(|(item, count)| (item.0, count))
                .collect(),
            ..Default::default()
        }
    });
    GivingCompBin {
        records: records.collect(),
        ..Default::default()
    }
}

/// A giving the pack no longer has is dropped.
pub(crate) fn givings_from_bin(bin: GivingCompBin, tables: &GivingTables) -> Givings {
    let mut givings = Givings::default();
    for saved in bin.records {
        if !tables.givings.contains(saved.giving_id) {
            warn!(
                "dropped saved giving {}, which the pack lacks",
                saved.giving_id
            );
            continue;
        }
        let record = GivingRecord {
            finished: saved.finished,
            last_group: saved.last_group,
            gadget: (saved.group_id != 0).then(|| GadgetGiving {
                group_id: saved.group_id,
                config_id: saved.config_id,
                materials: saved
                    .materials
                    .into_iter()
                    .map(|(item, count)| (ItemId(item), count))
                    .collect(),
            }),
        };
        givings.0.insert(saved.giving_id, record);
    }
    givings
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    use super::*;
    use crate::testing::{
        DAILY_QUEST, DAILY_SCENE, GIVE_EXACT, GIVE_GADGET, GIVE_KEEP, GIVE_RESET, TALK_SAVE,
        test_tables,
    };

    #[test]
    fn talks_round_trip_without_the_running_talk() {
        let book = TalkBook {
            finished: BTreeSet::from([TALK_SAVE, TalkId(7)]),
            met_npcs: BTreeSet::from([2, 3]),
            current: Some(TALK_SAVE),
        };
        let mut bytes = Vec::new();
        talks_to_bin(&book).encode(&mut bytes);

        let loaded = talks_from_bin(TalkCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(
            loaded,
            TalkBook {
                current: None,
                ..book
            }
        );
    }

    #[test]
    fn givings_round_trip_and_drop_one_the_pack_lacks() {
        let record = |finished, last_group| GivingRecord {
            finished,
            last_group,
            gadget: None,
        };
        let gadget = GivingRecord {
            gadget: Some(GadgetGiving {
                group_id: 199001018,
                config_id: 18001,
                materials: BTreeMap::from([(ItemId(101935), 1)]),
            }),
            ..record(true, 0)
        };
        let active = GivingRecord {
            gadget: Some(GadgetGiving {
                group_id: 133,
                config_id: 5,
                materials: BTreeMap::new(),
            }),
            ..record(false, 3)
        };
        let givings = Givings(BTreeMap::from([
            (GIVE_EXACT, record(true, 12)),
            (GIVE_RESET, record(false, 0)),
            (GIVE_KEEP, active.clone()),
            (GIVE_GADGET, gadget.clone()),
            (4242, record(true, 0)),
        ]));
        let mut bytes = Vec::new();
        givings_to_bin(&givings).encode(&mut bytes);

        let bin = GivingCompBin::decode(&bytes[..]).unwrap();
        let loaded = givings_from_bin(bin, &test_tables().giving);

        let kept = BTreeMap::from([
            (GIVE_EXACT, record(true, 12)),
            (GIVE_RESET, record(false, 0)),
            (GIVE_KEEP, active),
            (GIVE_GADGET, gadget),
        ]);
        assert_eq!(loaded, Givings(kept));
    }

    #[test]
    fn daily_tasks_round_trip_and_drop_a_task_the_pack_lacks() {
        let task = DailyTask {
            progress: 1,
            finished: false,
            drop_id: DropId(30),
            preview_reward_id: RewardId(31),
        };
        let daily = DailyTasks {
            tasks: BTreeMap::from([(DAILY_SCENE, task), (4242, task)]),
            vars: BTreeMap::from([(4242, vec![0, -3])]),
            last_refresh: UnixMillis(1_795_003_200_000),
            refresh_times: 2,
            total_reward_num: 9,
            score_level: 1,
            score_taken: true,
            finished_num: 3,
            filter_city: 1,
            random_city: 2,
            attendance: Attendance {
                points: 800,
                taken: 1,
                long_term: 120,
                day: UnixMillis(1_795_003_100_000),
                resin_carry: 10,
            },
            sure_pool: BTreeSet::from([DAILY_QUEST, 4242]),
            possible_pools: VecDeque::from([BTreeSet::new(), BTreeSet::from([DAILY_SCENE])]),
            cycle_counts: BTreeMap::from([(DAILY_QUEST, 2)]),
        };
        let mut bytes = Vec::new();
        daily_to_bin(&daily).encode(&mut bytes);

        let bin = DailyTaskCompBin::decode(&bytes[..]).unwrap();
        let loaded = daily_from_bin(bin, &test_tables().daily);

        let kept = BTreeMap::from([(DAILY_SCENE, task)]);
        assert_eq!(
            loaded,
            DailyTasks {
                tasks: kept,
                ..daily
            }
        );
    }

    #[test]
    fn personal_lines_round_trip() {
        let lines = PersonalLines {
            unlocked: BTreeSet::from([1, 50]),
            finished_daily_tasks: 7,
        };
        let mut bytes = Vec::new();
        personal_lines_to_bin(&lines).encode(&mut bytes);

        let bin = PersonalLineCompBin::decode(&bytes[..]).unwrap();

        assert_eq!(personal_lines_from_bin(bin), lines);
    }

    #[test]
    fn rand_tasks_round_trip() {
        let tasks = RandTasks {
            reward_num: 4,
            last_reward: UnixMillis(1_795_003_200_000),
        };
        let mut bytes = Vec::new();
        rand_tasks_to_bin(tasks).encode(&mut bytes);

        let bin = RandTaskCompBin::decode(&bytes[..]).unwrap();

        assert_eq!(rand_tasks_from_bin(bin), tasks);
    }

    #[test]
    fn coop_round_trips_with_its_points_and_running_coop() {
        let running = MainCoop {
            id: 103201,
            status: MainCoopStatus::Running,
            save_points: vec![2, 5],
            self_confidence: 4,
            normal_vars: BTreeMap::from([(1, -3)]),
            temp_vars: BTreeMap::from([(3, 7)]),
        };
        let point = CoopPoint {
            state: PointState::Finished,
            start: running.clone(),
        };
        let chapter = CoopChapter {
            points: BTreeMap::from([(10320101, point)]),
            seen_endings: BTreeMap::from([(101, 2)]),
            taken_rewards: BTreeSet::from([7, 8]),
            cgs: BTreeSet::from([10320101]),
        };
        let book = CoopBook {
            chapters: BTreeMap::from([(103201, chapter)]),
            viewed: BTreeSet::from([103201, 103202]),
            point: 1032010,
            snapshots: BTreeMap::from([(QuestId(103201004), running.clone())]),
            main: Some(running),
        };
        let mut bytes = Vec::new();
        coop_to_bin(&book).encode(&mut bytes);

        let bin = CoopCompBin::decode(&bytes[..]).unwrap();

        assert_eq!(coop_from_bin(bin), book);
    }
}
