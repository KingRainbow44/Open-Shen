//! Official `TrialAvatarActivity`: the trial dungeons, their first passes and first pass rewards.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::TrialId;
use open_shen_player_core::avatar::trial::{TrialGrant, taken_by_another};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, TrialAvatarActivityDetailInfo, TrialAvatarActivityRewardDetailInfo,
    TrialAvatarFirstPassDungeonNotify,
};
use open_shen_resources::{NewActivityType, ResourcePack, TypeName, reward};
use open_shen_types::{DungeonId, ItemLimitType, Retcode, Uid};
use tracing::{debug, warn};

use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::kind::ActivityKind;
use crate::proto::TrialAvatarDetailBin;
use crate::record::{Activities, read_detail, write_detail};

const GRANT: TrialGrant = TrialGrant::TrialAvatarActivity;

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::TrialAvatar)
};

/// Official `onEnterTrialAvatarActivityDungeonReq`'s checks; `owner` is the world's.
pub fn start_trial_avatar(
    world: &World,
    player: Entity,
    owner: Uid,
    activity: ActivityId,
    index: u32,
) -> Result<DungeonStart, Retcode> {
    let schedule = opening_schedule(world, player, activity).ok_or(Retcode::ACTIVITY_CLOSE)?;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    let data = world.resource::<GameData>().0.clone();
    if !is_trial_avatar_activity(&data, activity) {
        return Err(Retcode::FAIL);
    }
    let tables = &data.activity().trial_avatar;
    tables.reward(schedule.0, index).ok_or(Retcode::FAIL)?;
    let trial = tables.trials.get(index).ok_or(Retcode::FAIL)?;
    let lent = lent_trials(&data, index).ok_or(Retcode::FAIL)?;
    // Official's scene entry fails when another trial, a quest's, holds a lent avatar.
    let taken = |trial_id: &TrialId| taken_by_another(world, player, *trial_id, GRANT);
    if lent.iter().any(taken) {
        return Err(Retcode::FAIL);
    }

    Ok(DungeonStart {
        dungeon_id: trial.dungeon_id,
        context: ActivityDungeon::TrialAvatar { index },
        revise_level: None,
    })
}

/// Official settle callback: `None` without an opening activity, the index only on a first pass.
pub fn first_pass(
    world: &mut World,
    player: Entity,
    dungeon: DungeonId,
) -> Option<TrialAvatarFirstPassDungeonNotify> {
    let (activity, schedule) = opening_of_type(world, player, NewActivityType::TrialAvatar)?;
    let mut notify = TrialAvatarFirstPassDungeonNotify::default();
    let data = world.resource::<GameData>().0.clone();
    if !is_trial_dungeon(&data, dungeon) {
        warn!("trial avatar first pass asked of dungeon {dungeon}, which is no trial dungeon");
        return Some(notify);
    }
    let tables = &data.activity().trial_avatar;
    let index = tables.index_of_dungeon(dungeon);
    let Some(index) = index.filter(|&index| tables.reward(schedule.0, index).is_some()) else {
        debug!("dungeon {dungeon} is no trial of schedule {}", schedule.0);
        return Some(notify);
    };

    let mut detail = read_detail::<TrialAvatarDetailBin>(world, player, activity)?;
    if !detail.passed.contains(&index) {
        detail.passed.push(index);
        write_detail(world, player, activity, &detail);
        notify.trial_avatar_index_id = index;
    }

    Some(notify)
}

/// Official finds the request's activity by id alone; a schedule of another type has no rewards.
fn is_trial_avatar_activity(data: &ResourcePack, activity: ActivityId) -> bool {
    let row = data.activity().activities.get(activity.0);
    row.is_some_and(|row| row.activity_type == TypeName::Known(NewActivityType::TrialAvatar))
}

