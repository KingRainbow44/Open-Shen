//! Official `RogueDiaryRuntimeMgr` past the start: draws, the entry, rooms, rounds, repair, settle.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{
    ActivityDungeonAvatar, RogueDiaryAvatar, RogueDiaryAvatarDisableStatus,
    RogueDiaryCoinAddNotify, RogueDiaryDungeonInfoNotify, RogueDiaryDungeonSettleNotify,
    RogueDiaryRepairInfoNotify, RogueDiaryRoomInfo, RogueDiaryTiredAvatarNotify,
};
use open_shen_resources::{
    NewActivityType, ResourcePack, RogueDiaryBuffType, RogueDiaryResourceType, RogueDiaryRoomPools,
    RogueDiaryStageRow, RogueDiaryTiredType, WatcherTriggerType,
};
use open_shen_types::{AvatarId, Retcode};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::proto::{
    RogueDiaryAvatarBin, RogueDiaryAvatarKeyBin, RogueDiaryDetailBin, RogueDiaryProgressBin,
    RogueDiaryRoomPairBin,
};
use crate::record::{read_detail, write_detail};

const MAX_TEAM_AVATARS: usize = 4;

/// Official's runtime-only fields; present while the run's dungeon is loaded, never saved.
#[derive(Component, Clone, Debug, Default)]
pub struct RogueDiaryRuntime {
    group_vec: Vec<u32>,
    group_index: usize,
    cur_room: u32,
    is_room_fighting: bool,
    is_select_room_hard: bool,
    room_start_s: u64,
    cur_round_coin: u32,
    cur_round_time: u32,
    is_settle: bool,
}

/// Official `createProgress` past the first dungeon: the first draw and the first round's rooms.
pub(crate) fn fill_new_progress(world: &mut World, progress: &mut RogueDiaryProgressBin) {
    let data = world.resource::<GameData>().0.clone();
    let Some(stage) = data
        .activity()
        .roguelike
        .diary_stages
        .get(progress.stage_id)
    else {
        return;
    };

    progress.optional_cards = draw_cards(world, &data, stage, &progress.chosen_cards);
    progress.rooms = draw_rooms(world, &data, progress.dungeon_id, 0);
}

/// Official `notifyRepairInfo` outside a resumed repair.
pub(crate) fn send_repair_info(
    world: &mut World,
    player: Entity,
    progress: &RogueDiaryProgressBin,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(stage) = data
        .activity()
        .roguelike
        .diary_stages
        .get(progress.stage_id)
    else {
        return;
    };
    let (trial_avatar_list, avatar_list) = if progress.is_have_enter_dungeon {
        let (trials, formal): (Vec<_>, Vec<_>) = progress.avatars.iter().partition(is_trial);
        (avatar_list(&trials), avatar_list(&formal))
    } else {
        let trials = stage
            .trial_avatar_list
            .iter()
            .map(|&id| fresh_avatar(id, true));
        let formal = avatar::ids(world, player).into_iter();
        let formal = formal.map(|avatar_id| fresh_avatar(avatar_id.0, false));
        (trials.collect(), formal.collect())
    };

    let notify = RogueDiaryRepairInfoNotify {
        stage_id: progress.stage_id,
        rand_card_list: progress.optional_cards.clone(),
        chosen_card_list: progress.chosen_cards.clone(),
        trial_avatar_list,
        avatar_list,
        room_list: room_list(&data, progress),
        ..RogueDiaryRepairInfoNotify::default()
    };
    crate::send_to(world, player, notify);
}

