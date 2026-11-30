//! Official `ChannellerSlabActivity`'s camp groups, camp rotation and detail.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_quest::WorldReads;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ChannelerSlabActivityDetailInfo, ChannelerSlabBuffInfo, ChannelerSlabCamp,
    ChannelerSlabChallenge, ChannelerSlabChallengeStage, ChannelerSlabLoopDungeonInfo,
    ChannelerSlabLoopDungeonStageInfo,
};
use open_shen_resources::{
    NewActivityType, SlabCampRow, SlabLoopDungeonRow, SlabLoopPreviewRow, SlabTables,
    WatcherTriggerType,
};
use open_shen_types::{GadgetId, GroupId, UnixMillis, Vec3};
use tracing::debug;

use crate::cond::{Notify, update_record_conds};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{ChannellerSlabDetailBin, SlabRoundBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::{day_index, register, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_open_camps,
    on_settle: unregister_camps,
    on_login: register_open_camps,
    on_daily_refresh: open_due_stages,
    on_general_reward_taken: take_camp_reward,
    detail,
    coins: crate::slab_loop::coins,
    ..ActivityKind::base(NewActivityType::ChannelerSlab)
};

/// The schedule's begin and today's day index, for official `getBeginTimeByOpenDay`.
struct ScheduleDays {
    begin: UnixMillis,
    day: u32,
    rules: DailyRules,
}

impl ScheduleDays {
    fn open_time(&self, open_day: u32) -> u32 {
        begin_secs_by_open_day(open_day, self.begin, self.rules)
    }

    /// Official opens by server-only execs; the row's `openDay` stands in.
    fn is_open(&self, open_day: u32) -> bool {
        open_day <= self.day
    }
}

/// Each slab's day index at its last camp registration: its start, the login or a daily refresh.
#[derive(Component, Clone, Debug, Default)]
struct SlabDays(BTreeMap<ActivityId, u32>);

/// Official's opening execs resend the info, so a refresh past a stage's open day does too.
fn open_due_stages(world: &mut World, player: Entity, activity: ActivityId) {
    let day = day_index(world, player, activity);
    let last = world
        .get::<SlabDays>(player)
        .and_then(|days| days.0.get(&activity).copied())
        .unwrap_or(day.saturating_sub(1));

    register_open_camps(world, player, activity);

    let data = world.resource::<GameData>().0.clone();
    if opens_between(&data.activity().slab, activity, last, day) {
        send_info(world, player, activity);
    }
}

/// Whether a listed stage, the loop stage or a loop dungeon opens on a day in `(after, day]`.
fn opens_between(slab: &SlabTables, activity: ActivityId, after: u32, day: u32) -> bool {
    let opens = |open_day: u32| after < open_day && open_day <= day;
    let mut chapters = stage_rounds(slab)
        .into_keys()
        .filter_map(|stage_id| slab.chapters.get(stage_id));
    let stage = chapters.any(|chapter| opens(chapter.open_day));

    let Some(loop_preview) = slab.loop_previews.get(activity.0) else {
        return stage;
    };
    let loop_dungeon = loop_dungeon_rows(slab)
        .iter()
        .any(|dungeon| opens(dungeon.open_day));

    stage || opens(loop_preview.open_day) || loop_dungeon
}

/// Official opens stages by server-only execs; the stage's chapter `openDay` stands in.
fn register_open_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let day = day_index(world, player, activity);
    let detail =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    for group in active_camp_groups(&data.activity().slab, &detail, day) {
        register(world, player, group);
    }

    let mut entity = world.entity_mut(player);
    let mut days = entity.entry::<SlabDays>().or_default();
    days.get_mut().0.insert(activity, day);
}

/// Every stage's active camp, open or not, since the schedule may already be gone.
fn unregister_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let detail =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let groups = active_camp_groups(&data.activity().slab, &detail, u32::MAX);
    unregister(world, player, groups, GroupUnload::Now);
}