/// Official `isTrialAvatarActivityDungeon`.
pub fn is_trial_dungeon(data: &ResourcePack, dungeon: DungeonId) -> bool {
    let row = data.dungeon().dungeons.get(dungeon);
    row.is_some_and(|row| {
        row.dungeon_type == "DUNGEON_ACTIVITY" && row.play_type == "DUNGEON_PLAY_TYPE_TRIAL_AVATAR"
    })
}

/// Official `onReceivedTrialAvatarActivityRewardReq`; the activity id for the reply.
pub fn receive_reward(
    world: &mut World,
    player: Entity,
    owner: Uid,
    index: u32,
) -> Result<ActivityId, Retcode> {
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    let opening = opening_of_type(world, player, NewActivityType::TrialAvatar);
    let (activity, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let mut detail =
        read_detail::<TrialAvatarDetailBin>(world, player, activity).unwrap_or_default();
    if !indexes(&data, schedule).contains(&index)
        || !detail.passed.contains(&index)
        || detail.received.contains(&index)
    {
        return Err(Retcode::FAIL);
    }
    let reward_id = data.activity().trial_avatar.reward(schedule.0, index);
    let reward_id = reward_id.ok_or(Retcode::FAIL)?;

    let items = reward::items(&data, reward_id).map_err(|error| {
        warn!("trial avatar index {index} refused, its reward does not resolve: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::TRIAL_AVATAR_ACTIVITY_FIRST_PASS_REWARD,
        ItemLimitType::ACTIVITY_TRIAL_AVATAR,
    );
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    detail.received.push(index);
    write_detail(world, player, activity, &detail);

    Ok(activity)
}

/// Official `receive_reward_map_`'s keys: the schedule row's nonzero indexes, in row order.
fn indexes(data: &ResourcePack, schedule: ActivityScheduleId) -> Vec<u32> {
    let row = data.activity().trial_avatar.schedules.get(schedule.0);
    let listed = row.map_or(&[][..], |row| &row.avatar_index_id_list[..]);

    listed.iter().copied().filter(|&index| index != 0).collect()
}

/// Official `findBaseActivity` then `isOpening`: the record's schedule.
fn opening_schedule(
    world: &World,
    player: Entity,
    activity: ActivityId,
) -> Option<ActivityScheduleId> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let now = world.resource::<WallClock>().now();

    record.is_opening(now).then_some(record.schedule_id)
}

/// The index's battle trial ids, its `trialAvatarId` first as official's appearing avatar.
pub fn lent_trials(data: &ResourcePack, index: u32) -> Option<Vec<TrialId>> {
    let trial = data.activity().trial_avatar.trials.get(index)?;
    let mut trials = trial.battle_avatars()?;
    if let Some(place) = trials.iter().position(|&id| id == trial.trial_avatar_id) {
        trials[..=place].rotate_right(1);
    }

    Some(trials.into_iter().map(TrialId).collect())
}

/// Official `toClient`: each index of the schedule row with the reward at its place.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = read_detail::<TrialAvatarDetailBin>(world, player, activity)?;
    let schedule = world.get::<Activities>(player)?.get(activity)?.schedule_id;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().trial_avatar.schedules.get(schedule.0)?;

    let mut reward_info_list = Vec::new();
    for (place, &index) in row.avatar_index_id_list.iter().enumerate() {
        if index == 0 {
            continue;
        }
        let reward_id = row.reward_id_list.get(place).map_or(0, |reward| reward.0);
        let passed_dungeon = record.passed.contains(&index);
        let received_reward = record.received.contains(&index);
        reward_info_list.push(TrialAvatarActivityRewardDetailInfo {
            trial_avatar_index_id: index,
            reward_id,
            passed_dungeon,
            received_reward,
            is_can_take_reward: passed_dungeon && !received_reward,
            ..TrialAvatarActivityRewardDetailInfo::default()
        });
    }

    Some(Detail::TrialAvatarInfo(TrialAvatarActivityDetailInfo {
        reward_info_list,
        ..TrialAvatarActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_protobuf::Message;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    const STRANGER: Uid = Uid(20_002);

    fn won(harness: &mut Harness, dungeon: DungeonId) -> Option<TrialAvatarFirstPassDungeonNotify> {
        let player = harness.player;
        let notify = first_pass(&mut harness.world, player, dungeon);
        harness.settle();
        notify
    }

    fn claim(harness: &mut Harness, owner: Uid, index: u32) -> Result<ActivityId, Retcode> {
        let player = harness.player;
        let claimed = receive_reward(&mut harness.world, player, owner, index);
        harness.settle();
        claimed
    }

    fn start(
        harness: &Harness,
        owner: Uid,
        activity: u32,
        index: u32,
    ) -> Result<DungeonStart, Retcode> {
        let activity = ActivityId(activity);
        start_trial_avatar(&harness.world, harness.player, owner, activity, index)
    }

    fn record(harness: &Harness) -> TrialAvatarDetailBin {
        let detail = harness.record(TRIAL_AVATAR).detail;
        TrialAvatarDetailBin::decode(&detail[..]).unwrap()
    }

    fn rewards(harness: &Harness) -> Vec<TrialAvatarActivityRewardDetailInfo> {
        let info = detail(&harness.world, harness.player, ActivityId(TRIAL_AVATAR));
        let Some(Detail::TrialAvatarInfo(info)) = info else {
            panic!("not a trial avatar detail: {info:?}");
        };
        info.reward_info_list
    }

    fn notify(index: u32) -> TrialAvatarFirstPassDungeonNotify {
        TrialAvatarFirstPassDungeonNotify {
            trial_avatar_index_id: index,
            ..TrialAvatarFirstPassDungeonNotify::default()
        }
    }

    #[test]
    fn the_detail_lists_each_index_with_its_reward_and_state() {
        let mut harness = Harness::open(TRIAL_AVATAR);
        let [first, second] = TRIAL_INDEXES;

        won(&mut harness, TRIAL_DUNGEONS[0]);
        claim(&mut harness, UID, first).unwrap();
        won(&mut harness, TRIAL_DUNGEONS[1]);

        let row = |trial_avatar_index_id, reward_id, passed_dungeon, received_reward| {
            TrialAvatarActivityRewardDetailInfo {
                trial_avatar_index_id,
                reward_id,
                passed_dungeon,
                received_reward,
                is_can_take_reward: passed_dungeon && !received_reward,
                ..TrialAvatarActivityRewardDetailInfo::default()
            }
        };
        let expected = [
            row(first, 50_002, true, true),
            row(second, 50_001, true, false),
        ];
        assert!(!expected[0].is_can_take_reward);
        assert!(expected[1].is_can_take_reward);
        assert_eq!(rewards(&harness), expected);
    }

    #[test]
    fn a_start_needs_the_opening_activity_the_owners_world_and_a_known_index() {
        let harness = Harness::open(TRIAL_AVATAR);
        let mut closed = Harness::open(TRIAL_AVATAR);
        closed.advance_to(UnixMillis(BEGIN.0 + 31 * DAY_MS));
        let first = TRIAL_INDEXES[0];

        let started = start(&harness, UID, TRIAL_AVATAR, first).unwrap();

        let expected = DungeonStart {
            dungeon_id: TRIAL_DUNGEONS[0],
            context: ActivityDungeon::TrialAvatar { index: first },
            revise_level: None,
        };
        assert_eq!(started, expected);
        assert!(closed.records().get(ActivityId(TRIAL_AVATAR)).is_some());
        assert_eq!(
            start(&closed, UID, TRIAL_AVATAR, first),
            Err(Retcode::ACTIVITY_CLOSE)
        );
        assert_eq!(
            start(&harness, STRANGER, TRIAL_AVATAR, first),
            Err(Retcode::NOT_IN_SELF_SCENE)
        );
        assert_eq!(
            start(&harness, UID, TRIAL_AVATAR, TRIAL_OTHER_INDEX),
            Err(Retcode::FAIL)
        );
        assert_eq!(start(&harness, UID, TRIAL_AVATAR, 0), Err(Retcode::FAIL));
    }

    #[test]
    fn a_start_refuses_an_index_whose_lent_team_cannot_be_read() {
        let harness = Harness::open(TRIAL_AVATAR);

        let started = start(&harness, UID, TRIAL_AVATAR, TRIAL_INDEXES[1]);

        assert_eq!(started, Err(Retcode::FAIL));
    }

    #[test]
    fn a_start_refuses_an_opening_activity_of_another_type() {
        let irodori = Harness::open(IRODORI);

        let started = start(&irodori, UID, IRODORI, TRIAL_INDEXES[0]);

        assert_eq!(started, Err(Retcode::FAIL));
    }

    #[test]
    fn a_won_dungeon_marks_its_index_passed_once() {
        let mut harness = Harness::open(TRIAL_AVATAR);

        let first = won(&mut harness, TRIAL_DUNGEONS[0]);
        let again = won(&mut harness, TRIAL_DUNGEONS[0]);

        assert_eq!(first, Some(notify(TRIAL_INDEXES[0])));
        assert_eq!(again, Some(notify(0)));
        assert_eq!(record(&harness).passed, [TRIAL_INDEXES[0]]);
    }

    #[test]
    fn a_dungeon_of_no_index_or_a_closed_activity_marks_nothing() {
        let mut harness = Harness::open(TRIAL_AVATAR);
        let mut closed = Harness::open(IRODORI);

        assert_eq!(won(&mut closed, TRIAL_DUNGEONS[0]), None);
        assert_eq!(won(&mut harness, TRIAL_OTHER_DUNGEON), Some(notify(0)));
        assert_eq!(won(&mut harness, DungeonId(5300)), Some(notify(0)));
        assert!(record(&harness).passed.is_empty());
    }

    #[test]
    fn a_passed_index_pays_its_reward_once() {
        let mut harness = Harness::open(TRIAL_AVATAR);
        let index = TRIAL_INDEXES[0];
        won(&mut harness, TRIAL_DUNGEONS[0]);

        let claimed = claim(&mut harness, UID, index);
        let gems = harness.count(GEM);
        let again = claim(&mut harness, UID, index);

        assert_eq!(claimed, Ok(ActivityId(TRIAL_AVATAR)));
        assert_eq!(gems, 5);
        assert_eq!(again, Err(Retcode::FAIL));
        assert_eq!(harness.count(GEM), 5);
        assert_eq!(record(&harness).received, [index]);
    }

    #[test]
    fn a_wrong_or_unpassed_index_is_refused() {
        let mut harness = Harness::open(TRIAL_AVATAR);
        let mut closed = Harness::open(IRODORI);
        won(&mut harness, TRIAL_DUNGEONS[0]);

        assert_eq!(
            claim(&mut harness, UID, TRIAL_INDEXES[1]),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            claim(&mut harness, UID, TRIAL_OTHER_INDEX),
            Err(Retcode::FAIL)
        );
        assert_eq!(claim(&mut harness, UID, 0), Err(Retcode::FAIL));
        let stranger = claim(&mut harness, STRANGER, TRIAL_INDEXES[0]);
        assert_eq!(stranger, Err(Retcode::NOT_IN_SELF_SCENE));
        let closed_claim = claim(&mut closed, UID, TRIAL_INDEXES[0]);
        assert_eq!(closed_claim, Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(harness.count(GEM), 0);
        assert!(record(&harness).received.is_empty());
    }

    #[test]
    fn the_lent_team_leads_with_the_rows_trial_avatar() {
        let data = test_pack();
        let team = TRIAL_TEAM.map(TrialId);

        assert_eq!(lent_trials(&data, TRIAL_INDEXES[0]), Some(team.to_vec()));
        assert_eq!(lent_trials(&data, TRIAL_INDEXES[1]), None);
        assert_eq!(lent_trials(&data, 9), None);
    }
}