/// Official `enterRogueDiaryDungeon` up to the dungeon's creation; the dungeon id is the seam's.
pub fn enter_dungeon(
    world: &mut World,
    player: Entity,
    cards: &[u32],
    team: &[RogueDiaryAvatar],
) -> Result<u32, Retcode> {
    let mut diary = Diary::open(world, player)?;
    if world.get::<RogueDiaryRuntime>(player).is_some() {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    if progress.is_have_enter_dungeon {
        return Err(Retcode::FAIL);
    }
    let stage = data
        .activity()
        .roguelike
        .diary_stages
        .get(progress.stage_id);
    let stage = stage.ok_or(Retcode::FAIL)?;
    if cards.len() > count(stage.chosen_card_count) || !distinct(cards) {
        return Err(Retcode::FAIL);
    }
    if cards
        .iter()
        .any(|card| !progress.optional_cards.contains(card))
    {
        return Err(Retcode::FAIL);
    }
    let onstage = entry_team(world, player, &data, stage, team)?;

    progress.is_have_enter_dungeon = true;
    progress.resume_optional_cards = std::mem::take(&mut progress.optional_cards);
    progress.resume_chosen_cards = std::mem::replace(&mut progress.chosen_cards, cards.to_vec());
    progress.onstage = onstage;
    progress.avatars = run_avatars(world, player, stage);
    let dungeon_id = progress.dungeon_id;
    diary.save(world, player);

    Ok(dungeon_id)
}

/// Official `loadRogueDungeon` for the progress's own dungeon, once the player stands in it.
pub fn on_dungeon_loaded(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let mut diary = Diary::open(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    if !progress.is_have_enter_dungeon || world.get::<RogueDiaryRuntime>(player).is_some() {
        return Err(Retcode::FAIL);
    }
    let dungeon = data
        .activity()
        .rogue_diary
        .dungeons
        .get(progress.dungeon_id);
    let dungeon = dungeon.ok_or(Retcode::FAIL)?;

    let mut runtime = RogueDiaryRuntime {
        group_vec: dungeon.group_list.clone(),
        ..RogueDiaryRuntime::default()
    };
    let is_new_record = if progress.cur_round == 0 {
        step(&data, &mut diary.detail, &mut runtime)
    } else {
        resume_room(&data, progress, &mut runtime);
        false
    };
    diary.save(world, player);
    world.entity_mut(player).insert(runtime);
    if is_new_record {
        send_info(world, player, diary.activity);
    }
    send_dungeon_info(world, player);

    Ok(())
}

/// Official `onLeaveScene`; the seam owes it on logout and disconnect too, the settle isn't saved.
pub fn on_dungeon_left(world: &mut World, player: Entity) {
    let Some(runtime) = world.entity_mut(player).take::<RogueDiaryRuntime>() else {
        return;
    };
    let Ok(mut diary) = Diary::open(world, player) else {
        return;
    };
    if runtime.is_settle {
        diary.detail.progress = None;
        diary.save(world, player);
    }

    send_info(world, player, diary.activity);
}

/// Official `startSingleRoom`.
pub fn start_room(world: &mut World, player: Entity, is_select_hard: bool) -> Result<(), Retcode> {
    let diary = Diary::open(world, player)?;
    let progress = diary.detail.progress.as_ref().ok_or(Retcode::FAIL)?;
    let now_s = world.resource::<WallClock>().now().as_secs();
    let mut runtime = world
        .get_mut::<RogueDiaryRuntime>(player)
        .ok_or(Retcode::FAIL)?;
    if runtime.is_settle || runtime.is_room_fighting || progress.is_round_fight_finished {
        return Err(Retcode::FAIL);
    }
    let room = room_index(runtime.cur_room).and_then(|index| progress.rooms.get(index));
    let can_hard = room.is_some_and(|room| room.is_can_hard);
    if is_select_hard && !can_hard {
        return Err(Retcode::FAIL);
    }

    runtime.is_room_fighting = true;
    runtime.is_select_room_hard = is_select_hard;
    runtime.room_start_s = now_s;
    Ok(())
}

/// Official `finishSingleRoom`, as `FinishRogueDiaryDungeonSingleRoom` calls it.
pub fn finish_room(
    world: &mut World,
    player: Entity,
    group_id: u32,
    is_fail: bool,
) -> Result<(), Retcode> {
    let mut diary = Diary::open(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let now_s = world.resource::<WallClock>().now().as_secs();
    let mut runtime = world
        .get::<RogueDiaryRuntime>(player)
        .cloned()
        .ok_or(Retcode::FAIL)?;
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    let is_current = runtime.group_vec.get(runtime.group_index) == Some(&group_id);
    if !is_current || !runtime.is_room_fighting || progress.is_round_fight_finished {
        return Err(Retcode::FAIL);
    }
    if runtime.is_settle {
        return Err(Retcode::FAIL);
    }
    if is_fail {
        clear_room(&mut runtime);
        world.entity_mut(player).insert(runtime);
        return Ok(());
    }

    let coins = room_coins(&data, progress, &runtime);
    let seconds = now_s.saturating_sub(runtime.room_start_s);
    runtime.cur_round_time += u32::try_from(seconds).unwrap_or(u32::MAX);
    runtime.cur_round_coin += coins;
    clear_room(&mut runtime);
    crate::send_to(
        world,
        player,
        RogueDiaryCoinAddNotify {
            num: coins,
            ..Default::default()
        },
    );

    let place = Place::of(&data, progress, &runtime);
    let is_stage_end = place.is_stage_final_room();
    let is_round_end = !is_stage_end && place.is_round_final_room();
    if is_stage_end || is_round_end {
        finish_round(progress, &mut runtime);
    } else {
        step(&data, &mut diary.detail, &mut runtime);
    }
    let round = place.corrected_round();

    if is_round_end {
        let reached = (place.stage_id, place.difficulty, round);
        let kind = WatcherTriggerType::FinishRogueDiaryStageRound;
        diary.save(world, player);
        world.entity_mut(player).insert(runtime.clone());
        watcher::report_with(world, player, kind, &reached, round_step);
        diary = Diary::open(world, player)?;
    }
    if is_stage_end {
        settle(world, player, &mut diary, &mut runtime, round);
    }

    diary.save(world, player);
    world.entity_mut(player).insert(runtime);
    if !is_stage_end {
        send_dungeon_info(world, player);
    }
    Ok(())
}

/// Official `getRepairInfo` outside a resumed repair.
pub fn repair_info(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let mut diary = Diary::open(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let runtime = world
        .get::<RogueDiaryRuntime>(player)
        .cloned()
        .ok_or(Retcode::FAIL)?;
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    check_can_repair(&data, progress, &runtime)?;
    let stage = data
        .activity()
        .roguelike
        .diary_stages
        .get(progress.stage_id);
    let stage = stage.ok_or(Retcode::FAIL)?;

    if !progress.is_repair_drawn {
        let (dungeon_id, round_index) = Place::of(&data, progress, &runtime).next_round();
        progress.rooms = draw_rooms(world, &data, dungeon_id, round_index);
        let tired = tire_team(world, stage, progress);
        progress.optional_cards = draw_cards(world, &data, stage, &progress.chosen_cards);
        progress.is_repair_drawn = true;
        crate::send_to(world, player, tired);
    } else {
        let tired = tired_info(stage, progress);
        crate::send_to(world, player, tired);
    }
    let progress = progress.clone();
    diary.save(world, player);
    send_dungeon_info(world, player);
    send_repair_info(world, player, &progress);

    Ok(())
}

/// Official `reserveRogueDiaryAvatar`: the kept avatars stay fresh, the rest of the team tires.
pub fn reserve_avatars(
    world: &mut World,
    player: Entity,
    kept: &[RogueDiaryAvatar],
) -> Result<(), Retcode> {
    let mut diary = Diary::open(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let runtime = world
        .get::<RogueDiaryRuntime>(player)
        .cloned()
        .ok_or(Retcode::FAIL)?;
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    check_can_repair(&data, progress, &runtime)?;
    let stage = data
        .activity()
        .roguelike
        .diary_stages
        .get(progress.stage_id);
    let stage = stage.ok_or(Retcode::FAIL)?;

    let reserve_count = count(stage.tired_reserve_avatar_count);
    if progress.onstage.len() > reserve_count {
        if progress.optional_tired.is_empty() || kept.len() != reserve_count {
            return Err(Retcode::FAIL);
        }
        let mut kept_keys = BTreeSet::new();
        for member in kept {
            let key = member_key(member);
            let optional = progress.optional_tired.contains(&key);
            if !optional || !kept_keys.insert((key.avatar_id, key.is_trial)) {
                return Err(Retcode::FAIL);
            }
        }
        let tired: Vec<RogueDiaryAvatarKeyBin> = progress
            .onstage
            .iter()
            .filter(|key| !kept_keys.contains(&(key.avatar_id, key.is_trial)))
            .cloned()
            .collect();
        tire(progress, &tired, stage.tired_round_count);
    }
    progress.optional_tired.clear();
    let progress = progress.clone();
    diary.save(world, player);
    send_repair_info(world, player, &progress);

    Ok(())
}

/// Official `finishRepair` outside a resumed repair: next round's cards and team, then its rooms.
pub fn finish_repair(
    world: &mut World,
    player: Entity,
    cards: &[u32],
    team: &[RogueDiaryAvatar],
) -> Result<(), Retcode> {
    let mut diary = Diary::open(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let mut runtime = world
        .get::<RogueDiaryRuntime>(player)
        .cloned()
        .ok_or(Retcode::FAIL)?;
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    check_can_repair(&data, progress, &runtime)?;
    if !progress.optional_tired.is_empty() {
        return Err(Retcode::FAIL);
    }
    let stage = data
        .activity()
        .roguelike
        .diary_stages
        .get(progress.stage_id);
    let stage = stage.ok_or(Retcode::FAIL)?;
    if cards.len() > count(stage.chosen_card_count) {
        return Err(Retcode::FAIL);
    }
    let kept = kept_cards(progress, cards)?;
    let card_cost = data
        .activity()
        .rogue_diary
        .resource_cost(RogueDiaryResourceType::GetBuycard);
    let cost = card_cost.saturating_mul(u32::try_from(kept).unwrap_or(u32::MAX));
    if progress.coin < cost {
        return Err(Retcode::ROGUE_DIARY_COIN_NOT_ENOUGH);
    }
    let onstage = repair_team(&data, progress, team)?;

    progress.coin -= cost;
    progress.is_round_repair_finished = true;
    progress.resume_optional_cards = std::mem::take(&mut progress.optional_cards);
    progress.resume_chosen_cards = std::mem::replace(&mut progress.chosen_cards, cards.to_vec());
    progress.onstage = onstage;
    progress.optional_tired.clear();
    let place = Place::of(&data, progress, &runtime);
    let steps = !place.is_dungeon_final_room() && place.is_round_final_room();
    let is_new_record = steps && step(&data, &mut diary.detail, &mut runtime);

    diary.save(world, player);
    world.entity_mut(player).insert(runtime);
    if is_new_record {
        send_info(world, player, diary.activity);
    }
    send_dungeon_info(world, player);
    Ok(())
}

/// Official `resetRogueDiaryPlay`.
pub fn reset_play(world: &mut World, player: Entity, stage_id: u32) -> Result<(), Retcode> {
    let mut diary = Diary::open(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    if !data.activity().roguelike.diary_stages.contains(stage_id) {
        return Err(Retcode::FAIL);
    }
    if world.get::<RogueDiaryRuntime>(player).is_some() {
        return Err(Retcode::FAIL);
    }
    let progress = diary.detail.progress.as_ref().ok_or(Retcode::FAIL)?;
    if progress.stage_id != stage_id {
        return Err(Retcode::FAIL);
    }

    diary.detail.progress = None;
    diary.save(world, player);
    send_info(world, player, diary.activity);
    Ok(())
}

/// Official `GetRogueDiaryRoundAndRoom`: the corrected round and the room, while running.
pub fn round_and_room(world: &World, player: Entity) -> Option<(u32, u32)> {
    let runtime = world.get::<RogueDiaryRuntime>(player)?;
    let (activity, _) = opening_of_type(world, player, NewActivityType::RogueDiary)?;
    let detail = read_detail::<RogueDiaryDetailBin>(world, player, activity)?;
    let progress = detail.progress?;
    let data = &world.resource::<GameData>().0;
    let place = Place::of(data, &progress, runtime);

    Some((place.corrected_round(), runtime.cur_room))
}

/// The opening diary's record, its content open.
struct Diary {
    activity: ActivityId,
    detail: RogueDiaryDetailBin,
}

impl Diary {
    fn open(world: &World, player: Entity) -> Result<Self, Retcode> {
        let (activity, _) = opening_of_type(world, player, NewActivityType::RogueDiary)
            .ok_or(Retcode::ACTIVITY_CLOSE)?;
        let detail =
            read_detail::<RogueDiaryDetailBin>(world, player, activity).unwrap_or_default();
        if detail.is_content_closed {
            return Err(Retcode::ROGUE_DIARY_CONTENT_CLOSED);
        }

        Ok(Self { activity, detail })
    }

    fn save(&self, world: &mut World, player: Entity) {
        write_detail(world, player, self.activity, &self.detail);
    }
}

/// Where a run stands, with official's config lookups on it.
struct Place<'a> {
    data: &'a ResourcePack,
    stage_id: u32,
    difficulty: u32,
    dungeon_id: u32,
    round: u32,
    room: u32,
}

impl<'a> Place<'a> {
    fn of(
        data: &'a ResourcePack,
        progress: &RogueDiaryProgressBin,
        runtime: &RogueDiaryRuntime,
    ) -> Self {
        Self {
            data,
            stage_id: progress.stage_id,
            difficulty: progress.difficulty,
            dungeon_id: progress.dungeon_id,
            round: progress.cur_round,
            room: runtime.cur_room,
        }
    }

    fn stage(&self) -> Option<&'a RogueDiaryStageRow> {
        self.data
            .activity()
            .roguelike
            .diary_stages
            .get(self.stage_id)
    }

    fn is_round_final_room(&self) -> bool {
        let tables = &self.data.activity().rogue_diary;
        tables.is_round_final_room(self.dungeon_id, self.round, self.room)
    }

    fn is_dungeon_final_room(&self) -> bool {
        let tables = &self.data.activity().rogue_diary;
        tables.is_dungeon_final_room(self.dungeon_id, self.round, self.room)
    }

    /// Official `isCurRoomStageFinalRoom`: the difficulty's last dungeon's last room.
    fn is_stage_final_room(&self) -> bool {
        let dungeons = self
            .stage()
            .map_or(&[][..], |stage| stage.dungeons(self.difficulty));
        dungeons.last() == Some(&self.dungeon_id) && self.is_dungeon_final_room()
    }

    /// Official `randNextRoundRoomInfo`'s dungeon and 0-based round: the next dungeon's first.
    fn next_round(&self) -> (u32, u32) {
        if !self.is_dungeon_final_room() || self.is_stage_final_room() {
            return (self.dungeon_id, self.round);
        }
        let dungeons = self
            .stage()
            .map_or(&[][..], |stage| stage.dungeons(self.difficulty));
        let at = dungeons.iter().position(|&id| id == self.dungeon_id);
        let next = at.and_then(|at| dungeons.get(at + 1));

        (next.copied().unwrap_or(0), 0)
    }

    /// Official `cur_round_ + getCurRoundCountCorrection`.
    fn corrected_round(&self) -> u32 {
        let tables = &self.data.activity().rogue_diary;
        let correction = self.stage().map_or(0, |stage| {
            tables.pre_round_count(stage, self.difficulty, self.dungeon_id)
        });

        self.round + correction
    }
}

/// Official `updateRoundRoomByStep`; a new round reopens its fight, true when its record changed.
fn step(
    data: &ResourcePack,
    detail: &mut RogueDiaryDetailBin,
    runtime: &mut RogueDiaryRuntime,
) -> bool {
    let Some(progress) = detail.progress.as_mut() else {
        return false;
    };
    let place = Place::of(data, progress, runtime);
    if place.is_dungeon_final_room() || runtime.group_vec.is_empty() {
        return false;
    }
    let tables = &data.activity().rogue_diary;
    let next =
        tables.next_round_and_room(progress.dungeon_id, progress.cur_round, runtime.cur_room);
    let Some((round, room)) = next else {
        debug!(
            "rogue diary dungeon {}: no room past this one",
            progress.dungeon_id
        );
        return false;
    };
    let is_first_room = (progress.cur_round, runtime.cur_room) == (0, 0);
    let is_new_round = round == progress.cur_round + 1;

    progress.cur_round = round;
    runtime.cur_room = room;
    clear_room(runtime);
    if !is_first_room {
        runtime.group_index = (runtime.group_index + 1) % runtime.group_vec.len();
    }
    if !is_new_round {
        return false;
    }
    progress.is_round_fight_finished = false;
    progress.is_round_repair_finished = false;
    progress.is_repair_drawn = false;
    let place = Place::of(data, progress, runtime);
    let (stage_id, difficulty) = (progress.stage_id, progress.difficulty);
    let (round, time) = (place.corrected_round(), progress.time);
    update_record(detail, stage_id, difficulty, round, false, time)
}

/// Official `resumeCurRoomAndGroupIndex`: an unfinished round restarts at its first room.
fn resume_room(
    data: &ResourcePack,
    progress: &RogueDiaryProgressBin,
    runtime: &mut RogueDiaryRuntime,
) {
    let dungeon = data
        .activity()
        .rogue_diary
        .dungeons
        .get(progress.dungeon_id);
    let index = room_index(progress.cur_round);
    let Some((dungeon, index)) = dungeon.zip(index) else {
        return;
    };
    let Some(round) = dungeon.round_list.get(index) else {
        return;
    };
    if runtime.group_vec.is_empty() {
        return;
    }

    runtime.cur_room = match progress.is_round_fight_finished {
        true => round.room_count,
        false => 1,
    };
    let earlier: u32 = dungeon.round_list[..index]
        .iter()
        .map(|round| round.room_count)
        .sum();
    let walked = count(earlier + runtime.cur_room.saturating_sub(1));
    runtime.group_index = walked % runtime.group_vec.len();
}

/// Official `onRoundFightFinish`: the round's coins and seconds banked, each tired count down one.
fn finish_round(progress: &mut RogueDiaryProgressBin, runtime: &mut RogueDiaryRuntime) {
    progress.is_round_fight_finished = true;
    progress.coin += runtime.cur_round_coin;
    progress.time += runtime.cur_round_time;
    for avatar in &mut progress.avatars {
        avatar.tired_round = avatar.tired_round.saturating_sub(1);
    }
    runtime.cur_round_coin = 0;
    runtime.cur_round_time = 0;
}

/// Official `settle(true)`: the notify, the finished record and its watcher.
fn settle(
    world: &mut World,
    player: Entity,
    diary: &mut Diary,
    runtime: &mut RogueDiaryRuntime,
    round: u32,
) {
    let Some(progress) = diary.detail.progress.clone() else {
        return;
    };
    runtime.is_settle = true;
    let notify = RogueDiaryDungeonSettleNotify {
        is_finish: true,
        explore_time: progress.time + runtime.cur_round_time,
        cur_round: round,
        ..RogueDiaryDungeonSettleNotify::default()
    };
    crate::send_to(world, player, notify);

    let (stage_id, difficulty, time) = (progress.stage_id, progress.difficulty, progress.time);
    let is_new_record = update_record(&mut diary.detail, stage_id, difficulty, round, true, time);
    diary.save(world, player);
    if is_new_record {
        send_info(world, player, diary.activity);
    }
    let kind = WatcherTriggerType::FinishRogueDiaryStage;
    watcher::report_with(
        world,
        player,
        kind,
        &(stage_id, difficulty, time),
        stage_step,
    );
    if let Ok(reread) = Diary::open(world, player) {
        *diary = reread;
    }
}

/// Official `tryUpdateRogueDiaryStageRecord`; true when the record changed.
fn update_record(
    detail: &mut RogueDiaryDetailBin,
    stage_id: u32,
    difficulty: u32,
    round: u32,
    is_finished: bool,
    time: u32,
) -> bool {
    let mut stages = detail.stages.iter_mut();
    let Some(record) = stages.find(|stage| stage.stage_id == stage_id) else {
        return false;
    };
    let is_new_record = match (record.is_finish, is_finished) {
        (true, true) => {
            difficulty > record.difficulty
                || (difficulty == record.difficulty && time < record.finish_time)
        }
        (false, true) => true,
        (false, false) => {
            round > record.round || (round == record.round && difficulty > record.difficulty)
        }
        (true, false) => false,
    };
    if !is_new_record {
        return false;
    }

    record.difficulty = difficulty;
    record.finish_time = time;
    record.round = round;
    record.is_finish = is_finished;
    true
}

/// Official `FinishRogueDiaryStageWatcher`: the difficulty, in time when a limit is set, or above.
fn stage_step(
    config: &WatcherConfig,
    &(stage_id, difficulty, time): &(u32, u32, u32),
) -> Option<Step> {
    if config.param(0) != Some(stage_id) {
        return None;
    }
    let wanted = config.param(1).unwrap_or(0);
    let limit = config.param(2).unwrap_or(0);
    let in_time = difficulty == wanted && (limit == 0 || time <= limit);

    (in_time || difficulty > wanted).then_some(Step::Add(1))
}

/// Official `FinishRogueDiaryStageRoundWatcher`: the stage at that difficulty or above, that far.
fn round_step(
    config: &WatcherConfig,
    &(stage_id, difficulty, round): &(u32, u32, u32),
) -> Option<Step> {
    let reached = config.param(0) == Some(stage_id)
        && difficulty >= config.param(1).unwrap_or(0)
        && round >= config.param(2).unwrap_or(0);

    reached.then_some(Step::Add(1))
}

/// Official `clearRoomRuntimeData`.
fn clear_room(runtime: &mut RogueDiaryRuntime) {
    runtime.is_room_fighting = false;
    runtime.is_select_room_hard = false;
    runtime.room_start_s = 0;
}

/// A 1-based room's index into the round's rooms.
fn room_index(room: u32) -> Option<usize> {
    usize::try_from(room.checked_sub(1)?).ok()
}

fn room_coins(
    data: &ResourcePack,
    progress: &RogueDiaryProgressBin,
    runtime: &RogueDiaryRuntime,
) -> u32 {
    let pair = room_index(runtime.cur_room).and_then(|index| progress.rooms.get(index));
    let row = pair.and_then(|pair| data.activity().rogue_diary.rooms.get(pair.room_config_id));
    let Some(row) = row else {
        return 0;
    };

    match runtime.is_select_room_hard {
        true => row.coin_reward_hard,
        false => row.coin_reward_normal,
    }
}

/// Official `checkCanRepair` outside a resumed repair.
fn check_can_repair(
    data: &ResourcePack,
    progress: &RogueDiaryProgressBin,
    runtime: &RogueDiaryRuntime,
) -> Result<(), Retcode> {
    let place = Place::of(data, progress, runtime);
    let needs_repair = place.is_round_final_room() && !place.is_stage_final_room();
    let ready = progress.is_round_fight_finished && !progress.is_round_repair_finished;
    if runtime.is_settle || runtime.is_room_fighting || !needs_repair || !ready {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `checkChosenCardListValidAndGetRepickCardCount`: how many held cards are kept.
fn kept_cards(progress: &RogueDiaryProgressBin, cards: &[u32]) -> Result<usize, Retcode> {
    if !distinct(cards) {
        return Err(Retcode::FAIL);
    }
    let mut kept = 0;
    for card in cards {
        if progress.chosen_cards.contains(card) {
            kept += 1;
        } else if !progress.optional_cards.contains(card) {
            return Err(Retcode::FAIL);
        }
    }

    Ok(kept)
}

/// Official `checkAndSetRogueDiaryTeam`'s checks: stage trials and owned avatars, each avatar once.
fn entry_team(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    stage: &RogueDiaryStageRow,
    team: &[RogueDiaryAvatar],
) -> Result<Vec<RogueDiaryAvatarKeyBin>, Retcode> {
    if team.is_empty() || team.len() > MAX_TEAM_AVATARS {
        return Err(Retcode::FAIL);
    }
    let mut avatar_ids = BTreeSet::new();
    let mut onstage = Vec::new();
    for member in team {
        let key = member_key(member);
        let avatar_id = if key.is_trial {
            let lent = stage.trial_avatar_list.contains(&key.avatar_id);
            let trial = data.avatar().trials.get(key.avatar_id).filter(|_| lent);
            trial.ok_or(Retcode::FAIL)?.avatar_id()
        } else {
            let avatar_id = AvatarId(key.avatar_id);
            avatar::by_id(world, player, avatar_id).ok_or(Retcode::FAIL)?;
            avatar_id
        };
        if !avatar_ids.insert(avatar_id) {
            return Err(Retcode::FAIL);
        }
        onstage.push(key);
    }

    Ok(onstage)
}

/// Official `checkSetRepairTeamAndGetGuidVec`: known, untired avatars, each avatar once.
fn repair_team(
    data: &ResourcePack,
    progress: &RogueDiaryProgressBin,
    team: &[RogueDiaryAvatar],
) -> Result<Vec<RogueDiaryAvatarKeyBin>, Retcode> {
    if team.is_empty() || team.len() > MAX_TEAM_AVATARS {
        return Err(Retcode::FAIL);
    }
    let mut avatar_ids = BTreeSet::new();
    let mut onstage = Vec::new();
    for member in team {
        let key = member_key(member);
        let mut avatars = progress.avatars.iter();
        let known = avatars.find(|avatar| avatar.key.as_ref() == Some(&key));
        let known = known.ok_or(Retcode::FAIL)?;
        if known.tired_round > 0 || known.is_ban {
            return Err(Retcode::ROGUE_DIARY_AVATAR_TIRED);
        }
        let avatar_id = match key.is_trial {
            true => data
                .avatar()
                .trials
                .get(key.avatar_id)
                .map(|trial| trial.avatar_id()),
            false => Some(AvatarId(key.avatar_id)),
        };
        if !avatar_ids.insert(avatar_id.ok_or(Retcode::FAIL)?) {
            return Err(Retcode::FAIL);
        }
        onstage.push(key);
    }

    Ok(onstage)
}

/// Official `checkAndSetRogueDiaryTeam`'s data map: every stage trial and formal avatar, untired.
fn run_avatars(
    world: &World,
    player: Entity,
    stage: &RogueDiaryStageRow,
) -> Vec<RogueDiaryAvatarBin> {
    let trials = stage.trial_avatar_list.iter().map(|&id| (id, true));
    let formal = avatar::ids(world, player)
        .into_iter()
        .map(|id| (id.0, false));
    let fresh = |(avatar_id, is_trial)| RogueDiaryAvatarBin {
        key: Some(RogueDiaryAvatarKeyBin {
            avatar_id,
            is_trial,
            ..RogueDiaryAvatarKeyBin::default()
        }),
        ..RogueDiaryAvatarBin::default()
    };

    trials.chain(formal).map(fresh).collect()
}

/// Official `randTiredAvatar`: the tired team by the stage's tired type, as its notify.
fn tire_team(
    world: &mut World,
    stage: &RogueDiaryStageRow,
    progress: &mut RogueDiaryProgressBin,
) -> RogueDiaryTiredAvatarNotify {
    let reserve_count = count(stage.tired_reserve_avatar_count);
    let tired = match stage.tired_type {
        RogueDiaryTiredType::All => progress.onstage.clone(),
        RogueDiaryTiredType::Random if progress.onstage.len() > reserve_count => {
            let picked = pick_distinct(world, progress.onstage.len(), reserve_count);
            picked
                .into_iter()
                .map(|index| progress.onstage[index].clone())
                .collect()
        }
        RogueDiaryTiredType::Random => progress.onstage.clone(),
        RogueDiaryTiredType::Select => {
            progress.optional_tired = progress.onstage.clone();
            Vec::new()
        }
        RogueDiaryTiredType::None => Vec::new(),
    };
    tire(progress, &tired, stage.tired_round_count);

    let shown = match stage.tired_type {
        RogueDiaryTiredType::Select => progress.optional_tired.clone(),
        _ => tired,
    };
    let reserve_avatar_num = match stage.tired_type {
        RogueDiaryTiredType::Select => stage.tired_reserve_avatar_count,
        _ => 0,
    };
    RogueDiaryTiredAvatarNotify {
        optional_tired_avatar_list: shown.iter().map(|key| avatar_info(progress, key)).collect(),
        reserve_avatar_num,
        is_need_show: true,
        tired_type: tired_type_code(stage.tired_type),
        ..RogueDiaryTiredAvatarNotify::default()
    }
}

/// Official `notifyTiredInfo`: a select still waiting is shown again, anything else is not.
fn tired_info(
    stage: &RogueDiaryStageRow,
    progress: &RogueDiaryProgressBin,
) -> RogueDiaryTiredAvatarNotify {
    let waiting =
        stage.tired_type == RogueDiaryTiredType::Select && !progress.optional_tired.is_empty();
    if !waiting {
        return RogueDiaryTiredAvatarNotify {
            tired_type: tired_type_code(stage.tired_type),
            ..RogueDiaryTiredAvatarNotify::default()
        };
    }

    RogueDiaryTiredAvatarNotify {
        optional_tired_avatar_list: progress
            .optional_tired
            .iter()
            .map(|key| avatar_info(progress, key))
            .collect(),
        reserve_avatar_num: stage.tired_reserve_avatar_count,
        is_need_show: true,
        tired_type: tired_type_code(stage.tired_type),
        ..RogueDiaryTiredAvatarNotify::default()
    }
}

/// Official `updateRogueDiaryAvatarTiredData`: `rounds` more, or for good at 0.
fn tire(progress: &mut RogueDiaryProgressBin, tired: &[RogueDiaryAvatarKeyBin], rounds: u32) {
    for avatar in &mut progress.avatars {
        let is_tired = avatar.key.as_ref().is_some_and(|key| tired.contains(key));
        if !is_tired {
            continue;
        }
        match rounds {
            0 => avatar.is_ban = true,
            _ => avatar.tired_round += rounds,
        }
    }
}

/// Official `RogueDiaryTiredType`'s number on the wire.
fn tired_type_code(tired_type: RogueDiaryTiredType) -> u32 {
    match tired_type {
        RogueDiaryTiredType::Select => 1,
        RogueDiaryTiredType::Random => 2,
        RogueDiaryTiredType::All => 3,
        RogueDiaryTiredType::None => 0,
    }
}

/// Official `randNextRoundCardInfo` on a first draw: an SR count, then SR and R cards by weight.
fn draw_cards(
    world: &mut World,
    data: &ResourcePack,
    stage: &RogueDiaryStageRow,
    held: &[u32],
) -> Vec<u32> {
    let tables = &data.activity().rogue_diary;
    let sr_counts = tables.sr_count_weights();
    let sr_count = world
        .resource_mut::<WorldRng>()
        .pick_weighted(&sr_counts)
        .copied()
        .unwrap_or(0);
    let mut sr_cards = tables.depot_cards(stage.card_depot_id, RogueDiaryBuffType::Sr, held);
    let mut r_cards = tables.depot_cards(stage.card_depot_id, RogueDiaryBuffType::R, held);
    let total = count(stage.optional_card_count);
    let sr_count = count(sr_count).min(sr_cards.len()).min(total);
    let r_count = (total - sr_count).min(r_cards.len());

    let mut drawn = Vec::new();
    for _ in 0..sr_count {
        drawn.extend(pick_out(world, &mut sr_cards));
    }
    for _ in 0..r_count {
        drawn.extend(pick_out(world, &mut r_cards));
    }
    drawn
}

/// One weighted pick, taken out of `cards`.
fn pick_out(world: &mut World, cards: &mut Vec<(u32, u32)>) -> Option<u32> {
    let card = *world.resource_mut::<WorldRng>().pick_weighted(cards)?;
    cards.retain(|&(id, _)| id != card);
    Some(card)
}

/// Official `randNextRoundRoomInfo` and `randRoundRoomInfo` for a 0-based round of a dungeon.
fn draw_rooms(
    world: &mut World,
    data: &ResourcePack,
    dungeon_id: u32,
    round_index: u32,
) -> Vec<RogueDiaryRoomPairBin> {
    let tables = &data.activity().rogue_diary;
    let round = tables.dungeons.get(dungeon_id).and_then(|dungeon| {
        let index = usize::try_from(round_index).ok()?;
        dungeon.round_list.get(index)
    });
    let Some(round) = round else {
        return Vec::new();
    };
    let configs = &round.round_room_config_list;
    let Some(&config_id) = pick_one(world, configs) else {
        return Vec::new();
    };
    let Some(config) = tables.round_rooms.get(config_id) else {
        return Vec::new();
    };

    let hard_capable: Vec<usize> = (0..config.rooms.len())
        .filter(|&index| !config.rooms[index].hard_room_config_list.is_empty())
        .collect();
    let picked = pick_distinct(world, hard_capable.len(), count(config.hard_room_count));
    let hard: Vec<usize> = picked.into_iter().map(|at| hard_capable[at]).collect();
    let mut rooms = Vec::new();
    for (index, pools) in config.rooms.iter().enumerate() {
        let is_can_hard = hard.contains(&index);
        let pool = match is_can_hard {
            true => pools.hard_room_config_list.clone(),
            false => any_room_pool(pools),
        };
        let Some(&room_config_id) = pick_one(world, &pool) else {
            return Vec::new();
        };
        rooms.push(RogueDiaryRoomPairBin {
            room_config_id,
            is_can_hard,
            ..Default::default()
        });
    }
    rooms
}

/// Official's pool for a room not picked hard: its normal and hard rooms, sorted, each once.
fn any_room_pool(pools: &RogueDiaryRoomPools) -> Vec<u32> {
    let rooms = pools.normal_room_config_list.iter();
    let rooms: BTreeSet<u32> = rooms.chain(&pools.hard_room_config_list).copied().collect();
    rooms.into_iter().collect()
}

fn pick_one<'a>(world: &mut World, items: &'a [u32]) -> Option<&'a u32> {
    let bound = u32::try_from(items.len()).ok()?;
    if bound == 0 {
        return None;
    }
    let index = world.resource_mut::<WorldRng>().below(bound);
    items.get(usize::try_from(index).ok()?)
}

/// Official `randomSelect`: `wanted` distinct indexes below `len`, all of them when fewer.
fn pick_distinct(world: &mut World, len: usize, wanted: usize) -> Vec<usize> {
    let mut indexes: Vec<usize> = (0..len).collect();
    let mut picked = Vec::new();
    while picked.len() < wanted && !indexes.is_empty() {
        let bound = u32::try_from(indexes.len()).unwrap_or(u32::MAX);
        let at = world.resource_mut::<WorldRng>().below(bound);
        picked.push(indexes.swap_remove(usize::try_from(at).unwrap_or(0)));
    }
    picked.sort_unstable();
    picked
}

/// Official `notifyDungeonInfo`.
fn send_dungeon_info(world: &mut World, player: Entity) {
    let Ok(diary) = Diary::open(world, player) else {
        return;
    };
    let Some(runtime) = world.get::<RogueDiaryRuntime>(player).cloned() else {
        return;
    };
    let Some(progress) = diary.detail.progress.as_ref() else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let place = Place::of(&data, progress, &runtime);

    let notify = RogueDiaryDungeonInfoNotify {
        round_monster_list: progress
            .rooms
            .iter()
            .map(|room| room.room_config_id)
            .collect(),
        room_list: room_list(&data, progress),
        round_card_list: progress.chosen_cards.clone(),
        cur_room: runtime.cur_room,
        dungeon_id: progress.dungeon_id,
        difficulty: progress.difficulty,
        time: progress.time + runtime.cur_round_time,
        cur_round: place.corrected_round(),
        stage_id: progress.stage_id,
        coin: progress.coin + runtime.cur_round_coin,
        ..RogueDiaryDungeonInfoNotify::default()
    };
    crate::send_to(world, player, notify);
}

/// Official `fillRogueDiaryRoomInfo` without its monster list.
fn room_list(data: &ResourcePack, progress: &RogueDiaryProgressBin) -> Vec<RogueDiaryRoomInfo> {
    let rooms = &data.activity().rogue_diary.rooms;
    let info = |pair: &RogueDiaryRoomPairBin| RogueDiaryRoomInfo {
        config_id: pair.room_config_id,
        is_boss: rooms
            .get(pair.room_config_id)
            .is_some_and(|room| room.is_boss),
        ..RogueDiaryRoomInfo::default()
    };

    progress.rooms.iter().map(info).collect()
}

fn avatar_list(avatars: &[&RogueDiaryAvatarBin]) -> Vec<RogueDiaryAvatar> {
    let info = |avatar: &&RogueDiaryAvatarBin| {
        let key = avatar.key.clone().unwrap_or_default();
        with_status(fresh_avatar(key.avatar_id, key.is_trial), avatar)
    };

    avatars.iter().map(info).collect()
}

/// Official `fillSingleRogueDiaryAvatarProto` without the copy's level or death.
fn avatar_info(progress: &RogueDiaryProgressBin, key: &RogueDiaryAvatarKeyBin) -> RogueDiaryAvatar {
    let fresh = fresh_avatar(key.avatar_id, key.is_trial);
    let mut avatars = progress.avatars.iter();
    match avatars.find(|avatar| avatar.key.as_ref() == Some(key)) {
        Some(avatar) => with_status(fresh, avatar),
        None => fresh,
    }
}

fn with_status(mut info: RogueDiaryAvatar, avatar: &RogueDiaryAvatarBin) -> RogueDiaryAvatar {
    info.tired_round = avatar.tired_round;
    if avatar.tired_round > 0 || avatar.is_ban {
        info.disable_status_list
            .push(RogueDiaryAvatarDisableStatus::TIRED);
    }
    info
}

fn fresh_avatar(avatar_id: u32, is_trial: bool) -> RogueDiaryAvatar {
    RogueDiaryAvatar {
        avatar: Some(ActivityDungeonAvatar {
            avatar_id,
            is_trial,
            ..ActivityDungeonAvatar::default()
        }),
        ..RogueDiaryAvatar::default()
    }
}

fn is_trial(avatar: &&RogueDiaryAvatarBin) -> bool {
    avatar.key.as_ref().is_some_and(|key| key.is_trial)
}

fn member_key(member: &RogueDiaryAvatar) -> RogueDiaryAvatarKeyBin {
    let avatar = member.avatar.clone().unwrap_or_default();
    RogueDiaryAvatarKeyBin {
        avatar_id: avatar.avatar_id,
        is_trial: avatar.is_trial,
        ..RogueDiaryAvatarKeyBin::default()
    }
}

fn distinct(cards: &[u32]) -> bool {
    let unique: BTreeSet<&u32> = cards.iter().collect();
    unique.len() == cards.len()
}

fn count(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityWatcherRow, NewActivityRow, RogueDiaryCardPoolRow, RogueDiaryCardWeightRow,
        RogueDiaryDungeonRow, RogueDiaryResourceRow, RogueDiaryRoomRow, RogueDiaryRoundConfig,
        RogueDiaryRoundRoomRow, Table, TriggerConfig, TypeName,
    };

    use super::*;
    use crate::rogue_diary::{open_stage, start_play};
    use crate::testing::*;

    const DIARY: u32 = 2013;
    const DUNGEON: u32 = 7601;
    /// One round of round room 1003, whose rooms are never hard.
    const NEXT_DUNGEON: u32 = 7602;
    const GROUPS: [u32; 2] = [246201001, 246201002];
    const TRIAL: u32 = 1003;
    const FORMAL: [u32; 2] = [10000002, 10000003];
    const SPARE: u32 = 10000004;
    /// Finishing stage 1 on normal.
    const STAGE_WATCHER: u32 = 1_201_301;
    /// Reaching stage 1's round 1 on normal.
    const ROUND_WATCHER: u32 = 1_201_302;

    fn card_pool(depot_id: u32) -> Vec<RogueDiaryCardPoolRow> {
        let card = |id, buff_id, buff_type| RogueDiaryCardPoolRow {
            id,
            depot_id,
            buff_id,
            buff_type,
            weight: 10,
        };
        vec![
            card(1, 1, RogueDiaryBuffType::Sr),
            card(2, 2, RogueDiaryBuffType::Sr),
            card(3, 7, RogueDiaryBuffType::R),
            card(4, 8, RogueDiaryBuffType::R),
            card(5, 9, RogueDiaryBuffType::R),
        ]
    }

    fn stage(id: u32, tired_type: RogueDiaryTiredType) -> RogueDiaryStageRow {
        RogueDiaryStageRow {
            id,
            normal_dungeon_id_list: vec![DUNGEON],
            hard_dungeon_id_list: vec![DUNGEON],
            insane_dungeon_id_list: vec![DUNGEON],
            chosen_card_count: 2,
            optional_card_count: 3,
            tired_type,
            tired_reserve_avatar_count: 1,
            tired_round_count: 1,
            trial_avatar_list: vec![TRIAL],
            card_depot_id: 601,
        }
    }

    /// Two rounds of two rooms; room 1 of each round is the hard-capable one.
    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: DIARY,
            activity_type: TypeName::Known(NewActivityType::RogueDiary),
            watchers: vec![STAGE_WATCHER, ROUND_WATCHER],
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let mut watchers: Vec<ActivityWatcherRow> = tables.watchers.iter().cloned().collect();
        watchers.push(diary_watcher(
            STAGE_WATCHER,
            WatcherTriggerType::FinishRogueDiaryStage,
            &[1, 1],
        ));
        watchers.push(diary_watcher(
            ROUND_WATCHER,
            WatcherTriggerType::FinishRogueDiaryStageRound,
            &[1, 1, 1],
        ));
        tables.watchers = Table::from_rows("watchers", watchers).unwrap();
        let two_dungeons = RogueDiaryStageRow {
            normal_dungeon_id_list: vec![DUNGEON, NEXT_DUNGEON],
            ..stage(4, RogueDiaryTiredType::All)
        };
        let no_cards = RogueDiaryStageRow {
            card_depot_id: 999,
            ..stage(5, RogueDiaryTiredType::All)
        };
        let stages = vec![
            stage(1, RogueDiaryTiredType::All),
            stage(2, RogueDiaryTiredType::Select),
            stage(3, RogueDiaryTiredType::Random),
            two_dungeons,
            no_cards,
        ];
        tables.roguelike.diary_stages = Table::from_rows("stages", stages).unwrap();

        let round = |id| RogueDiaryRoundConfig {
            room_count: 2,
            round_room_config_list: vec![id],
        };
        let dungeon = RogueDiaryDungeonRow {
            dungeon_id: DUNGEON,
            group_list: GROUPS.to_vec(),
            round_list: vec![round(1001), round(1002)],
        };
        let next_dungeon = RogueDiaryDungeonRow {
            dungeon_id: NEXT_DUNGEON,
            group_list: GROUPS.to_vec(),
            round_list: vec![round(1003)],
        };
        let pools = |normal: Vec<u32>, hard: Vec<u32>| RogueDiaryRoomPools {
            normal_room_config_list: normal,
            hard_room_config_list: hard,
        };
        let round_room = |id, first, second| RogueDiaryRoundRoomRow {
            id,
            hard_room_count: 1,
            rooms: vec![pools(vec![], vec![first]), pools(vec![second], vec![])],
        };
        let room = |id, is_boss| RogueDiaryRoomRow {
            id,
            coin_reward_normal: 50,
            coin_reward_hard: 200,
            is_boss,
        };
        let weight = RogueDiaryCardWeightRow {
            id: 1,
            sr_count: 1,
            weight: 10,
            retry_weight: 10,
        };
        let buy_card = RogueDiaryResourceRow {
            id: 2,
            resource_type: RogueDiaryResourceType::GetBuycard,
            value: 200,
        };
        let diary = &mut tables.rogue_diary;
        diary.dungeons = Table::from_rows("dungeons", vec![dungeon, next_dungeon]).unwrap();
        let never_hard = RogueDiaryRoundRoomRow {
            id: 1003,
            hard_room_count: 0,
            rooms: vec![pools(vec![], vec![33001]), pools(vec![33003], vec![33002])],
        };
        let round_rooms = vec![
            round_room(1001, 33001, 33002),
            round_room(1002, 33003, 33004),
            never_hard,
        ];
        diary.round_rooms = Table::from_rows("round rooms", round_rooms).unwrap();
        let rooms = vec![room(33001, false), room(33002, false), room(33003, false)];
        let rooms = [rooms, vec![room(33004, true)]].concat();
        diary.rooms = Table::from_rows("rooms", rooms).unwrap();
        diary.card_weights = Table::from_rows("weights", vec![weight]).unwrap();
        diary.resources = Table::from_rows("resources", vec![buy_card]).unwrap();
        diary.card_pool = Table::from_rows("pool", card_pool(601)).unwrap();

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn diary_watcher(id: u32, trigger: WatcherTriggerType, values: &[u32]) -> ActivityWatcherRow {
        let mut params: [Box<str>; 5] = Default::default();
        for (slot, value) in params.iter_mut().zip(values) {
            *slot = value.to_string().into();
        }
        ActivityWatcherRow {
            id,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(trigger),
                params,
            },
            progress: 1,
            ..ActivityWatcherRow::default()
        }
    }

    fn started(stage_id: u32) -> Harness {
        let mut harness = Harness::open_in(DIARY, pack());
        for avatar_id in [FORMAL[0], FORMAL[1], SPARE] {
            harness.obtain_avatar(AvatarId(avatar_id), 1);
        }
        let player = harness.player;
        open_stage(&mut harness.world, player, ActivityId(DIARY), stage_id);
        start_play(&mut harness.world, player, stage_id, 1).unwrap();
        harness
    }

    fn progress(harness: &Harness) -> RogueDiaryProgressBin {
        let detail =
            read_detail::<RogueDiaryDetailBin>(&harness.world, harness.player, ActivityId(DIARY));
        detail
            .and_then(|detail| detail.progress)
            .expect("a progress")
    }

    fn member(avatar_id: u32, is_trial: bool) -> RogueDiaryAvatar {
        RogueDiaryAvatar {
            avatar: Some(ActivityDungeonAvatar {
                avatar_id,
                is_trial,
                ..ActivityDungeonAvatar::default()
            }),
            ..RogueDiaryAvatar::default()
        }
    }

    fn team() -> Vec<RogueDiaryAvatar> {
        vec![
            member(TRIAL, true),
            member(FORMAL[0], false),
            member(FORMAL[1], false),
        ]
    }

    /// Entered and loaded, standing before round 1 room 1.
    fn running(stage_id: u32) -> Harness {
        let mut harness = started(stage_id);
        let player = harness.player;
        let cards = progress(&harness).optional_cards[..2].to_vec();
        enter_dungeon(&mut harness.world, player, &cards, &team()).unwrap();
        on_dungeon_loaded(&mut harness.world, player).unwrap();
        harness
    }

    fn clear_room(harness: &mut Harness, is_hard: bool) -> Result<(), Retcode> {
        let player = harness.player;
        start_room(&mut harness.world, player, is_hard)?;
        let group = current_group(harness);
        finish_room(&mut harness.world, player, group, false)
    }

    /// Through round 1 and its repair to round 2's last room, not yet fought.
    fn to_the_last_room(harness: &mut Harness) {
        let player = harness.player;
        clear_room(harness, false).unwrap();
        clear_room(harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();
        let drawn = progress(harness).optional_cards;
        let fresh = [member(SPARE, false)];
        finish_repair(&mut harness.world, player, &drawn[..1], &fresh).unwrap();
        clear_room(harness, true).unwrap();
    }

    fn room_ids(rooms: &[RogueDiaryRoomPairBin]) -> Vec<(u32, bool)> {
        let room = |room: &RogueDiaryRoomPairBin| (room.room_config_id, room.is_can_hard);
        rooms.iter().map(room).collect()
    }

    fn current_group(harness: &Harness) -> u32 {
        let runtime = harness
            .world
            .get::<RogueDiaryRuntime>(harness.player)
            .unwrap();
        runtime.group_vec[runtime.group_index]
    }

    fn keys(progress: &RogueDiaryProgressBin) -> Vec<(u32, u32, bool)> {
        let key = |avatar: &RogueDiaryAvatarBin| {
            let key = avatar.key.clone().unwrap_or_default();
            (key.avatar_id, avatar.tired_round, avatar.is_ban)
        };
        progress.avatars.iter().map(key).collect()
    }

    #[test]
    fn a_start_draws_one_sr_and_the_rest_r_cards_and_the_first_rounds_rooms() {
        let mut harness = started(1);

        let progress = progress(&harness);
        let sr: Vec<u32> = progress.optional_cards[..1].to_vec();
        assert!([1, 2].contains(&sr[0]), "{:?}", progress.optional_cards);
        assert_eq!(progress.optional_cards.len(), 3);
        let unique: BTreeSet<u32> = progress.optional_cards.iter().copied().collect();
        assert_eq!(unique.len(), 3);
        assert!(
            progress.optional_cards[1..]
                .iter()
                .all(|card| [7, 8, 9].contains(card))
        );
        let rooms: Vec<(u32, bool)> = progress
            .rooms
            .iter()
            .map(|room| (room.room_config_id, room.is_can_hard))
            .collect();
        assert_eq!(rooms, [(33001, true), (33002, false)]);

        let repair = harness.sent_of::<RogueDiaryRepairInfoNotify>();
        let repair = repair.last().expect("the start's repair info");
        assert_eq!(repair.stage_id, 1);
        assert_eq!(repair.rand_card_list, progress.optional_cards);
        let trials: Vec<u32> = repair
            .trial_avatar_list
            .iter()
            .map(|avatar| avatar.avatar.clone().unwrap_or_default().avatar_id)
            .collect();
        assert_eq!(trials, [TRIAL]);
        let formal = repair
            .avatar_list
            .iter()
            .map(|avatar| avatar.avatar.clone().unwrap_or_default());
        assert!(formal.filter(|avatar| !avatar.is_trial).count() >= 2);
        assert_eq!(repair.room_list.len(), 2);
    }

    #[test]
    fn entering_holds_the_cards_and_team_and_lists_every_avatar_untired() {
        let mut harness = started(1);
        let player = harness.player;
        let drawn = progress(&harness).optional_cards;

        let entered = enter_dungeon(&mut harness.world, player, &drawn[..2], &team());

        assert_eq!(entered, Ok(DUNGEON));
        let progress = progress(&harness);
        assert!(progress.is_have_enter_dungeon);
        assert_eq!(progress.chosen_cards, drawn[..2]);
        assert!(progress.optional_cards.is_empty());
        assert_eq!(progress.resume_optional_cards, drawn);
        let onstage: Vec<(u32, bool)> = progress
            .onstage
            .iter()
            .map(|key| (key.avatar_id, key.is_trial))
            .collect();
        assert_eq!(
            onstage,
            [(TRIAL, true), (FORMAL[0], false), (FORMAL[1], false)]
        );
        let avatars = keys(&progress);
        assert!(avatars.contains(&(TRIAL, 0, false)));
        assert!(avatars.contains(&(FORMAL[0], 0, false)));
        assert!(avatars.contains(&(FORMAL[1], 0, false)));
    }

    #[test]
    fn an_entry_runs_officials_card_and_team_checks() {
        let mut harness = started(1);
        let player = harness.player;
        let drawn = progress(&harness).optional_cards;
        let world = &mut harness.world;

        let too_many = &drawn[..3];
        assert_eq!(
            enter_dungeon(world, player, too_many, &team()),
            Err(Retcode::FAIL)
        );
        let twice = [drawn[0], drawn[0]];
        assert_eq!(
            enter_dungeon(world, player, &twice, &team()),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            enter_dungeon(world, player, &[99], &team()),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            enter_dungeon(world, player, &drawn[..1], &[]),
            Err(Retcode::FAIL)
        );
        let five = [team(), team()[..2].to_vec()].concat();
        assert_eq!(
            enter_dungeon(world, player, &drawn[..1], &five),
            Err(Retcode::FAIL)
        );
        let unknown_trial = [member(6030, true)];
        let refused = enter_dungeon(world, player, &drawn[..1], &unknown_trial);
        assert_eq!(refused, Err(Retcode::FAIL));
        let unowned = [member(10000005, false)];
        assert_eq!(
            enter_dungeon(world, player, &drawn[..1], &unowned),
            Err(Retcode::FAIL)
        );
        let repeated = [member(FORMAL[0], false), member(FORMAL[0], false)];
        assert_eq!(
            enter_dungeon(world, player, &drawn[..1], &repeated),
            Err(Retcode::FAIL)
        );

        assert_eq!(
            enter_dungeon(world, player, &drawn[..1], &team()),
            Ok(DUNGEON)
        );
        assert_eq!(
            enter_dungeon(world, player, &[], &team()),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn loading_steps_to_round_1_room_1_on_the_first_group() {
        let mut harness = running(1);

        assert_eq!(round_and_room(&harness.world, harness.player), Some((1, 1)));
        assert_eq!(current_group(&harness), GROUPS[0]);
        assert_eq!(progress(&harness).cur_round, 1);
        let info = harness.sent_of::<RogueDiaryDungeonInfoNotify>();
        let info = info.last().expect("the dungeon info");
        assert_eq!(
            (info.dungeon_id, info.cur_round, info.cur_room),
            (DUNGEON, 1, 1)
        );
        assert_eq!(info.round_monster_list, [33001, 33002]);
        let bosses: Vec<bool> = info.room_list.iter().map(|room| room.is_boss).collect();
        assert_eq!(bosses, [false, false]);
    }

    #[test]
    fn a_room_starts_hard_only_where_it_may_and_a_fail_only_stops_it() {
        let mut harness = running(1);
        let player = harness.player;

        start_room(&mut harness.world, player, true).unwrap();
        assert_eq!(
            start_room(&mut harness.world, player, false),
            Err(Retcode::FAIL)
        );
        let other = GROUPS[1];
        assert_eq!(
            finish_room(&mut harness.world, player, other, false),
            Err(Retcode::FAIL)
        );
        finish_room(&mut harness.world, player, GROUPS[0], true).unwrap();
        assert_eq!(round_and_room(&harness.world, player), Some((1, 1)));
        assert_eq!(
            finish_room(&mut harness.world, player, GROUPS[0], false),
            Err(Retcode::FAIL)
        );

        clear_room(&mut harness, true).unwrap();
        assert_eq!(round_and_room(&harness.world, player), Some((1, 2)));
        assert_eq!(current_group(&harness), GROUPS[1]);
        assert_eq!(
            start_room(&mut harness.world, player, true),
            Err(Retcode::FAIL)
        );
        let coins = harness.sent_of::<RogueDiaryCoinAddNotify>();
        assert_eq!(coins.iter().map(|coin| coin.num).collect::<Vec<_>>(), [200]);
    }

    #[test]
    fn a_rounds_last_room_banks_its_coins_and_waits_on_the_repair() {
        let mut harness = running(1);
        let player = harness.player;

        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();

        let progress = progress(&harness);
        assert!(progress.is_round_fight_finished && !progress.is_round_repair_finished);
        assert_eq!(progress.coin, 100);
        assert_eq!(round_and_room(&harness.world, player), Some((1, 2)));
        assert_eq!(
            start_room(&mut harness.world, player, false),
            Err(Retcode::FAIL)
        );
        let info = harness.sent_of::<RogueDiaryDungeonInfoNotify>();
        assert_eq!(info.last().unwrap().coin, 100);
    }

    #[test]
    fn the_repair_draws_the_next_round_and_tires_the_whole_team_for_an_all_stage() {
        let mut harness = running(1);
        let player = harness.player;
        assert_eq!(repair_info(&mut harness.world, player), Err(Retcode::FAIL));
        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();

        repair_info(&mut harness.world, player).unwrap();

        let progress = progress(&harness);
        assert_eq!(progress.optional_cards.len(), 3);
        assert!(
            progress
                .optional_cards
                .iter()
                .all(|card| !progress.chosen_cards.contains(card))
        );
        let rooms: Vec<u32> = progress
            .rooms
            .iter()
            .map(|room| room.room_config_id)
            .collect();
        assert_eq!(rooms, [33003, 33004]);
        let avatars = keys(&progress);
        assert!(avatars.contains(&(TRIAL, 1, false)));
        assert!(avatars.contains(&(FORMAL[0], 1, false)));
        let tired = harness.sent_of::<RogueDiaryTiredAvatarNotify>();
        let tired = tired.last().expect("the tired info");
        assert_eq!(tired.optional_tired_avatar_list.len(), 3);
        assert!(tired.is_need_show);

        repair_info(&mut harness.world, player).unwrap();
        assert_eq!(keys(&self::progress(&harness)), avatars);
    }

    #[test]
    fn a_select_stage_tires_all_but_the_kept_avatar_once_the_reserve_is_sent() {
        let mut harness = running(2);
        let player = harness.player;
        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();
        assert_eq!(progress(&harness).optional_tired.len(), 3);
        let next = progress(&harness).optional_cards[..1].to_vec();
        let refused = finish_repair(&mut harness.world, player, &next, &team()[..1]);
        assert_eq!(refused, Err(Retcode::FAIL));

        let two = [member(TRIAL, true), member(FORMAL[0], false)];
        let refused = reserve_avatars(&mut harness.world, player, &two);
        assert_eq!(refused, Err(Retcode::FAIL));
        reserve_avatars(&mut harness.world, player, &[member(TRIAL, true)]).unwrap();

        let progress = progress(&harness);
        assert!(progress.optional_tired.is_empty());
        let avatars = keys(&progress);
        assert!(avatars.contains(&(TRIAL, 0, false)));
        assert!(avatars.contains(&(FORMAL[0], 1, false)));
        assert!(avatars.contains(&(FORMAL[1], 1, false)));
    }

    #[test]
    fn finishing_the_repair_pays_for_kept_cards_and_steps_into_the_next_round() {
        let mut harness = running(1);
        let player = harness.player;
        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();
        let held = progress(&harness).chosen_cards;
        let drawn = progress(&harness).optional_cards;
        let world = &mut harness.world;
        let tired_team = [member(TRIAL, true)];
        let fresh = [member(SPARE, false)];

        let refused = finish_repair(world, player, &drawn[..1], &tired_team);
        assert_eq!(refused, Err(Retcode::ROGUE_DIARY_AVATAR_TIRED));
        let refused = finish_repair(world, player, &held, &fresh);
        assert_eq!(refused, Err(Retcode::ROGUE_DIARY_COIN_NOT_ENOUGH));
        assert_eq!(
            finish_repair(world, player, &[99], &fresh),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            finish_repair(world, player, &drawn[..1], &[]),
            Err(Retcode::FAIL)
        );

        finish_repair(world, player, &drawn[..1], &fresh).unwrap();

        let progress = progress(&harness);
        assert_eq!(progress.chosen_cards, drawn[..1]);
        assert!(progress.optional_cards.is_empty());
        assert_eq!(progress.cur_round, 2);
        assert!(!progress.is_round_fight_finished && !progress.is_round_repair_finished);
        assert_eq!(round_and_room(&harness.world, player), Some((2, 1)));
        let detail = read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY));
        let record = &detail.unwrap().stages[0];
        assert_eq!((record.round, record.is_finish), (2, false));
    }

    #[test]
    fn the_last_room_settles_the_stage_and_leaving_drops_the_progress() {
        let mut harness = running(1);
        let player = harness.player;
        to_the_last_room(&mut harness);

        clear_room(&mut harness, false).unwrap();

        let settle = harness.sent_of::<RogueDiaryDungeonSettleNotify>();
        let settle = settle.last().cloned().expect("the settle");
        assert!(settle.is_finish);
        assert_eq!(settle.cur_round, 2);
        assert_eq!(
            start_room(&mut harness.world, player, false),
            Err(Retcode::FAIL)
        );
        let detail = read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY));
        let record = detail.unwrap().stages[0].clone();
        assert_eq!(
            (record.is_finish, record.difficulty, record.round),
            (true, 1, 2)
        );

        on_dungeon_left(&mut harness.world, player);

        let detail = read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY));
        assert!(detail.unwrap().progress.is_none());
        assert_eq!(round_and_room(&harness.world, player), None);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
    }

    #[test]
    fn leaving_a_running_dungeon_keeps_the_progress_and_a_reload_resumes_its_round() {
        let mut harness = running(1);
        let player = harness.player;
        clear_room(&mut harness, false).unwrap();

        on_dungeon_left(&mut harness.world, player);

        assert_eq!(round_and_room(&harness.world, player), None);
        assert_eq!(progress(&harness).cur_round, 1);
        on_dungeon_loaded(&mut harness.world, player).unwrap();
        assert_eq!(progress(&harness).cur_round, 1);
    }

    #[test]
    fn a_reset_drops_its_own_stages_progress_outside_the_dungeon_only() {
        let mut harness = running(1);
        let player = harness.player;

        assert_eq!(
            reset_play(&mut harness.world, player, 1),
            Err(Retcode::FAIL)
        );
        on_dungeon_left(&mut harness.world, player);
        assert_eq!(
            reset_play(&mut harness.world, player, 2),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            reset_play(&mut harness.world, player, 9),
            Err(Retcode::FAIL)
        );
        reset_play(&mut harness.world, player, 1).unwrap();

        let detail = read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY));
        assert!(detail.unwrap().progress.is_none());
        assert_eq!(
            reset_play(&mut harness.world, player, 1),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_room_left_normal_draws_from_its_normal_and_its_hard_pool() {
        let mut harness = started(1);
        let data = harness.world.resource::<GameData>().0.clone();

        for _ in 0..8 {
            let rooms = room_ids(&draw_rooms(&mut harness.world, &data, NEXT_DUNGEON, 0));
            assert_eq!(rooms.len(), 2, "{rooms:?}");
            assert_eq!(rooms[0], (33001, false));
            assert!([(33002, false), (33003, false)].contains(&rooms[1]));
        }
    }

    #[test]
    fn a_repair_after_a_dungeons_last_room_draws_the_next_dungeons_first_round() {
        let mut harness = running(4);
        to_the_last_room(&mut harness);
        let player = harness.player;
        clear_room(&mut harness, false).unwrap();
        assert!(
            harness
                .sent_of::<RogueDiaryDungeonSettleNotify>()
                .is_empty()
        );

        repair_info(&mut harness.world, player).unwrap();

        let rooms = room_ids(&progress(&harness).rooms);
        assert_eq!(rooms.len(), 2, "{rooms:?}");
        assert_eq!(rooms[0], (33001, false));
    }

    #[test]
    fn asking_for_the_repair_again_without_a_card_pool_tires_no_one_twice() {
        let mut harness = started(5);
        let player = harness.player;
        assert!(progress(&harness).optional_cards.is_empty());
        enter_dungeon(&mut harness.world, player, &[], &team()).unwrap();
        on_dungeon_loaded(&mut harness.world, player).unwrap();
        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();
        let tired = keys(&progress(&harness));
        assert!(tired.contains(&(FORMAL[0], 1, false)));

        repair_info(&mut harness.world, player).unwrap();

        assert_eq!(keys(&progress(&harness)), tired);
    }

    #[test]
    fn a_rounds_end_and_the_stages_settle_move_their_watchers() {
        let mut harness = running(1);
        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();
        harness.settle();
        assert_eq!(harness.watcher_cur(ROUND_WATCHER), 1);
        assert_eq!(harness.watcher_cur(STAGE_WATCHER), 0);
        let mut harness = running(1);
        to_the_last_room(&mut harness);

        clear_room(&mut harness, false).unwrap();
        harness.settle();

        assert_eq!(harness.watcher_cur(STAGE_WATCHER), 1);
    }

    #[test]
    fn the_settle_sends_no_dungeon_info_after_it() {
        let mut harness = running(1);
        to_the_last_room(&mut harness);
        harness.sent();

        clear_room(&mut harness, false).unwrap();

        assert!(harness.sent_of::<RogueDiaryDungeonInfoNotify>().is_empty());
    }

    #[test]
    fn each_new_round_sends_its_unfinished_record() {
        let mut harness = started(1);
        let player = harness.player;
        let cards = progress(&harness).optional_cards[..2].to_vec();
        enter_dungeon(&mut harness.world, player, &cards, &team()).unwrap();
        harness.sent();
        on_dungeon_loaded(&mut harness.world, player).unwrap();
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();
        let drawn = progress(&harness).optional_cards;
        harness.sent();

        finish_repair(
            &mut harness.world,
            player,
            &drawn[..1],
            &[member(SPARE, false)],
        )
        .unwrap();

        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
    }

    #[test]
    fn a_stage_record_keeps_the_best_difficulty_time_and_rounds_as_official() {
        let mut detail = RogueDiaryDetailBin::default();
        detail.stages.push(crate::proto::RogueDiaryStageBin {
            stage_id: 1,
            ..Default::default()
        });
        let record = |detail: &RogueDiaryDetailBin| {
            let stage = &detail.stages[0];
            (
                stage.difficulty,
                stage.round,
                stage.is_finish,
                stage.finish_time,
            )
        };

        assert!(update_record(&mut detail, 1, 1, 2, false, 100));
        assert!(!update_record(&mut detail, 1, 1, 1, false, 50));
        assert!(update_record(&mut detail, 1, 2, 2, false, 90));
        assert!(update_record(&mut detail, 1, 1, 3, true, 300));
        assert!(!update_record(&mut detail, 1, 3, 9, false, 10));
        assert!(!update_record(&mut detail, 1, 1, 3, true, 400));
        assert!(update_record(&mut detail, 1, 1, 3, true, 200));
        assert!(update_record(&mut detail, 1, 2, 3, true, 500));
        assert_eq!(record(&detail), (2, 3, true, 500));
        assert!(!update_record(&mut detail, 9, 3, 3, true, 1));
    }
}