/// Official `onTakeGeneralRewardEvent`: the round's next camp replaces the taken one.
fn take_camp_reward(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group_id: GroupId,
    gadget_id: GadgetId,
) {
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let Some(camp) = slab.camp_of_group(group_id) else {
        return;
    };
    let reward_gadget = slab.previews.get(activity.0);
    let reward_gadget = reward_gadget.map(|preview| preview.level_reward_gadget_id);
    if camp.stage_id == 0 || camp.wave_id == 0 || reward_gadget != Some(gadget_id) {
        return;
    }
    let Some(mut detail) = read_detail::<ChannellerSlabDetailBin>(world, player, activity) else {
        return;
    };

    // Official passes no force, so the taken camp stays loaded until the player walks off.
    unregister(world, player, vec![group_id], GroupUnload::WhenOutOfRange);
    let next = take_camp(slab, &mut detail, camp);
    write_detail(world, player, activity, &detail);
    update_record_conds(world, player, activity, Notify::Send);
    report_finish_all_camp(world, player, activity);
    match next {
        Some(next) => register(world, player, next),
        None => debug!(
            "channeller slab {activity:?}: stage {} round {} has every camp done",
            camp.stage_id, camp.wave_id
        ),
    }

    // Official's active camp index notify has no 7.2 command.
    send_info(world, player, activity);
}

/// Official `ActivityChannellerSlabFinishAllCampWatcher`'s params, then its verdict.
struct FinishAllCamp {
    activity: u32,
    schedule: u32,
    finished: bool,
}

/// Official `triggerChannellerSlabFinishAllCamp`, judged on the opening slab as its watcher is.
fn report_finish_all_camp(world: &mut World, player: Entity, activity: ActivityId) {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(schedule) = record.map(|record| record.schedule_id) else {
        return;
    };
    let Some((opening, _)) = opening_of_type(world, player, NewActivityType::ChannelerSlab) else {
        return;
    };

    let detail = read_detail::<ChannellerSlabDetailBin>(world, player, opening);
    let data = world.resource::<GameData>().0.clone();
    let done = FinishAllCamp {
        activity: activity.0,
        schedule: schedule.0,
        finished: is_finish_all_camp(&data.activity().slab, &detail.unwrap_or_default()),
    };

    let kind = WatcherTriggerType::ActivityChannellerSlabFinishAllCamp;
    watcher::report_with(world, player, kind, &done, finish_all_camp_step);
}

/// Official `tryCorrectProgress` to the verdict, once p0 is the activity and p1 its schedule.
fn finish_all_camp_step(config: &WatcherConfig, done: &FinishAllCamp) -> Option<Step> {
    let params = [config.param(0), config.param(1)];
    let wanted = [Some(done.activity), Some(done.schedule)];

    (params == wanted).then_some(Step::Set(u32::from(done.finished)))
}

/// Official `isFinishAllCamp`: every round but round 0 of every stage but stage 0 past its camps.
fn is_finish_all_camp(slab: &SlabTables, detail: &ChannellerSlabDetailBin) -> bool {
    for (stage_id, rounds) in stage_rounds(slab) {
        for (round_id, camps) in rounds {
            let index = active_index(detail, stage_id, round_id);
            let past = usize::try_from(index).is_ok_and(|index| index >= camps.len());
            if stage_id != 0 && round_id != 0 && !past {
                return false;
            }
        }
    }

    true
}

/// Official `toClient`; no detail without the activity's preview row, as official fails it.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let days = ScheduleDays {
        begin: record.begin,
        day: day_index(world, player, activity),
        rules: *world.resource::<DailyRules>(),
    };
    let saved = read_detail::<ChannellerSlabDetailBin>(world, player, activity)?;

    let data = world.resource::<GameData>().0.clone();
    let reads = WorldReads::of(world);
    let group_pos = |group: GroupId| (reads.group_pos)(world, group);
    let mut info = detail_info(&data.activity().slab, &saved, activity, &days, group_pos)?;
    info.buff_info = Some(crate::slab_buff::buff_info(world, player, &saved));

    Some(Detail::ChannelerSlabInfo(info))
}

