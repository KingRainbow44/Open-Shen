//! Bonus activities open to the player and their tags in `OpActivityStateNotify`.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, WatcherConfig, WatcherId, WatcherKind};
use open_shen_proto::game::OpActivityTagBriefInfo;
use open_shen_resources::OpActivityTables;
use open_shen_types::UnixMillis;

use crate::ActivityRules;
use crate::op::is_open;
use crate::sign_in::conds_met;

/// Official `OpActivityTagBriefInfo.op_activity_type` of a bonus activity.
const BONUS_TAG: u32 = 2;

/// Runtime only: the open bonus activities, official `BONUS_ACTIVITY_STATE_UNFINISHED`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OpenBonuses(pub BTreeSet<u32>);

/// Official `checkAndOpenBonusActivity` and `checkRevertBonusActivity`; whether the set changed.
pub(crate) fn refresh(world: &mut World, player: Entity) -> bool {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let now = world.resource::<WallClock>().now();
    let rules = world.get_resource::<ActivityRules>().copied();
    let windows = rules.unwrap_or_default().bonus_activity_windows;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().op;

    let open = open_bonuses(tables, level, now, windows);
    let kept = world
        .get::<OpenBonuses>(player)
        .cloned()
        .unwrap_or_default()
        .0;
    if kept == open {
        return false;
    }

    for row in tables.bonus_activities.iter() {
        if open.contains(&row.id) && !kept.contains(&row.id) {
            let config = WatcherConfig::new(&row.trigger_config, row.progress);
            watcher::add(world, player, watcher_id(row.id), &config);
        }
    }
    for &id in kept.difference(&open) {
        watcher::delete(world, player, watcher_id(id));
    }

    world.entity_mut(player).insert(OpenBonuses(open));
    true
}

/// Official keys the watcher by the bonus row's id, the row being its own watcher config.
fn watcher_id(bonus_activity_id: u32) -> WatcherId {
    WatcherId::new(WatcherKind::BonusActivity, bonus_activity_id)
}

/// Each bonus row whose conds hold; with `windows`, only inside its schedule row's window.
fn open_bonuses(
    tables: &OpActivityTables,
    level: u32,
    now: UnixMillis,
    windows: bool,
) -> BTreeSet<u32> {
    let in_window = |id| {
        let schedule = tables.bonus_activity_schedules.get(id);
        schedule.is_some_and(|row| is_open(row.begin_time, row.end_time, now))
    };

    let mut open = BTreeSet::new();
    for row in tables.bonus_activities.iter() {
        if !conds_met(&row.cond_list, level) || (windows && !in_window(row.id)) {
            continue;
        }
        open.insert(row.id);
    }

    open
}

