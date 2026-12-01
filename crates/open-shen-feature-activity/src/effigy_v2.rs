//! Official `EffigyChallengeV2Activity`: its levels and the room's finish watchers.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    EffigyChallengeV2ChooseSkillReq, EffigyChallengeV2ChooseSkillRsp, EffigyChallengeV2DetailInfo,
    EffigyChallengeV2LevelData,
};
use open_shen_resources::{EffigyV2LevelRow, NewActivityType, WatcherTriggerType};
use open_shen_types::{DungeonId, Retcode};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::EffigyV2DetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_daily_refresh: send_info,
    detail,
    ..ActivityKind::base(NewActivityType::EffigyChallengeV2)
};

/// The gallery and difficulty a won room reports.
struct FinishedRoom {
    gallery_id: u32,
    difficulty: u32,
}

/// Official `onGallerySettleEvent`: the room's finish watchers, its difficulty and below.
pub fn room_finished(
    world: &mut World,
    player: Entity,
    dungeon: DungeonId,
    difficulty: u32,
    gallery_id: u32,
) {
    if opening_of_type(world, player, NewActivityType::EffigyChallengeV2).is_none() {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    if data
        .activity()
        .effigy
        .v2_level_of_dungeon(dungeon)
        .is_none()
    {
        return debug!("effigy V2 room {gallery_id} settled off a V2 level dungeon {dungeon}");
    }

    let room = FinishedRoom {
        gallery_id,
        difficulty,
    };
    let kind = WatcherTriggerType::EffigyChallengeV2FinishRoom;
    watcher::report_with(world, player, kind, &room, finish_room_step);
}

/// The skill a level's challenge mode takes.
#[derive(Clone, Copy, Debug)]
struct SkillChoice {
    level_id: u32,
    skill_no: u32,
}

/// Official `chooseEffigyChallengeSkill`; the reply names the pick once the content is open.
pub(crate) fn on_choose_skill(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EffigyChallengeV2ChooseSkillReq,
) -> EffigyChallengeV2ChooseSkillRsp {
    let refused = |retcode: Retcode| EffigyChallengeV2ChooseSkillRsp {
        retcode: retcode.0,
        ..EffigyChallengeV2ChooseSkillRsp::default()
    };
    let opening = opening_of_type(world, ctx.player, NewActivityType::EffigyChallengeV2);
    let Some((activity, schedule)) = opening else {
        return refused(Retcode::ACTIVITY_CLOSE);
    };
    let records = world.get::<Activities>(ctx.player);
    let record = records.and_then(|records| records.get(activity));
    if record.is_some_and(|record| record.content_closed) {
        return refused(Retcode::FAIL);
    }

    let choice = SkillChoice {
        level_id: req.level_id,
        skill_no: req.challenge_mode_skill_no,
    };
    let chosen = choose_skill(world, ctx.player, (activity, schedule), choice);
    if let Err(retcode) = chosen {
        debug!("{} cannot choose {choice:?}: {retcode:?}", ctx.uid);
    }

    EffigyChallengeV2ChooseSkillRsp {
        retcode: chosen.err().unwrap_or(Retcode::SUCC).0,
        level_id: req.level_id,
        challenge_mode_skill_no: req.challenge_mode_skill_no,
        ..EffigyChallengeV2ChooseSkillRsp::default()
    }
}

/// Official `isLevelOpen` reads the level record; `dayIndex` stands in, as in the detail.
fn choose_skill(
    world: &mut World,
    player: Entity,
    (activity, schedule): (ActivityId, ActivityScheduleId),
    choice: SkillChoice,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let level = data.activity().effigy.v2_levels.get(choice.level_id);
    let level = level.ok_or(Retcode::FAIL)?;
    if schedule_day_index(world, schedule).unwrap_or(0) < level.day_index {
        return Err(Retcode::FAIL);
    }
    if !level.challenge_skill_id_list.contains(&choice.skill_no) {
        return Err(Retcode::FAIL);
    }

    let mut saved = read_detail::<EffigyV2DetailBin>(world, player, activity).unwrap_or_default();
    saved.last_skills.insert(choice.level_id, choice.skill_no);
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);
    Ok(())
}

/// Official `toClient`: every level row, open from its `dayIndex` (079), with its last skill.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let schedule = world.get::<Activities>(player)?.get(activity)?.schedule_id;
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let saved = read_detail::<EffigyV2DetailBin>(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let level_data = |level: &EffigyV2LevelRow| EffigyChallengeV2LevelData {
        level_id: level.id,
        is_level_open: day >= level.day_index,
        challenge_mode_last_choose_skill_no: saved.last_skills.get(&level.id).copied().unwrap_or(0),
        ..EffigyChallengeV2LevelData::default()
    };
    let level_data_list = data
        .activity()
        .effigy
        .v2_levels
        .iter()
        .map(level_data)
        .collect();

    Some(Detail::EffigyChallengeInfo(EffigyChallengeV2DetailInfo {
        level_data_list,
        ..EffigyChallengeV2DetailInfo::default()
    }))
}