fn detail_info(
    slab: &SlabTables,
    saved: &ChannellerSlabDetailBin,
    activity: ActivityId,
    days: &ScheduleDays,
    group_pos: impl Fn(GroupId) -> Option<Vec3>,
) -> Option<ChannelerSlabActivityDetailInfo> {
    let preview = slab.previews.get(activity.0)?;
    let loop_preview = slab.loop_previews.get(activity.0);
    let stay_end_day = preview.activity_stay_time.saturating_add(1);

    Some(ChannelerSlabActivityDetailInfo {
        loop_dungeon_stage_info: loop_preview
            .map(|loop_preview| loop_stage(slab, saved, loop_preview, days)),
        stage_list: stage_list(slab, saved, days, &group_pos),
        buff_info: Some(ChannelerSlabBuffInfo {
            buff_id_list: saved.buff_ids.clone(),
            ..ChannelerSlabBuffInfo::default()
        }),
        play_end_time: days.open_time(stay_end_day),
        ..ChannelerSlabActivityDetailInfo::default()
    })
}

/// Each stage a chapter row opens, with every round's camps in id order.
fn stage_list(
    slab: &SlabTables,
    saved: &ChannellerSlabDetailBin,
    days: &ScheduleDays,
    group_pos: &impl Fn(GroupId) -> Option<Vec3>,
) -> Vec<ChannelerSlabChallengeStage> {
    let mut stages = Vec::new();
    for (stage_id, rounds) in stage_rounds(slab) {
        let Some(chapter) = slab.chapters.get(stage_id) else {
            continue;
        };

        let mut challenge_list = Vec::new();
        for (round_id, camps) in rounds {
            challenge_list.push(ChannelerSlabChallenge {
                camp_list: camps
                    .into_iter()
                    .map(|camp| camp_info(camp, group_pos))
                    .collect(),
                active_camp_index: active_index(saved, stage_id, round_id),
                ..ChannelerSlabChallenge::default()
            });
        }

        stages.push(ChannelerSlabChallengeStage {
            challenge_list,
            open_time: days.open_time(chapter.open_day),
            stage_id,
            is_open: days.is_open(chapter.open_day),
            ..ChannelerSlabChallengeStage::default()
        });
    }

    stages
}

/// Official `stage_rounds_level_config_map`: camps by stage, then by round.
fn stage_rounds(slab: &SlabTables) -> BTreeMap<u32, BTreeMap<u32, Vec<&SlabCampRow>>> {
    let mut stages: BTreeMap<u32, BTreeMap<u32, Vec<&SlabCampRow>>> = BTreeMap::new();
    for camp in slab.camps.iter() {
        let rounds = stages.entry(camp.stage_id).or_default();
        rounds.entry(camp.wave_id).or_default().push(camp);
    }

    stages
}

/// Official leaves out the position of a group no scene block lists.
fn camp_info(
    camp: &SlabCampRow,
    group_pos: &impl Fn(GroupId) -> Option<Vec3>,
) -> ChannelerSlabCamp {
    ChannelerSlabCamp {
        pos: group_pos(camp.group_id).map(to_vector),
        reward_id: camp.reward_id.0,
        group_id: camp.group_id.0,
        ..ChannelerSlabCamp::default()
    }
}