/// Official `getOpActivityTagBriefInfoVec`'s bonus tags; with no progress built, none has a reward.
pub(crate) fn bonus_tags(world: &World, player: Entity) -> Vec<OpActivityTagBriefInfo> {
    let Some(open) = world.get::<OpenBonuses>(player) else {
        return Vec::new();
    };

    let tag = |&config_id| OpActivityTagBriefInfo {
        config_id,
        op_activity_type: BONUS_TAG,
        ..OpActivityTagBriefInfo::default()
    };
    open.0.iter().map(tag).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::props::PlayerProp;
    use open_shen_player_core::basic::set_prop;
    use open_shen_player_core::event::{PlayerEventKind, emit_player};
    use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
    use open_shen_player_quest::state::{ParentQuestState, QuestState};
    use open_shen_player_watcher::{WatcherProgress, WatcherStatus};
    use open_shen_proto::game::{ActionReasonType, OpActivityStateNotify};
    use open_shen_resources::{
        BonusActivityRow, BonusActivityScheduleRow, SignInCond, SignInCondType, Table,
        TriggerConfig, TypeName, WatcherTriggerType,
    };
    use open_shen_types::{AvatarId, Guid, MainQuestId, QuestId};

    use super::*;
    use crate::testing::*;

    const HOUR_MS: u64 = 3_600_000;
    const MINUTE_MS: u64 = 60_000;
    const ABYSS: u32 = 50_001;
    const QUEST: u32 = 50_002;

    /// `ABYSS` opens at level 10, `QUEST` at 40; `ABYSS` has a window from `begin` to `end`.
    fn bonus_tables(begin: u64, end: u64) -> OpActivityTables {
        let row = |id, level| BonusActivityRow {
            id,
            cond_list: vec![SignInCond {
                kind: TypeName::Known(SignInCondType::PlayerLevel),
                param_list: vec![level, 0],
            }],
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::FinishTowerLevel),
                params: ["3", "3", "", "", ""].map(Box::from),
            },
            progress: level / 10,
        };
        let window = BonusActivityScheduleRow {
            bonus_activity_id: ABYSS,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        };
        OpActivityTables {
            bonus_activities: Table::from_rows("bonus", vec![row(ABYSS, 10), row(QUEST, 40)])
                .unwrap(),
            bonus_activity_schedules: Table::from_rows("windows", vec![window]).unwrap(),
            ..op_tables(Vec::new(), Vec::new())
        }
    }

    fn open(tables: &OpActivityTables, level: u32, now: u64, windows: bool) -> Vec<u32> {
        let open = open_bonuses(tables, level, UnixMillis(now), windows);
        open.into_iter().collect()
    }

    fn tag(config_id: u32) -> OpActivityTagBriefInfo {
        OpActivityTagBriefInfo {
            config_id,
            op_activity_type: BONUS_TAG,
            has_reward: false,
            ..OpActivityTagBriefInfo::default()
        }
    }

    fn with_windows(harness: &mut Harness) {
        let rules = ActivityRules {
            bonus_activity_windows: true,
            ..ActivityRules::default()
        };
        harness.world.insert_resource(rules);
        let player = harness.player;
        harness.world.entity_mut(player).remove::<OpenBonuses>();
        harness.login();
        harness.sent();
    }

    #[test]
    fn a_bonus_activity_is_open_while_its_conds_hold_whatever_its_window() {
        let tables = bonus_tables(NOW.0 + HOUR_MS, NOW.0 + DAY_MS);

        assert_eq!(open(&tables, 9, NOW.0, false), Vec::<u32>::new());
        assert_eq!(open(&tables, 10, NOW.0, false), [ABYSS]);
        assert_eq!(open(&tables, 40, NOW.0, false), [ABYSS, QUEST]);
    }

    #[test]
    fn with_windows_on_a_bonus_activity_is_open_only_inside_its_window() {
        let tables = bonus_tables(NOW.0, NOW.0 + HOUR_MS);

        let at = |now| open(&tables, 40, now, true);

        assert_eq!(at(NOW.0 - 1), Vec::<u32>::new());
        assert_eq!(at(NOW.0), [ABYSS]);
        assert_eq!(at(NOW.0 + HOUR_MS - 1), [ABYSS]);
        assert_eq!(at(NOW.0 + HOUR_MS), Vec::<u32>::new());
        assert_eq!(open(&tables, 9, NOW.0, true), Vec::<u32>::new());
    }

    #[test]
    fn the_tags_list_each_open_bonus_activity_after_the_sign_ins_without_a_reward() {
        let rows = vec![sign_in(1, 1001, BEGIN.0, NOW.0 + DAY_MS)];
        let tables = OpActivityTables {
            sign_in_schedules: Table::from_rows("sign-ins", rows).unwrap(),
            ..bonus_tables(BEGIN.0, NOW.0 + DAY_MS)
        };
        let mut harness = Harness::with_op(tables);
        let player = harness.player;

        crate::sign_in::notify_tags(&mut harness.world, player);

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        let tags = &tags[0].opened_op_activity_info_list;
        assert_eq!((tags.len(), tags[0].config_id), (2, 1001));
        assert_eq!(tags[1], tag(ABYSS));
    }

    #[test]
    fn a_level_up_meeting_a_bonus_cond_resends_the_tags() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        harness.set_level(40);

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert_eq!(tags.len(), 1);
        assert_eq!(
            tags[0].opened_op_activity_info_list,
            [tag(ABYSS), tag(QUEST)]
        );
    }

    #[test]
    fn a_bonus_window_opening_mid_session_sends_the_tags_at_the_next_minute() {
        let begin = NOW.0 + HOUR_MS + 1;
        let mut harness = Harness::with_op(bonus_tables(begin, NOW.0 + DAY_MS));
        with_windows(&mut harness);

        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS));
        let before: Vec<OpActivityStateNotify> = harness.sent_of();
        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS + MINUTE_MS));
        let after: Vec<OpActivityStateNotify> = harness.sent_of();

        assert!(before.is_empty());
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].opened_op_activity_info_list, [tag(ABYSS)]);
    }

    /// The watcher of an open bonus activity: its row's progress as the total, none made.
    fn bonus_watcher(harness: &Harness, id: u32) -> Option<WatcherProgress> {
        watcher::progress(&harness.world, harness.player, watcher_id(id))
    }

    fn unfinished(total: u32) -> Option<WatcherProgress> {
        Some(WatcherProgress {
            cur: 0,
            total,
            status: WatcherStatus::InProgress,
        })
    }

    /// The level a bonus cond reads, with no level up event.
    fn set_level_quietly(harness: &mut Harness, level: u32) {
        let player = harness.player;
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
    }

    #[test]
    fn each_open_bonus_activity_adds_its_row_as_a_watcher() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));

        let at_login = (
            bonus_watcher(&harness, ABYSS),
            bonus_watcher(&harness, QUEST),
        );
        harness.set_level(40);

        assert_eq!(at_login, (unfinished(1), None));
        assert_eq!(bonus_watcher(&harness, QUEST), unfinished(4));
    }

    #[test]
    fn a_bonus_activity_closing_with_its_window_deletes_its_watcher() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + HOUR_MS));
        with_windows(&mut harness);

        let open = bonus_watcher(&harness, ABYSS);
        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS));

        assert_eq!(open, unfinished(1));
        assert_eq!(bonus_watcher(&harness, ABYSS), None);
    }

    #[test]
    fn a_quest_or_parent_quest_finish_meeting_a_bonus_cond_resends_the_tags() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        set_level_quietly(&mut harness, 40);
        let unfinished = QuestStateChanged {
            uid: UID,
            quest_id: QuestId(1001),
            state: QuestState::Unfinished,
        };
        emit(&mut harness.world, unfinished);
        harness.settle();
        let started: Vec<OpActivityStateNotify> = harness.sent_of();
        let finished = QuestStateChanged {
            state: QuestState::Finished,
            ..unfinished
        };
        emit(&mut harness.world, finished);
        harness.settle();
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();

        assert!(started.is_empty());
        assert_eq!(tags.len(), 1);
        assert_eq!(
            tags[0].opened_op_activity_info_list,
            [tag(ABYSS), tag(QUEST)]
        );

        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();
        set_level_quietly(&mut harness, 40);
        let parent = ParentQuestStateChanged {
            uid: UID,
            main_id: MainQuestId(1001),
            state: ParentQuestState::Finished,
        };
        emit(&mut harness.world, parent);
        harness.settle();
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();

        assert_eq!(tags.len(), 1);
    }

    #[test]
    fn an_avatar_obtained_meeting_a_bonus_cond_resends_the_tags() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        set_level_quietly(&mut harness, 40);
        let obtained = PlayerEventKind::AvatarObtained {
            guid: Guid(1),
            avatar_id: AvatarId(10_000_002),
            reason: ActionReasonType::GM,
        };
        emit_player(&mut harness.world, harness.player, obtained);
        harness.settle();

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert_eq!(tags.len(), 1);
        assert_eq!(
            tags[0].opened_op_activity_info_list,
            [tag(ABYSS), tag(QUEST)]
        );
    }

    #[test]
    fn with_windows_off_the_minute_timer_leaves_the_bonus_activities_alone() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        set_level_quietly(&mut harness, 40);
        harness.advance_to(UnixMillis(NOW.0 + MINUTE_MS));

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert!(tags.is_empty());
        assert_eq!(bonus_watcher(&harness, QUEST), None);
    }
}
