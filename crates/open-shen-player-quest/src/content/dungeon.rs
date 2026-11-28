//! Dungeon contents: enter, settle, daily/weekly finish, statue claim, tower level.

use open_shen_resources::QuestContent;
use open_shen_types::DungeonId;

use super::{ContentCx, ContentEvent, Step, first_is};
use crate::notify::Refreshing;
use crate::reads::WorldReads;
use crate::state::{DungeonSettle, QuestBook};
use crate::tables;
use crate::trigger::QuestTrigger;

const DAILY_FIGHT: &str = "DUNGEON_DAILY_FIGHT";
const WEEKLY_FIGHT: &str = "DUNGEON_WEEKLY_FIGHT";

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

/// Official `onFinishDungeon`'s typed update: any daily fight dungeon, whatever the params.
pub(super) fn finish_daily_dungeon(
    cx: &ContentCx,
    _: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    finished_of_type(cx, event, DAILY_FIGHT)
}

pub(super) fn finish_weekly_dungeon(
    cx: &ContentCx,
    _: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    finished_of_type(cx, event, WEEKLY_FIGHT)
}

fn finished_of_type(cx: &ContentCx, event: &ContentEvent, dungeon_type: &str) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::FinishDungeon { dungeon_id }) = *event else {
        return None;
    };
    let data = tables(cx.world);
    let row = data.try_dungeon()?.dungeons.get(dungeon_id)?;

    (row.dungeon_type == dungeon_type).then_some(Step::Add(1))
}

/// Official `onDungeonOpenStatue`: `params[0]` the dungeon whose statue was claimed.
pub(super) fn dungeon_open_statue(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::DungeonOpenStatue { dungeon_id }) = *event else {
        return None;
    };
    first_is(content, dungeon_id.0).then_some(Step::Add(1))
}