/// Official `onPreStart` seeds each loop dungeon a difficulty row names; a settle keeps its best.
fn loop_stage(
    slab: &SlabTables,
    saved: &ChannellerSlabDetailBin,
    loop_preview: &SlabLoopPreviewRow,
    days: &ScheduleDays,
) -> ChannelerSlabLoopDungeonStageInfo {
    let mut dungeon_info_list = Vec::new();
    for dungeon in loop_dungeon_rows(slab) {
        let mut picks = saved.last_picks.iter();
        let picks = picks.find(|picks| picks.dungeon_index == dungeon.id);
        dungeon_info_list.push(ChannelerSlabLoopDungeonInfo {
            last_condition_id_list: picks
                .map(|picks| picks.condition_ids.clone())
                .unwrap_or_default(),
            dungeon_index: dungeon.id,
            score: saved.loop_scores.get(&dungeon.id).copied().unwrap_or(0),
            is_first_pass_reward_taken: saved.first_pass_taken.contains(&dungeon.id),
            open_time: days.open_time(dungeon.open_day),
            is_open: days.is_open(dungeon.open_day),
            ..ChannelerSlabLoopDungeonInfo::default()
        });
    }
    ChannelerSlabLoopDungeonStageInfo {
        dungeon_info_list,
        last_difficulty_id: saved.last_difficulty,
        taken_reward_index_list: saved.taken_score_rewards.clone(),
        is_open: days.is_open(loop_preview.open_day),
        open_time: days.open_time(loop_preview.open_day),
        ..ChannelerSlabLoopDungeonStageInfo::default()
    }
}

/// The loop dungeons a difficulty row names, by index.
fn loop_dungeon_rows(slab: &SlabTables) -> Vec<&SlabLoopDungeonRow> {
    let indices: BTreeSet<u32> = slab
        .loop_difficulties
        .iter()
        .map(|row| row.stage_id)
        .collect();
    indices
        .into_iter()
        .filter_map(|index| slab.loop_dungeons.get(index))
        .collect()
}

/// Official `getStageActiveCampGroups` of each open stage: a round past its camps gives none.
fn active_camp_groups(
    slab: &SlabTables,
    detail: &ChannellerSlabDetailBin,
    day: u32,
) -> Vec<GroupId> {
    let rounds: BTreeSet<(u32, u32)> = slab
        .camps
        .iter()
        .filter(|camp| camp.wave_id != 0)
        .map(|camp| (camp.stage_id, camp.wave_id))
        .collect();

    let mut groups = Vec::new();
    for (stage_id, round_id) in rounds {
        let chapter = slab.chapters.get(stage_id);
        if !chapter.is_some_and(|chapter| chapter.open_day <= day) {
            continue;
        }
        let index = active_index(detail, stage_id, round_id);
        if let Some(camp) = camp_at(slab, stage_id, round_id, index) {
            groups.push(camp.group_id);
        }
    }

    groups
}

/// Official moves the round's index one on, whichever of its camps was taken.
fn take_camp(
    slab: &SlabTables,
    detail: &mut ChannellerSlabDetailBin,
    camp: &SlabCampRow,
) -> Option<GroupId> {
    let (stage_id, round_id) = (camp.stage_id, camp.wave_id);
    let held = detail
        .rounds
        .iter_mut()
        .find(|round| round.stage_id == stage_id && round.round_id == round_id);
    let index = match held {
        Some(round) => {
            round.active_camp_index = round.active_camp_index.saturating_add(1);
            round.active_camp_index
        }
        None => {
            let round = SlabRoundBin {
                stage_id,
                round_id,
                active_camp_index: 1,
                ..SlabRoundBin::default()
            };
            detail.rounds.push(round);
            1
        }
    };

    camp_at(slab, stage_id, round_id, index).map(|camp| camp.group_id)
}

fn active_index(detail: &ChannellerSlabDetailBin, stage_id: u32, round_id: u32) -> u32 {
    let mut rounds = detail.rounds.iter();
    let round = rounds.find(|round| round.stage_id == stage_id && round.round_id == round_id);
    round.map_or(0, |round| round.active_camp_index)
}