/// Official `EffigyChallengeV2FinishRoomWatcher`: `param[0]` the gallery, `param[1]` the least.
fn finish_room_step(config: &WatcherConfig, room: &FinishedRoom) -> Option<Step> {
    let gallery = config.param(0) == Some(room.gallery_id);
    let hard_enough = room.difficulty >= config.param(1).unwrap_or(0);
    (gallery && hard_enough).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn finish(harness: &mut Harness, dungeon: DungeonId, difficulty: u32) {
        let player = harness.player;
        room_finished(
            &mut harness.world,
            player,
            dungeon,
            difficulty,
            V2_ROOM_GALLERY,
        );
        harness.settle();
    }

    #[test]
    fn a_finished_room_moves_its_watchers_up_to_its_difficulty() {
        let mut harness = Harness::open(EFFIGY_V2);

        finish(&mut harness, V2_NORMAL_DUNGEON, 0);
        assert_eq!(
            (
                harness.watcher_cur(V2_ROOM_WATCHER),
                harness.watcher_cur(V2_HARD_ROOM_WATCHER)
            ),
            (1, 0)
        );
        finish(&mut harness, V2_CHALLENGE_DUNGEON, HARD);

        assert_eq!(harness.watcher_cur(V2_HARD_ROOM_WATCHER), 1);
    }

    #[test]
    fn a_room_off_a_v2_level_dungeon_moves_nothing() {
        let mut harness = Harness::open(EFFIGY_V2);

        finish(&mut harness, EFFIGY_DUNGEON, HARD);

        assert_eq!(harness.watcher_cur(V2_HARD_ROOM_WATCHER), 0);
    }

    fn choose(
        harness: &mut Harness,
        level_id: u32,
        skill_no: u32,
    ) -> EffigyChallengeV2ChooseSkillRsp {
        let req = EffigyChallengeV2ChooseSkillReq {
            level_id,
            challenge_mode_skill_no: skill_no,
            ..EffigyChallengeV2ChooseSkillReq::default()
        };
        harness.request(req.into())
    }

    fn last_skills(harness: &Harness) -> Vec<(u32, u32)> {
        let info = activity_info(&harness.world, harness.player, ActivityId(EFFIGY_V2));
        let Some(Detail::EffigyChallengeInfo(detail)) = info.unwrap().detail else {
            panic!("no effigy challenge V2 detail");
        };
        let levels = detail.level_data_list.iter();
        let levels =
            levels.map(|level| (level.level_id, level.challenge_mode_last_choose_skill_no));
        levels.collect()
    }

    #[test]
    fn a_skill_of_an_open_level_is_kept_as_its_last_and_resends_the_info() {
        let mut harness = Harness::open(EFFIGY_V2);

        let rsp = choose(&mut harness, V2_LEVEL, V2_SKILL);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.level_id, rsp.challenge_mode_skill_no),
            (V2_LEVEL, V2_SKILL)
        );
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        harness.relog();
        assert_eq!(
            last_skills(&harness),
            [(V2_LEVEL, V2_SKILL), (V2_LATE_LEVEL, 0)]
        );
    }

    #[test]
    fn a_skill_of_a_closed_or_unknown_level_or_off_its_list_is_refused_with_the_pick_echoed() {
        let mut harness = Harness::open(EFFIGY_V2);
        let fail = Retcode::FAIL.0;

        let late = choose(&mut harness, V2_LATE_LEVEL, V2_SKILL);
        let unknown = choose(&mut harness, 404, V2_SKILL);
        let unlisted = choose(&mut harness, V2_LEVEL, V2_SKILL + 1);

        let answers = [late, unknown, unlisted].map(|rsp| (rsp.retcode, rsp.level_id));
        assert_eq!(
            answers,
            [(fail, V2_LATE_LEVEL), (fail, 404), (fail, V2_LEVEL)]
        );
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert_eq!(last_skills(&harness), [(V2_LEVEL, 0), (V2_LATE_LEVEL, 0)]);
    }

    #[test]
    fn a_skill_without_the_open_content_echoes_nothing() {
        let mut closed = Harness::new();
        let mut harness = Harness::open(EFFIGY_V2);
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(EFFIGY_V2)).unwrap();
        record.content_closed = true;

        let no_effigy = choose(&mut closed, V2_LEVEL, V2_SKILL);
        let content_closed = choose(&mut harness, V2_LEVEL, V2_SKILL);

        assert_eq!(no_effigy.retcode, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(content_closed.retcode, Retcode::FAIL.0);
        let echoes =
            [no_effigy, content_closed].map(|rsp| (rsp.level_id, rsp.challenge_mode_skill_no));
        assert_eq!(echoes, [(0, 0), (0, 0)]);
    }

    #[test]
    fn the_detail_lists_every_level_open_from_its_day() {
        let harness = Harness::open(EFFIGY_V2);
        let info = activity_info(&harness.world, harness.player, ActivityId(EFFIGY_V2));

        let Some(Detail::EffigyChallengeInfo(detail)) = info.unwrap().detail else {
            panic!("no effigy challenge V2 detail");
        };
        let levels: Vec<(u32, bool, u32)> = detail
            .level_data_list
            .iter()
            .map(|level| (level.level_id, level.is_level_open, level.best_cost_time))
            .collect();
        assert_eq!(levels, [(V2_LEVEL, true, 0), (V2_LATE_LEVEL, false, 0)]);
    }
}