/// Official `isQuestContentParamMatch`: `params[0]` the floor index, `params[1]` the level index.
pub(super) fn finish_tower_level(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::FinishTowerLevel {
        floor_index,
        level_index,
    }) = *event
    else {
        return None;
    };
    let [floor, level, ..] = content.params[..] else {
        return None;
    };
    let passed = (floor, level) == (i64::from(floor_index), i64::from(level_index));
    passed.then_some(Step::Add(1))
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
    use std::sync::Arc;

    use open_shen_ecs::prelude::GameData;
    use open_shen_resources::{QuestContentType, ResourcePack};

    use open_shen_types::{QuestId, SceneId};

    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        DAILY_DUNGEON, DUNGEON_AFTER, DUNGEON_QUEST, Harness, MAIN, QUEST, TestHandlers,
        WEEKLY_DUNGEON, content,
    };
    use crate::trigger::Entered;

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

    fn accept_by_gm(harness: &mut Harness, quest: QuestId) {
        harness.push(QuestOp::Accept {
            quest,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
    }

    #[test]
    fn a_dungeon_entered_stays_unsettled_until_its_settle_or_another_scene() {
        let mut harness = Harness::new();
        let player = harness.player;
        let entered = QuestTrigger::EnterDungeon { dungeon_id: TEMPLE };
        let elsewhere = QuestTrigger::EnterScene {
            scene_id: SceneId(3),
            kind: Entered::MyWorld,
        };
        let finished = QuestTrigger::FinishDungeon { dungeon_id: TEMPLE };
        let mut after = |trigger| {
            crate::trigger(&mut harness.world, player, trigger);
            harness.book().unsettled_dungeon
        };

        assert_eq!(after(entered), Some(TEMPLE));
        assert_eq!(after(finished), None);
        assert_eq!(after(entered), Some(TEMPLE));
        assert_eq!(after(elsewhere), None);
    }

    #[test]
    fn a_settle_recorded_before_login_finishes_a_live_quest_in_the_login_refresh() {
        let mut harness = Harness::new();
        accept_by_gm(&mut harness, DUNGEON_QUEST);
        settled(&mut harness, TEMPLE, DungeonSettle::Finished);

        harness.login();

        let finished = state(&harness.world, harness.player, DUNGEON_QUEST);
        assert_eq!(finished, QuestState::Finished);
        assert!(harness.book().last_dungeon_settle.is_empty());
    }

    #[test]
    fn a_quest_started_inside_the_login_refresh_ignores_the_recorded_settle() {
        let mut harness = Harness::new();
        harness.handlers(TestHandlers::Refuse);
        accept_by_gm(&mut harness, DUNGEON_QUEST);
        harness.push(QuestOp::Finish {
            quest: DUNGEON_QUEST,
        });
        harness.handlers(TestHandlers::Accept);
        settled(&mut harness, TEMPLE, DungeonSettle::Finished);

        harness.login();

        let after = harness.book().quest(DUNGEON_AFTER).unwrap();
        assert_eq!(after.state, QuestState::Unfinished);
        assert_eq!(after.finish_progress, [0]);
    }

    #[test]
    fn a_post_quest_of_a_login_refresh_finish_ignores_the_recorded_settle() {
        let mut harness = Harness::new();
        accept_by_gm(&mut harness, DUNGEON_QUEST);
        settled(&mut harness, TEMPLE, DungeonSettle::Finished);

        harness.login();

        let finished = state(&harness.world, harness.player, DUNGEON_QUEST);
        let after = harness.book().quest(DUNGEON_AFTER).unwrap();
        assert_eq!(finished, QuestState::Finished);
        assert_eq!(after.state, QuestState::Unfinished);
        assert_eq!(after.finish_progress, [0]);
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
    fn a_daily_or_weekly_content_counts_any_finished_dungeon_of_its_type() {
        let harness = Harness::new();
        let daily = content(QuestContentType::FinishDailyDungeon, &[0, 0]);
        let daily_naming_another = content(QuestContentType::FinishDailyDungeon, &[1001, 0]);
        let weekly = content(QuestContentType::FinishWeeklyDungeon, &[0, 0]);
        let finished = |dungeon_id| world(QuestTrigger::FinishDungeon { dungeon_id });
        let failed = world(QuestTrigger::FailDungeon {
            dungeon_id: DAILY_DUNGEON,
        });

        let cx = cx(&harness);
        let daily_step = |content, event| finish_daily_dungeon(&cx, content, &event);
        let weekly_step = |event| finish_weekly_dungeon(&cx, &weekly, &event);
        let counted = Some(Step::Add(1));
        assert_eq!(daily_step(&daily, finished(DAILY_DUNGEON)), counted);
        assert_eq!(
            daily_step(&daily_naming_another, finished(DAILY_DUNGEON)),
            counted
        );
        assert_eq!(daily_step(&daily, finished(WEEKLY_DUNGEON)), None);
        assert_eq!(daily_step(&daily, finished(TEMPLE)), None);
        assert_eq!(daily_step(&daily, finished(DungeonId(9999))), None);
        assert_eq!(daily_step(&daily, failed), None);
        assert_eq!(weekly_step(finished(WEEKLY_DUNGEON)), counted);
        assert_eq!(weekly_step(finished(DAILY_DUNGEON)), None);
    }

    #[test]
    fn a_pack_without_dungeon_tables_counts_no_daily_or_weekly_finish() {
        let mut harness = Harness::new();
        let bare = ResourcePack::for_tests("7.2.0");
        harness.world.insert_resource(GameData(Arc::new(bare)));
        let daily = content(QuestContentType::FinishDailyDungeon, &[0, 0]);
        let weekly = content(QuestContentType::FinishWeeklyDungeon, &[0, 0]);
        let finished = |dungeon_id| world(QuestTrigger::FinishDungeon { dungeon_id });

        let cx = cx(&harness);
        let daily_finished = finished(DAILY_DUNGEON);
        let weekly_finished = finished(WEEKLY_DUNGEON);
        assert_eq!(finish_daily_dungeon(&cx, &daily, &daily_finished), None);
        assert_eq!(finish_weekly_dungeon(&cx, &weekly, &weekly_finished), None);
    }

    #[test]
    fn dungeon_open_statue_counts_the_claim_of_its_own_dungeon() {
        let harness = Harness::new();
        let statue = content(QuestContentType::DungeonOpenStatue, &[1001, 0]);
        let claimed = |id| {
            world(QuestTrigger::DungeonOpenStatue {
                dungeon_id: DungeonId(id),
            })
        };
        let finished = world(QuestTrigger::FinishDungeon { dungeon_id: TEMPLE });

        let cx = cx(&harness);
        let step = |event| dungeon_open_statue(&cx, &statue, &event);
        assert_eq!(step(claimed(1001)), Some(Step::Add(1)));
        assert_eq!(step(claimed(1003)), None);
        assert_eq!(step(finished), None);
    }

    #[test]
    fn finish_tower_level_matches_its_floor_and_level() {
        let harness = Harness::new();
        let floor_4_level_3 = content(QuestContentType::FinishTowerLevel, &[4, 3]);
        let floor_only = content(QuestContentType::FinishTowerLevel, &[4]);
        let passed = |floor_index, level_index| {
            world(QuestTrigger::FinishTowerLevel {
                floor_index,
                level_index,
            })
        };

        let cx = cx(&harness);
        let step = |content, event| finish_tower_level(&cx, content, &event);
        assert_eq!(step(&floor_4_level_3, passed(4, 3)), Some(Step::Add(1)));
        assert_eq!(step(&floor_4_level_3, passed(4, 2)), None);
        assert_eq!(step(&floor_4_level_3, passed(3, 3)), None);
        assert_eq!(step(&floor_only, passed(4, 3)), None);
        let entered = world(QuestTrigger::EnterDungeon { dungeon_id: TEMPLE });
        assert_eq!(step(&floor_4_level_3, entered), None);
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