/// Official `findLevelConfigByStageRoundCampIndex`: the round's camps in id order.
fn camp_at(slab: &SlabTables, stage_id: u32, round_id: u32, index: u32) -> Option<&SlabCampRow> {
    let index = usize::try_from(index).ok()?;
    let camps = slab.camps.iter();
    let mut round = camps.filter(|camp| camp.stage_id == stage_id && camp.wave_id == round_id);
    round.nth(index)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ActivityInfoNotify;

    use super::*;
    use crate::lifecycle::on_general_reward_taken;
    use crate::proto::SlabLoopPicksBin;
    use crate::record::CondState;
    use crate::testing::*;

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    fn unregistered(harness: &Harness) -> Vec<(Vec<GroupId>, GroupUnload)> {
        let unregistered = harness.caught().unregistered.iter();
        unregistered
            .map(|intent| (intent.groups.clone(), intent.unload))
            .collect()
    }

    fn clear(harness: &mut Harness) {
        let mut caught = harness.world.resource_mut::<Caught>();
        caught.registered.clear();
        caught.unregistered.clear();
    }

    fn take(harness: &mut Harness, group: GroupId, gadget: GadgetId) {
        on_general_reward_taken(&mut harness.world, UID, group, gadget);
        harness.settle();
    }

    fn rounds(harness: &Harness) -> Vec<SlabRoundBin> {
        let detail = read_detail::<ChannellerSlabDetailBin>(
            &harness.world,
            harness.player,
            ActivityId(SLAB),
        );
        detail.unwrap().rounds
    }

    fn days(day: u32) -> ScheduleDays {
        ScheduleDays {
            begin: BEGIN,
            day,
            rules: DailyRules::default(),
        }
    }

    fn slab_detail(saved: &ChannellerSlabDetailBin, day: u32) -> ChannelerSlabActivityDetailInfo {
        let tables = activity_tables();
        let detail = detail_info(&tables.slab, saved, ActivityId(SLAB), &days(day), |_| None);
        detail.unwrap()
    }

    fn open_time(open_day: u32) -> u32 {
        begin_secs_by_open_day(open_day, BEGIN, DailyRules::default())
    }

    #[test]
    fn the_detail_lists_each_stage_with_its_rounds_camps_and_active_index() {
        let tables = activity_tables();
        let saved = ChannellerSlabDetailBin {
            rounds: vec![SlabRoundBin {
                stage_id: 1,
                round_id: 1,
                active_camp_index: 1,
                ..SlabRoundBin::default()
            }],
            ..ChannellerSlabDetailBin::default()
        };
        let at = Vec3::new(1.0, 2.0, 3.0);
        let group_pos = |group: GroupId| (group == FIRST_CAMP_GROUP).then_some(at);

        let detail = detail_info(&tables.slab, &saved, ActivityId(SLAB), &days(1), group_pos);

        let detail = detail.unwrap();
        let stages: Vec<u32> = detail
            .stage_list
            .iter()
            .map(|stage| stage.stage_id)
            .collect();
        assert_eq!(stages, [1, 2]);
        let round = &detail.stage_list[0].challenge_list[0];
        let groups: Vec<u32> = round.camp_list.iter().map(|camp| camp.group_id).collect();
        assert_eq!(groups, [FIRST_CAMP_GROUP.0, SECOND_CAMP_GROUP.0]);
        assert_eq!(round.active_camp_index, 1);
        assert_eq!(round.camp_list[0].reward_id, 3_031_003);
        assert_eq!(round.camp_list[0].pos, Some(to_vector(at)));
        assert_eq!(round.camp_list[1].pos, None);
        let late_round = &detail.stage_list[1].challenge_list[0];
        assert_eq!(late_round.active_camp_index, 0);
    }

    #[test]
    fn stages_and_loop_dungeons_open_from_their_open_day() {
        let fresh = ChannellerSlabDetailBin::default();
        let open_flags = |day| {
            let detail = slab_detail(&fresh, day);
            let stages: Vec<bool> = detail
                .stage_list
                .iter()
                .map(|stage| stage.is_open)
                .collect();
            let loop_stage = detail.loop_dungeon_stage_info.unwrap();
            let dungeons = loop_stage.dungeon_info_list.iter();
            let dungeons: Vec<bool> = dungeons.map(|dungeon| dungeon.is_open).collect();
            (stages, loop_stage.is_open, dungeons)
        };

        assert_eq!(open_flags(1), (vec![true, false], false, vec![true, false]));
        assert_eq!(open_flags(3), (vec![true, true], true, vec![true, true]));
    }

    #[test]
    fn the_detail_shows_the_buffs_picks_and_first_pass() {
        let saved = ChannellerSlabDetailBin {
            buff_ids: vec![SLAB_BUFF],
            first_pass_taken: vec![LATE_LOOP_INDEX],
            last_picks: vec![SlabLoopPicksBin {
                dungeon_index: LOOP_INDEX,
                condition_ids: vec![SLAB_LIMIT],
                ..SlabLoopPicksBin::default()
            }],
            last_difficulty: NORMAL,
            ..ChannellerSlabDetailBin::default()
        };

        let detail = slab_detail(&saved, 3);

        assert_eq!(detail.buff_info.unwrap().buff_id_list, [SLAB_BUFF]);
        let loop_stage = detail.loop_dungeon_stage_info.unwrap();
        assert_eq!(loop_stage.last_difficulty_id, NORMAL);
        let dungeons = loop_stage.dungeon_info_list.iter();
        let shown: Vec<(u32, Vec<u32>, bool)> = dungeons
            .map(|dungeon| {
                let picks = dungeon.last_condition_id_list.clone();
                (
                    dungeon.dungeon_index,
                    picks,
                    dungeon.is_first_pass_reward_taken,
                )
            })
            .collect();
        let expected = [
            (LOOP_INDEX, vec![SLAB_LIMIT], false),
            (LATE_LOOP_INDEX, Vec::new(), true),
        ];
        assert_eq!(shown, expected);
    }

    #[test]
    fn open_times_and_the_play_end_fall_on_the_begin_of_their_days() {
        let detail = slab_detail(&ChannellerSlabDetailBin::default(), 1);

        assert_eq!(detail.stage_list[1].open_time, open_time(3));
        assert_eq!(detail.play_end_time, open_time(SLAB_STAY_DAYS + 1));
        let loop_stage = detail.loop_dungeon_stage_info.unwrap();
        assert_eq!(loop_stage.open_time, open_time(LOOP_STAGE_OPEN_DAY));
        let dungeons = loop_stage.dungeon_info_list.iter();
        let indices: Vec<u32> = dungeons.map(|dungeon| dungeon.dungeon_index).collect();
        assert_eq!(indices, [LOOP_INDEX, LATE_LOOP_INDEX]);
        assert_eq!(loop_stage.dungeon_info_list[1].open_time, open_time(3));
    }

    fn slab_infos(harness: &mut Harness) -> Vec<ChannelerSlabActivityDetailInfo> {
        let notifies = harness.sent_of::<ActivityInfoNotify>();
        let infos = notifies
            .into_iter()
            .filter_map(|notify| notify.activity_info)
            .filter(|info| info.activity_id == SLAB);
        let details = infos.filter_map(|info| match info.detail {
            Some(Detail::ChannelerSlabInfo(detail)) => Some(detail),
            _ => None,
        });
        details.collect()
    }

    #[test]
    fn days_open_something_only_when_a_listed_stage_or_loop_dungeon_opens_in_them() {
        let tables = activity_tables();
        let opens = |after, day| opens_between(&tables.slab, ActivityId(SLAB), after, day);

        assert!(opens(0, 1));
        assert!(!opens(1, 2));
        assert!(opens(2, LOOP_STAGE_OPEN_DAY));
        assert!(!opens(LOOP_STAGE_OPEN_DAY, 4));
        assert!(opens(1, 4));
    }

    #[test]
    fn a_daily_refresh_resends_the_slab_only_on_a_day_something_opens() {
        let mut harness = Harness::open(SLAB);

        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        let quiet_day = slab_infos(&mut harness);
        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        let opening_day = slab_infos(&mut harness);

        assert!(quiet_day.is_empty());
        assert!(!opening_day.is_empty());
    }

    #[test]
    fn a_refresh_crossing_several_days_resends_the_slab_when_a_skipped_day_opened_something() {
        let mut harness = Harness::open(SLAB);
        harness.advance_to(UnixMillis(BEGIN.0 + 3 * DAY_MS + 3_600_000));
        assert!(!slab_infos(&mut harness).is_empty());
    }

    #[test]
    fn a_slab_whose_calendar_entry_is_removed_keeps_its_opened_stages_open() {
        let mut harness = Harness::open(SLAB);
        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        harness.sent();

        harness.apply_next(Vec::new());

        let infos = slab_infos(&mut harness);
        let detail = infos.last().expect("the removal resends the slab info");
        let stages = detail.stage_list.iter();
        let open: Vec<bool> = stages.map(|stage| stage.is_open).collect();
        assert_eq!(open, [true, true]);
        assert!(detail.loop_dungeon_stage_info.as_ref().unwrap().is_open);
    }

    #[test]
    fn an_activity_without_a_slab_preview_row_has_no_detail() {
        let tables = activity_tables();
        let fresh = ChannellerSlabDetailBin::default();

        let detail = detail_info(&tables.slab, &fresh, ActivityId(OTHER), &days(1), |_| None);

        assert!(detail.is_none());
    }

    #[test]
    fn taking_a_camp_reward_resends_the_detail_at_the_rounds_next_camp() {
        let mut harness = Harness::open(SLAB);

        take(&mut harness, FIRST_CAMP_GROUP, CAMP_REWARD_GADGET);

        let notifies = harness.sent_of::<ActivityInfoNotify>();
        let mut infos = notifies
            .into_iter()
            .filter_map(|notify| notify.activity_info);
        let info = infos.find(|info| info.activity_id == SLAB).unwrap();
        let Some(Detail::ChannelerSlabInfo(detail)) = info.detail else {
            panic!("the slab info carries no slab detail");
        };
        assert_eq!(detail.stage_list[0].challenge_list[0].active_camp_index, 1);
    }

    #[test]
    fn active_camp_groups_take_each_open_rounds_active_camp() {
        let tables = activity_tables();
        let slab = &tables.slab;
        let fresh = ChannellerSlabDetailBin::default();
        let at = |active_camp_index| ChannellerSlabDetailBin {
            rounds: vec![SlabRoundBin {
                stage_id: 1,
                round_id: 1,
                active_camp_index,
                ..SlabRoundBin::default()
            }],
            ..ChannellerSlabDetailBin::default()
        };

        assert_eq!(active_camp_groups(slab, &fresh, 0), []);
        assert_eq!(active_camp_groups(slab, &fresh, 1), [FIRST_CAMP_GROUP]);
        assert_eq!(
            active_camp_groups(slab, &fresh, 3),
            [FIRST_CAMP_GROUP, CAMP_GROUP]
        );
        assert_eq!(
            active_camp_groups(slab, &at(1), 3),
            [SECOND_CAMP_GROUP, CAMP_GROUP]
        );
        assert_eq!(active_camp_groups(slab, &at(2), 3), [CAMP_GROUP]);
    }

    #[test]
    fn the_open_stages_register_their_first_camps_until_settle() {
        let mut harness = Harness::open(SLAB);
        assert_eq!(registered_groups(&harness), [FIRST_CAMP_GROUP]);

        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        let groups = registered_groups(&harness);
        assert_eq!(groups.last(), Some(&CAMP_GROUP));
        assert!(!groups.contains(&SECOND_CAMP_GROUP));

        harness.world.resource_mut::<Caught>().registered.clear();
        harness.relog();
        assert_eq!(registered_groups(&harness), [FIRST_CAMP_GROUP, CAMP_GROUP]);

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, [FIRST_CAMP_GROUP, CAMP_GROUP]);
    }

    #[test]
    fn taking_a_camp_reward_moves_the_round_to_its_next_camp() {
        let mut harness = Harness::open(SLAB);
        clear(&mut harness);

        take(&mut harness, FIRST_CAMP_GROUP, CAMP_REWARD_GADGET);

        let out_of_range = GroupUnload::WhenOutOfRange;
        assert_eq!(
            unregistered(&harness),
            [(vec![FIRST_CAMP_GROUP], out_of_range)]
        );
        assert_eq!(registered_groups(&harness), [SECOND_CAMP_GROUP]);
        clear(&mut harness);
        harness.relog();
        assert_eq!(registered_groups(&harness), [SECOND_CAMP_GROUP]);
    }

    #[test]
    fn the_last_camp_of_a_round_registers_nothing_and_stays_done_after_a_relog() {
        let mut harness = Harness::open(SLAB);
        take(&mut harness, FIRST_CAMP_GROUP, CAMP_REWARD_GADGET);
        clear(&mut harness);

        take(&mut harness, SECOND_CAMP_GROUP, CAMP_REWARD_GADGET);

        assert_eq!(unregistered(&harness).len(), 1);
        assert!(registered_groups(&harness).is_empty());
        assert_eq!(rounds(&harness)[0].active_camp_index, 2);
        harness.relog();
        assert!(registered_groups(&harness).is_empty());
    }

    #[test]
    fn the_finish_all_camp_watcher_completes_only_on_the_last_camp_of_the_last_stage() {
        let mut harness = Harness::open(SLAB);

        take(&mut harness, FIRST_CAMP_GROUP, CAMP_REWARD_GADGET);
        take(&mut harness, SECOND_CAMP_GROUP, CAMP_REWARD_GADGET);
        assert_eq!(harness.watcher_cur(SLAB_ALL_CAMP_WATCHER), 0);
        take(&mut harness, CAMP_GROUP, CAMP_REWARD_GADGET);

        assert_eq!(harness.watcher_cur(SLAB_ALL_CAMP_WATCHER), 1);
        assert_eq!(harness.watcher_cur(SLAB_OTHER_SCHEDULE_WATCHER), 0);
    }

    #[test]
    fn a_camp_take_rechecks_the_slab_conds_before_its_info() {
        let mut harness = Harness::open(SLAB);
        let tomorrow = UnixMillis(NOW.0 + DAY_MS);
        harness.world.resource_mut::<WallClock>().set(tomorrow);

        take(&mut harness, FIRST_CAMP_GROUP, CAMP_REWARD_GADGET);

        let sent = harness.sent();
        let kinds: Vec<MessageKind> = sent.iter().map(|packet| packet.kind()).collect();
        let at = |wanted| kinds.iter().position(|kind| *kind == wanted);
        let cond = at(MessageKind::ActivityCondStateChangeNotify);
        let info = at(MessageKind::ActivityInfoNotify);
        assert!(
            matches!((cond, info), (Some(cond), Some(info)) if cond < info),
            "{kinds:?}"
        );
        assert_eq!(
            harness.record(SLAB).conds_in(CondState::Met),
            [COND_SLAB_DAY_TWO]
        );
    }

    #[test]
    fn another_gadget_or_a_group_that_is_no_camp_moves_nothing() {
        let mut harness = Harness::open(SLAB);
        clear(&mut harness);

        take(&mut harness, FIRST_CAMP_GROUP, GadgetId(70_210_114));
        take(&mut harness, GroupId(1), CAMP_REWARD_GADGET);

        assert!(unregistered(&harness).is_empty());
        assert!(registered_groups(&harness).is_empty());
        assert!(rounds(&harness).is_empty());
    }
}
