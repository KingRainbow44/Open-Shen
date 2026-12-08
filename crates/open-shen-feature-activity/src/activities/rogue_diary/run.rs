//! Rogue diary runs: the dungeon from entry through rooms to settle.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{
    ActivityDungeonAvatar, RogueDiaryAvatar, RogueDiaryAvatarDisableStatus,
    RogueDiaryCoinAddNotify, RogueDiaryDungeonInfoNotify, RogueDiaryDungeonSettleNotify,
    RogueDiaryRepairInfoNotify, RogueDiaryRoomInfo, RogueDiaryTiredAvatarNotify, Uint32Pair,
};
use open_shen_resources::{
    NewActivityType, ResourcePack, RogueDiaryBuffEffectType, RogueDiaryBuffType,
    RogueDiaryResourceType, RogueDiaryRoomPools, RogueDiaryStageRow, RogueDiaryTiredType,
    WatcherTriggerType,
};
use open_shen_types::{AvatarId, DungeonId, MonsterId, Retcode, SceneId, Uid};
use tracing::debug;

use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::proto::{
    RogueDiaryAvatarBin, RogueDiaryAvatarKeyBin, RogueDiaryDetailBin, RogueDiaryProgressBin,
    RogueDiaryRoomPairBin,
};
use crate::record::{read_detail, write_detail};
use crate::world::ability_group::AbilityGroupChange;

const MAX_TEAM_AVATARS: usize = 4;
const TEAM_TARGET: &str = "ABILITY_GROUP_TARGET_TEAM";
const AVATAR_TARGET: &str = "ABILITY_GROUP_TARGET_AVATAR";

/// The room events, world-group's `EVENT_ROGUE_*` of the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RogueDiaryEvent {
    StartFight,
    CreateFightGadget,
    CreateRepairGadget,
    OpenAccess,
}

/// The seam raises it on that group of the player's scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaiseRogueDiaryEvent {
    pub uid: Uid,
    pub group_id: u32,
    pub event: RogueDiaryEvent,
    pub param1: i64,
    pub param2: i64,
    pub param3: i64,
}

impl Intent for RaiseRogueDiaryEvent {}

/// Team groups go on the team filter, avatar ones on none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeRogueDiaryBuffs {
    pub uid: Uid,
    pub change: AbilityGroupChange,
    pub team: Vec<String>,
    pub avatars: Vec<String>,
}

impl Intent for ChangeRogueDiaryBuffs {}

/// The main world scene's monster pools by pool id, in config id order, filled by the seam.
#[derive(Resource, Clone, Debug, Default)]
pub struct PoolMonsters(pub Arc<BTreeMap<u32, Vec<PoolMonster>>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolMonster {
    pub monster_id: MonsterId,
    pub level: u32,
}

/// Runtime-only fields, present while the run's dungeon is loaded and never saved.
#[derive(Component, Clone, Debug, Default)]
pub struct RogueDiaryRuntime {
    activity: ActivityId,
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

/// Creates the progress past the first dungeon: the first draw and the first round's rooms.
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

/// Notifies the repair info outside a resumed repair.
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

    let runtime = world.get::<RogueDiaryRuntime>(player);
    let cur_room = runtime.map_or(0, |runtime| runtime.cur_room);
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
        room_list: room_list(world, &data, progress, cur_room),
        ..RogueDiaryRepairInfoNotify::default()
    };

    crate::send_to(world, player, notify);
}

/// Enters the dungeon from `scene_id`.
///
/// Its caller refuses co-op (1202) first.
pub fn enter_dungeon(
    world: &mut World,
    player: Entity,
    scene_id: SceneId,
    cards: &[u32],
    team: &[RogueDiaryAvatar],
) -> Result<DungeonStart, Retcode> {
    let mut diary = Diary::open(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    check_entry_scene(&data, diary.activity, scene_id)?;
    if world.get::<RogueDiaryRuntime>(player).is_some() {
        return Err(Retcode::FAIL);
    }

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

    let start = DungeonStart {
        dungeon_id: DungeonId(progress.dungeon_id),
        context: ActivityDungeon::RogueDiary { stage_id: progress.stage_id },
        revise_level: None,
    };

    diary.save(world, player);

    Ok(start)
}

/// Loads the dungeon, once the player stands in `dungeon_id`, the progress's own.
pub fn on_dungeon_loaded(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    let mut diary = Diary::open(world, player)?;
    let loaded = load(world, player, &mut diary, dungeon_id);
    if loaded.is_err() {
        clear_all(world, player, &mut diary);
    }

    loaded
}

/// Every refusal of the post-enter-scene check ends in a clear: buffs, runtime and progress.
fn clear_all(world: &mut World, player: Entity, diary: &mut Diary) {
    let had_runtime = world
        .entity_mut(player)
        .take::<RogueDiaryRuntime>()
        .is_some();
    let progress = diary.detail.progress.take();
    if let Some(progress) = progress.filter(|_| had_runtime) {
        let cards = progress.chosen_cards;
        change_buffs(world, player, &cards, AbilityGroupChange::Detach);
    }

    diary.save(world, player);
}

fn load(
    world: &mut World,
    player: Entity,
    diary: &mut Diary,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    // Step 1: Check the saved progress belongs to this dungeon.
    let data = world.resource::<GameData>().0.clone();
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    if !progress.is_have_enter_dungeon || world.get::<RogueDiaryRuntime>(player).is_some() {
        return Err(Retcode::FAIL);
    }

    if progress.dungeon_id != dungeon_id.0 {
        return Err(Retcode::FAIL);
    }

    // Step 2: Build the runtime.
    let dungeon = data
        .activity()
        .rogue_diary
        .dungeons
        .get(progress.dungeon_id);
    let dungeon = dungeon.ok_or(Retcode::FAIL)?;

    let mut runtime = RogueDiaryRuntime {
        activity: diary.activity,
        group_vec: dungeon.group_list.clone(),
        ..RogueDiaryRuntime::default()
    };

    let is_new_record = if progress.cur_round == 0 {
        step(&data, &mut diary.detail, &mut runtime)
    } else {
        resume_room(&data, progress, &mut runtime);
        false
    };

    // Step 3: Save, then raise the gadget event for the unfinished half.
    let Some(progress) = diary.detail.progress.clone() else {
        return Err(Retcode::FAIL);
    };

    if progress.is_round_fight_finished && progress.is_round_repair_finished {
        return Err(Retcode::FAIL);
    }

    diary.save(world, player);
    world.entity_mut(player).insert(runtime.clone());
    if progress.is_round_fight_finished {
        raise_event(
            world,
            player,
            &progress,
            &runtime,
            RogueDiaryEvent::CreateRepairGadget,
        );
    } else {
        raise_event(
            world,
            player,
            &progress,
            &runtime,
            RogueDiaryEvent::CreateFightGadget,
        );
    }

    // Step 4: Attach the chosen cards and tell the client.
    change_buffs(
        world,
        player,
        &progress.chosen_cards,
        AbilityGroupChange::Attach,
    );
    if is_new_record {
        send_info(world, player, diary.activity);
    }

    send_dungeon_info(world, player);

    Ok(())
}

/// The seam owes it on logout and disconnect too, the settle isn't saved.
pub fn on_dungeon_left(world: &mut World, player: Entity) {
    let Some(runtime) = world.entity_mut(player).take::<RogueDiaryRuntime>() else {
        return;
    };

    let detail = read_detail::<RogueDiaryDetailBin>(world, player, runtime.activity);
    if let Some(progress) = detail.and_then(|detail| detail.progress) {
        let cards = progress.chosen_cards;
        change_buffs(world, player, &cards, AbilityGroupChange::Detach);
    }

    let Ok(mut diary) = Diary::open(world, player) else {
        return;
    };

    if runtime.is_settle {
        diary.detail.progress = None;
        diary.save(world, player);
    }

    send_info(world, player, diary.activity);
}

/// Starts the room's fight, in hard mode only where the room allows it.
pub fn start_room(world: &mut World, player: Entity, is_select_hard: bool) -> Result<(), Retcode> {
    let diary = Diary::open(world, player)?;
    let progress = diary.detail.progress.clone().ok_or(Retcode::FAIL)?;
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
    let runtime = runtime.clone();

    raise_event(
        world,
        player,
        &progress,
        &runtime,
        RogueDiaryEvent::StartFight,
    );

    Ok(())
}

/// Finishes a single room, as the finish request calls it.
pub fn finish_room(
    world: &mut World,
    player: Entity,
    group_id: u32,
    is_fail: bool,
) -> Result<(), Retcode> {
    let (mut diary, mut runtime) = open_fighting_room(world, player, group_id)?;
    let data = world.resource::<GameData>().0.clone();
    let now_s = world.resource::<WallClock>().now().as_secs();
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    if is_fail {
        retry_lost_room(world, player, progress, runtime);

        return Ok(());
    }

    book_room(world, player, &data, progress, &mut runtime, now_s);

    let place = Place::of(&data, progress, &runtime);
    let is_stage_end = place.is_stage_final_room();
    let is_round_end = !is_stage_end && place.is_round_final_room();
    advance_room(
        world,
        player,
        &data,
        &mut diary,
        &mut runtime,
        is_stage_end || is_round_end,
    )?;

    let round = place.corrected_round();
    if is_round_end {
        report_round_end(world, player, &mut diary, &runtime, &place, round)?;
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

/// Opens the diary and the runtime, checking `group_id` is the room being fought.
fn open_fighting_room(
    world: &World,
    player: Entity,
    group_id: u32,
) -> Result<(Diary, RogueDiaryRuntime), Retcode> {
    let diary = Diary::open(world, player)?;
    let runtime = world
        .get::<RogueDiaryRuntime>(player)
        .cloned()
        .ok_or(Retcode::FAIL)?;
    let progress = diary.detail.progress.as_ref().ok_or(Retcode::FAIL)?;
    let is_current = runtime.group_vec.get(runtime.group_index) == Some(&group_id);
    if !is_current || !runtime.is_room_fighting || progress.is_round_fight_finished {
        return Err(Retcode::FAIL);
    }

    if runtime.is_settle {
        return Err(Retcode::FAIL);
    }

    Ok((diary, runtime))
}

/// A lost room is cleared and its fight gadget raised again.
fn retry_lost_room(
    world: &mut World,
    player: Entity,
    progress: &RogueDiaryProgressBin,
    mut runtime: RogueDiaryRuntime,
) {
    clear_room(&mut runtime);
    world.entity_mut(player).insert(runtime.clone());
    raise_event(
        world,
        player,
        progress,
        &runtime,
        RogueDiaryEvent::CreateFightGadget,
    );
}

/// Books the won room's time and coins, and tells the client the coins.
fn book_room(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    progress: &RogueDiaryProgressBin,
    runtime: &mut RogueDiaryRuntime,
    now_s: u64,
) {
    let coins = room_coins(data, progress, runtime);
    let seconds = now_s.saturating_sub(runtime.room_start_s);
    runtime.cur_round_time += u32::try_from(seconds).unwrap_or(u32::MAX);
    runtime.cur_round_coin += coins;
    clear_room(runtime);
    crate::send_to(
        world,
        player,
        RogueDiaryCoinAddNotify { num: coins, ..Default::default() },
    );
}

/// Steps on to the next room, or finishes the round or the stage.
fn advance_room(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    diary: &mut Diary,
    runtime: &mut RogueDiaryRuntime,
    is_round_over: bool,
) -> Result<(), Retcode> {
    let progress = diary.detail.progress.as_mut().ok_or(Retcode::FAIL)?;
    if is_round_over {
        finish_round(progress, runtime);

        return Ok(());
    }

    let left = progress.clone();
    raise_event(world, player, &left, runtime, RogueDiaryEvent::OpenAccess);
    step(data, &mut diary.detail, runtime);
    let next = diary.detail.progress.clone().unwrap_or_default();
    raise_event(
        world,
        player,
        &next,
        runtime,
        RogueDiaryEvent::CreateFightGadget,
    );

    Ok(())
}

/// Reports the finished round to the watchers, then raises the repair gadget.
fn report_round_end(
    world: &mut World,
    player: Entity,
    diary: &mut Diary,
    runtime: &RogueDiaryRuntime,
    place: &Place,
    round: u32,
) -> Result<(), Retcode> {
    let reached = (place.stage_id, place.difficulty, round);
    let kind = WatcherTriggerType::FinishRogueDiaryStageRound;

    diary.save(world, player);
    world.entity_mut(player).insert(runtime.clone());
    watcher::report_with(world, player, kind, &reached, round_step);
    *diary = Diary::open(world, player)?;

    let fought = diary.detail.progress.clone().unwrap_or_default();
    raise_event(
        world,
        player,
        &fought,
        runtime,
        RogueDiaryEvent::CreateRepairGadget,
    );

    Ok(())
}

/// The repair info outside a resumed repair.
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

/// The kept avatars stay fresh, the rest of the team tires.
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

/// Finishes a repair outside a resumed repair: next round's cards and team, then its rooms.
pub fn finish_repair(
    world: &mut World,
    player: Entity,
    cards: &[u32],
    team: &[RogueDiaryAvatar],
) -> Result<(), Retcode> {
    // Step 1: Open the diary and check the repair is allowed.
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

    // Step 2: Check the chosen cards, their cost and the team, then take them.
    let old_cards = take_repair_choice(&data, progress, cards, team)?;

    // Step 3: Swap the buffs and raise the repair event.
    let place = Place::of(&data, progress, &runtime);
    let steps = !place.is_dungeon_final_room() && place.is_round_final_room();
    let repaired = progress.clone();
    let new_cards = progress.chosen_cards.clone();

    change_buffs(world, player, &old_cards, AbilityGroupChange::Detach);
    change_buffs(world, player, &new_cards, AbilityGroupChange::Attach);
    raise_event(
        world,
        player,
        &repaired,
        &runtime,
        RogueDiaryEvent::OpenAccess,
    );

    // Step 4: Step to the next round when the repair ends one.
    let is_new_record = steps && step(&data, &mut diary.detail, &mut runtime);

    if steps {
        let next = diary.detail.progress.clone().unwrap_or_default();
        raise_event(
            world,
            player,
            &next,
            &runtime,
            RogueDiaryEvent::CreateFightGadget,
        );
    }

    diary.save(world, player);
    world.entity_mut(player).insert(runtime);
    if is_new_record {
        send_info(world, player, diary.activity);
    }

    send_dungeon_info(world, player);

    Ok(())
}

/// Checks and applies a repair's cards and team, returning the cards it replaced.
fn take_repair_choice(
    data: &ResourcePack,
    progress: &mut RogueDiaryProgressBin,
    cards: &[u32],
    team: &[RogueDiaryAvatar],
) -> Result<Vec<u32>, Retcode> {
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

    let onstage = repair_team(data, progress, team)?;
    let old_cards = progress.chosen_cards.clone();

    progress.coin -= cost;
    progress.is_round_repair_finished = true;
    progress.resume_optional_cards = std::mem::take(&mut progress.optional_cards);
    progress.resume_chosen_cards = std::mem::replace(&mut progress.chosen_cards, cards.to_vec());
    progress.onstage = onstage;
    progress.optional_tired.clear();

    Ok(old_cards)
}

/// Clears a stage's saved progress, refused while a run is going.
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

/// The corrected round and the room, while running.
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

/// Where a run stands, with the config lookups on it.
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

    /// The difficulty's last dungeon's last room.
    fn is_stage_final_room(&self) -> bool {
        let dungeons = self
            .stage()
            .map_or(&[][..], |stage| stage.dungeons(self.difficulty));
        dungeons.last() == Some(&self.dungeon_id) && self.is_dungeon_final_room()
    }

    /// The next round's dungeon and 0-based round: the next dungeon's first.
    fn next_round(&self) -> (u32, u32) {
        if !self.is_dungeon_final_room() || self.is_stage_final_room() {
            return (self.dungeon_id, self.round);
        }

        let dungeons = self
            .stage()
            .map_or(&[][..], |stage| stage.dungeons(self.difficulty));
        let index = dungeons.iter().position(|&id| id == self.dungeon_id);
        let next = index.and_then(|index| dungeons.get(index + 1));

        (next.copied().unwrap_or(0), 0)
    }

    fn corrected_round(&self) -> u32 {
        let tables = &self.data.activity().rogue_diary;
        let correction = self.stage().map_or(0, |stage| {
            tables.pre_round_count(stage, self.difficulty, self.dungeon_id)
        });

        self.round + correction
    }
}

/// A new round reopens its fight, true when its record changed.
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

/// An unfinished round restarts at its first room.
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

/// The round's coins and seconds banked, each tired count down one.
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

/// The notify, the finished record and its watcher.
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
    change_buffs(
        world,
        player,
        &progress.chosen_cards,
        AbilityGroupChange::Detach,
    );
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

/// True when the record changed.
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

/// The difficulty, in time when a limit is set, or above.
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

/// The stage at that difficulty or above, that far.
fn round_step(
    config: &WatcherConfig,
    &(stage_id, difficulty, round): &(u32, u32, u32),
) -> Option<Step> {
    let reached = config.param(0) == Some(stage_id)
        && difficulty >= config.param(1).unwrap_or(0)
        && round >= config.param(2).unwrap_or(0);

    reached.then_some(Step::Add(1))
}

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

/// The repair check outside a resumed repair.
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

/// How many held cards are kept.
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

/// The team checks: stage trials and owned avatars, each avatar once.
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

/// Known, untired avatars, each avatar once.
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

/// The team data map: every stage trial and formal avatar, untired.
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

/// The tired team by the stage's tired type, as its notify.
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

/// A select still waiting is shown again, anything else is not.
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

/// `rounds` more, or for good at 0.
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

/// The tired type's number on the wire.
fn tired_type_code(tired_type: RogueDiaryTiredType) -> u32 {
    match tired_type {
        RogueDiaryTiredType::Select => 1,
        RogueDiaryTiredType::Random => 2,
        RogueDiaryTiredType::All => 3,
        RogueDiaryTiredType::None => 0,
    }
}

/// The cards of a first draw: an SR count, then SR and R cards by weight.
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

/// The rooms of a 0-based round of a dungeon.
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

        rooms.push(RogueDiaryRoomPairBin { room_config_id, is_can_hard, ..Default::default() });
    }

    rooms
}

/// The pool for a room not picked hard: its normal and hard rooms, sorted, each once.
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

/// `wanted` distinct indexes below `len`, all of them when fewer.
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
        room_list: room_list(world, &data, progress, runtime.cur_room),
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

/// A room without its row or pool stays empty.
fn room_list(
    world: &World,
    data: &ResourcePack,
    progress: &RogueDiaryProgressBin,
    cur_room: u32,
) -> Vec<RogueDiaryRoomInfo> {
    let Some(pools) = world.get_resource::<PoolMonsters>() else {
        return Vec::new();
    };

    let display_dungeon = display_dungeon(data, progress, cur_room);
    let dungeon = data
        .try_dungeon()
        .and_then(|tables| tables.dungeons.get(DungeonId(display_dungeon)));
    let Some(dungeon) = dungeon else {
        debug!("rogue diary dungeon {display_dungeon} has no dungeon row, no rooms listed");
        return Vec::new();
    };

    let rooms = &data.activity().rogue_diary.rooms;
    let mut list = Vec::with_capacity(progress.rooms.len());
    for pair in &progress.rooms {
        let room = rooms.get(pair.room_config_id);
        let pool = pools.0.get(&pair.room_config_id);
        let Some((room, pool)) = room.zip(pool) else {
            list.push(RogueDiaryRoomInfo::default());
            continue;
        };

        list.push(RogueDiaryRoomInfo {
            config_id: pair.room_config_id,
            is_boss: room.is_boss,
            monster_list: room_monsters(data, pool, dungeon.level_revise),
            ..RogueDiaryRoomInfo::default()
        });
    }

    list
}

/// The next dungeon's in a dungeon's last room (not the stage's) once its repair is drawn or done.
fn display_dungeon(data: &ResourcePack, progress: &RogueDiaryProgressBin, cur_room: u32) -> u32 {
    let runtime = RogueDiaryRuntime { cur_room, ..RogueDiaryRuntime::default() };
    let place = Place::of(data, progress, &runtime);
    let is_between_dungeons = place.is_dungeon_final_room() && !place.is_stage_final_room();
    let is_repairing = !progress.optional_cards.is_empty() || progress.is_round_repair_finished;
    if !is_between_dungeons || !is_repairing {
        return progress.dungeon_id;
    }

    place.next_round().0
}

/// The pool monsters, one per monster id and per non-zero describe id.
fn room_monsters(data: &ResourcePack, pool: &[PoolMonster], revise_level: u32) -> Vec<Uint32Pair> {
    let monsters = &data.monster().monsters;
    let mut seen_ids = BTreeSet::new();
    let mut seen_describes = BTreeSet::new();
    let mut list = Vec::new();
    for entry in pool {
        let Some(row) = monsters.get(entry.monster_id) else {
            continue;
        };

        if seen_ids.contains(&entry.monster_id) {
            continue;
        }

        if row.describe_id != 0 && seen_describes.contains(&row.describe_id) {
            continue;
        }

        seen_ids.insert(entry.monster_id);
        seen_describes.insert(row.describe_id);
        list.push(Uint32Pair {
            key: entry.monster_id.0,
            value: revise_level + entry.level,
            ..Uint32Pair::default()
        });
    }

    list
}

/// The preview row and scene checks of entering the dungeon.
fn check_entry_scene(
    data: &ResourcePack,
    activity: ActivityId,
    scene_id: SceneId,
) -> Result<(), Retcode> {
    let previews = &data.activity().rogue_diary.previews;
    let preview = previews.get(activity.0).ok_or(Retcode::FAIL)?;
    if scene_id != preview.world_scene_id && scene_id != preview.room_scene_id {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

fn raise_event(
    world: &mut World,
    player: Entity,
    progress: &RogueDiaryProgressBin,
    runtime: &RogueDiaryRuntime,
    event: RogueDiaryEvent,
) {
    let Some(&group_id) = runtime.group_vec.get(runtime.group_index) else {
        return;
    };

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some([param1, param2, param3]) = event_params(&data, progress, runtime, event) else {
        debug!(
            "rogue diary room {} has no {event:?} to raise",
            runtime.cur_room
        );
        return;
    };

    let intent = RaiseRogueDiaryEvent { uid, group_id, event, param1, param2, param3 };
    request(world, intent);
}

/// The group event's params, none where no room is found to read them from.
fn event_params(
    data: &ResourcePack,
    progress: &RogueDiaryProgressBin,
    runtime: &RogueDiaryRuntime,
    event: RogueDiaryEvent,
) -> Option<[i64; 3]> {
    let place = Place::of(data, progress, runtime);
    let pair = room_index(runtime.cur_room).and_then(|index| progress.rooms.get(index));
    let tables = &data.activity().rogue_diary;
    let room = pair.and_then(|pair| tables.rooms.get(pair.room_config_id));

    match event {
        RogueDiaryEvent::StartFight => {
            let room = room?;
            let hp_correction = tables.hp_correction(progress.dungeon_id, progress.cur_round);
            let (tide, challenge) = match runtime.is_select_room_hard {
                true if room.hard_tide_id != 0 => (room.hard_tide_id, room.challenge_id),
                true => (room.normal_tide_id, room.challenge_id),
                false => (room.normal_tide_id, 0),
            };

            Some([tide.into(), challenge.into(), hp_correction.into()])
        }
        RogueDiaryEvent::CreateFightGadget => {
            let is_can_hard = pair?.is_can_hard;
            let is_boss = room.is_some_and(|room| room.is_boss);

            Some([is_can_hard.into(), is_boss.into(), 0])
        }
        RogueDiaryEvent::CreateRepairGadget => Some([0; 3]),
        RogueDiaryEvent::OpenAccess => {
            let is_exit = place.is_dungeon_final_room() && !place.is_stage_final_room();
            Some([is_exit.into(), 0, 0])
        }
    }
}

fn change_buffs(world: &mut World, player: Entity, cards: &[u32], change: AbilityGroupChange) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let (team, avatars) = card_groups(&data, cards);
    if team.is_empty() && avatars.is_empty() {
        return;
    }

    let intent = ChangeRogueDiaryBuffs { uid, change, team, avatars };
    request(world, intent);
}

/// The ability cards' groups the pack holds, split into team and avatar targets.
fn card_groups(data: &ResourcePack, cards: &[u32]) -> (Vec<String>, Vec<String>) {
    let buffs = &data.activity().rogue_diary.buffs;
    let ability_groups = &data.avatar().ability_groups;
    let mut team = Vec::new();
    let mut avatars = Vec::new();
    for card in cards {
        let Some(buff) = buffs.get(*card) else {
            continue;
        };

        if buff.effect_type != RogueDiaryBuffEffectType::Ability {
            continue;
        }

        let Some(group) = ability_groups.get(&buff.ability_group) else {
            continue;
        };

        match group.target_type.as_str() {
            TEAM_TARGET => team.push(buff.ability_group.clone()),
            AVATAR_TARGET => avatars.push(buff.ability_group.clone()),
            _ => {}
        }
    }

    (team, avatars)
}

fn avatar_list(avatars: &[&RogueDiaryAvatarBin]) -> Vec<RogueDiaryAvatar> {
    let info = |avatar: &&RogueDiaryAvatarBin| {
        let key = avatar.key.clone().unwrap_or_default();
        with_status(fresh_avatar(key.avatar_id, key.is_trial), avatar)
    };

    avatars.iter().map(info).collect()
}

/// The avatar proto without the copy's level or death.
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
        ActivityWatcherRow, MonsterRow, MonsterTables, NewActivityRow, RogueDiaryBuffRow,
        RogueDiaryCardPoolRow, RogueDiaryCardWeightRow, RogueDiaryDungeonRow, RogueDiaryPreviewRow,
        RogueDiaryResourceRow, RogueDiaryRoomRow, RogueDiaryRoundConfig, RogueDiaryRoundRoomRow,
        Table, TriggerConfig, TypeName,
    };

    use super::*;
    use crate::activities::rogue_diary::{open_stage, start_play};
    use crate::proto::RogueDiaryStageBin;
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
    /// The preview's world scene.
    ///
    /// Its room scene is 20130.
    const WORLD_SCENE: SceneId = SceneId(6);
    /// Room 33001's hard tide and challenge.
    const HARD_TIDE: i64 = 33101;
    const HARD_CHALLENGE: i64 = 111_198;
    /// Room 33003's challenge.
    ///
    /// It has no hard tide.
    const NO_HARD_TIDE_CHALLENGE: i64 = 111_203;
    /// A stage whose depot holds one SR and two R cards, so its draw is always cards 2, 7 and 9.
    const FIXED_DRAW_STAGE: u32 = 6;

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

    /// Two rounds of two rooms.
    ///
    /// Room 1 of each round is the hard-capable one.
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

        let fixed_draw = RogueDiaryStageRow {
            card_depot_id: 602,
            ..stage(FIXED_DRAW_STAGE, RogueDiaryTiredType::All)
        };

        let stages = vec![
            stage(1, RogueDiaryTiredType::All),
            stage(2, RogueDiaryTiredType::Select),
            stage(3, RogueDiaryTiredType::Random),
            two_dungeons,
            no_cards,
            fixed_draw,
        ];
        tables.roguelike.diary_stages = Table::from_rows("stages", stages).unwrap();

        let round = |id, hp_correction| RogueDiaryRoundConfig {
            room_count: 2,
            hp_correction,
            round_room_config_list: vec![id],
        };

        let dungeon = RogueDiaryDungeonRow {
            dungeon_id: DUNGEON,
            group_list: GROUPS.to_vec(),
            round_list: vec![round(1001, 10), round(1002, 20)],
        };

        let next_dungeon = RogueDiaryDungeonRow {
            dungeon_id: NEXT_DUNGEON,
            group_list: GROUPS.to_vec(),
            round_list: vec![round(1003, 10)],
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
            normal_tide_id: id,
            coin_reward_normal: 50,
            coin_reward_hard: 200,
            is_boss,
            ..RogueDiaryRoomRow::default()
        };

        let weight = RogueDiaryCardWeightRow { id: 1, sr_count: 1, weight: 10, retry_weight: 10 };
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
        let first_room = RogueDiaryRoomRow {
            hard_tide_id: 33101,
            challenge_id: 111_198,
            ..room(33001, false)
        };

        let no_hard_tide = RogueDiaryRoomRow { challenge_id: 111_203, ..room(33003, false) };
        let rooms = vec![first_room, room(33002, false), no_hard_tide];
        let rooms = [rooms, vec![room(33004, true)]].concat();
        diary.rooms = Table::from_rows("rooms", rooms).unwrap();
        diary.card_weights = Table::from_rows("weights", vec![weight]).unwrap();
        diary.resources = Table::from_rows("resources", vec![buy_card]).unwrap();

        let fixed_pool = vec![
            RogueDiaryCardPoolRow { id: 11, ..card_pool(602)[1].clone() },
            RogueDiaryCardPoolRow { id: 12, ..card_pool(602)[2].clone() },
            RogueDiaryCardPoolRow { id: 13, ..card_pool(602)[4].clone() },
        ];
        let card_pools = [card_pool(601), fixed_pool].concat();
        diary.card_pool = Table::from_rows("pool", card_pools).unwrap();
        diary.buffs = Table::from_rows("buffs", buffs()).unwrap();

        let preview = RogueDiaryPreviewRow {
            activity_id: DIARY,
            world_scene_id: WORLD_SCENE,
            room_scene_id: SceneId(20130),
        };

        diary.previews = Table::from_rows("previews", vec![preview]).unwrap();

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack.set_monster(MonsterTables {
            monsters: Table::from_rows("monsters", monsters()).unwrap(),
            ..MonsterTables::default()
        });

        pack
    }

    /// Card 2 is an avatar group, 7 a team one, 8 a group the pack lacks, 9 no ability at all.
    fn buffs() -> Vec<RogueDiaryBuffRow> {
        let buff = |id, ability_group: &str| RogueDiaryBuffRow {
            id,
            effect_type: RogueDiaryBuffEffectType::Ability,
            ability_group: ability_group.to_owned(),
        };
        vec![
            buff(2, ROGUE_DIARY_AVATAR_GROUP),
            buff(7, ROGUE_DIARY_TEAM_GROUP),
            buff(8, "ActivityAbility_RogueV2_NotInThePack"),
            RogueDiaryBuffRow {
                effect_type: RogueDiaryBuffEffectType::None,
                ..buff(9, ROGUE_DIARY_TEAM_GROUP)
            },
        ]
    }

    /// 21010501 and 21010502 share describe 7.
    ///
    /// 21010301 and 21020101 have none.
    fn monsters() -> Vec<MonsterRow> {
        let monster = |id, describe_id| MonsterRow {
            id: MonsterId(id),
            describe_id,
            ..MonsterRow::default()
        };
        vec![
            monster(21010301, 0),
            monster(21010501, 7),
            monster(21010502, 7),
            monster(21020101, 0),
        ]
    }

    /// Room 33001's pool, in config id order.
    ///
    /// 21099999 has no monster row.
    fn pool_monsters() -> PoolMonsters {
        let monster = |id, level| PoolMonster { monster_id: MonsterId(id), level };
        let pool = vec![
            monster(21010301, 1),
            monster(21010301, 2),
            monster(21010501, 3),
            monster(21010502, 4),
            monster(21099999, 5),
            monster(21020101, 5),
        ];

        PoolMonsters(Arc::new(BTreeMap::from([(33001, pool)])))
    }

    fn diary_watcher(id: u32, trigger: WatcherTriggerType, values: &[u32]) -> ActivityWatcherRow {
        let mut params: [Box<str>; 5] = Default::default();
        for (slot, value) in params.iter_mut().zip(values) {
            *slot = value.to_string().into();
        }
        ActivityWatcherRow {
            id,
            trigger_config: TriggerConfig { trigger: TypeName::Known(trigger), params },
            progress: 1,
            ..ActivityWatcherRow::default()
        }
    }

    fn started(stage_id: u32) -> Harness {
        let mut harness = Harness::open_in(DIARY, pack());
        harness.world.insert_resource(pool_monsters());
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
        let harness = started(stage_id);
        let cards = progress(&harness).optional_cards[..2].to_vec();

        running_with(harness, &cards)
    }

    fn running_with(mut harness: Harness, cards: &[u32]) -> Harness {
        let player = harness.player;
        let start = enter(&mut harness, cards, &team()).unwrap();
        on_dungeon_loaded(&mut harness.world, player, start.dungeon_id).unwrap();
        harness.settle();

        harness
    }

    fn enter(
        harness: &mut Harness,
        cards: &[u32],
        team: &[RogueDiaryAvatar],
    ) -> Result<DungeonStart, Retcode> {
        let player = harness.player;
        enter_dungeon(&mut harness.world, player, WORLD_SCENE, cards, team)
    }

    /// Each raised event since the last call: its group, kind and params.
    fn events(harness: &mut Harness) -> Vec<(u32, RogueDiaryEvent, [i64; 3])> {
        harness.settle();
        let mut caught = harness.world.resource_mut::<Caught>();
        let raised = std::mem::take(&mut caught.rogue_diary_events);
        let event = |intent: RaiseRogueDiaryEvent| {
            assert_eq!(intent.uid, UID);
            let params = [intent.param1, intent.param2, intent.param3];

            (intent.group_id, intent.event, params)
        };

        raised.into_iter().map(event).collect()
    }

    /// Each buff change since the last call: attach or detach, team groups, avatar groups.
    fn buff_changes(harness: &mut Harness) -> Vec<(AbilityGroupChange, Vec<String>, Vec<String>)> {
        harness.settle();
        let mut caught = harness.world.resource_mut::<Caught>();
        let changes = std::mem::take(&mut caught.rogue_diary_buffs);
        let change = |intent: ChangeRogueDiaryBuffs| (intent.change, intent.team, intent.avatars);

        changes.into_iter().map(change).collect()
    }

    fn groups(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// The groups left on once each change applies in order, as world-ability's do.
    fn held_groups(changes: &[(AbilityGroupChange, Vec<String>, Vec<String>)]) -> BTreeSet<String> {
        let mut held = BTreeSet::new();
        for (change, team, avatars) in changes {
            for group in team.iter().chain(avatars) {
                match change {
                    AbilityGroupChange::Attach => held.insert(group.clone()),
                    AbilityGroupChange::Detach => held.remove(group),
                };
            }
        }

        held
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
        let drawn = progress(&harness).optional_cards;

        let entered = enter(&mut harness, &drawn[..2], &team());

        let entered = entered.unwrap();
        assert_eq!(entered.dungeon_id, DungeonId(DUNGEON));
        assert_eq!(entered.context, ActivityDungeon::RogueDiary { stage_id: 1 });
        assert_eq!(entered.revise_level, None);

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
    fn an_entry_runs_the_card_and_team_checks() {
        let mut harness = started(1);
        let player = harness.player;
        let drawn = progress(&harness).optional_cards;
        let world = &mut harness.world;

        let too_many = &drawn[..3];
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, too_many, &team()),
            Err(Retcode::FAIL)
        );

        let twice = [drawn[0], drawn[0]];
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &twice, &team()),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &[99], &team()),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &drawn[..1], &[]),
            Err(Retcode::FAIL)
        );

        let five = [team(), team()[..2].to_vec()].concat();
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &drawn[..1], &five),
            Err(Retcode::FAIL)
        );

        let unknown_trial = [member(6030, true)];
        let refused = enter_dungeon(world, player, WORLD_SCENE, &drawn[..1], &unknown_trial);
        assert_eq!(refused, Err(Retcode::FAIL));

        let unowned = [member(10000005, false)];
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &drawn[..1], &unowned),
            Err(Retcode::FAIL)
        );

        let repeated = [member(FORMAL[0], false), member(FORMAL[0], false)];
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &drawn[..1], &repeated),
            Err(Retcode::FAIL)
        );

        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &drawn[..1], &team())
                .map(|start| start.dungeon_id),
            Ok(DungeonId(DUNGEON))
        );
        assert_eq!(
            enter_dungeon(world, player, WORLD_SCENE, &[], &team()),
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
        on_dungeon_loaded(&mut harness.world, player, DungeonId(DUNGEON)).unwrap();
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
        enter(&mut harness, &[], &team()).unwrap();
        on_dungeon_loaded(&mut harness.world, player, DungeonId(DUNGEON)).unwrap();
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
        enter(&mut harness, &cards, &team()).unwrap();
        harness.sent();
        on_dungeon_loaded(&mut harness.world, player, DungeonId(DUNGEON)).unwrap();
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
    fn a_stage_record_keeps_the_best_difficulty_time_and_rounds() {
        let mut detail = RogueDiaryDetailBin::default();
        detail
            .stages
            .push(RogueDiaryStageBin { stage_id: 1, ..Default::default() });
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

    /// Round 1 cleared hard then normal, repaired keeping held card 2 for its 200 coins.
    fn repaired_keeping_card_2(harness: &mut Harness) {
        let player = harness.player;

        clear_room(harness, true).unwrap();
        clear_room(harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();

        let fresh = [member(SPARE, false)];
        finish_repair(&mut harness.world, player, &[2], &fresh).unwrap();
    }

    fn monster(monster_id: u32, level: u32) -> Uint32Pair {
        Uint32Pair {
            key: monster_id,
            value: level,
            ..Uint32Pair::default()
        }
    }

    #[test]
    fn an_entry_needs_the_previews_world_or_room_scene() {
        let mut harness = started(1);
        let player = harness.player;
        let drawn = progress(&harness).optional_cards;
        let world = &mut harness.world;

        let refused = enter_dungeon(world, player, SceneId(3), &drawn[..1], &team());
        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(!progress(&harness).is_have_enter_dungeon);

        let world = &mut harness.world;
        let room_scene = SceneId(20130);
        assert!(enter_dungeon(world, player, room_scene, &drawn[..1], &team()).is_ok());
    }

    #[test]
    fn loading_another_dungeon_than_the_progresss_is_refused_and_drops_the_run() {
        let mut harness = started(1);
        let player = harness.player;
        let drawn = progress(&harness).optional_cards;
        enter(&mut harness, &drawn[..1], &team()).unwrap();

        let loaded = on_dungeon_loaded(&mut harness.world, player, DungeonId(NEXT_DUNGEON));

        assert_eq!(loaded, Err(Retcode::FAIL));
        let detail = read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY));
        assert!(detail.unwrap().progress.is_none());
        assert!(harness.world.get::<RogueDiaryRuntime>(player).is_none());
        assert!(events(&mut harness).is_empty());
    }

    #[test]
    fn loading_raises_the_first_rooms_fight_gadget_and_attaches_the_held_cards() {
        let mut harness = running_with(started(FIXED_DRAW_STAGE), &[2, 7]);

        let fight_gadget = (GROUPS[0], RogueDiaryEvent::CreateFightGadget, [1, 0, 0]);
        assert_eq!(events(&mut harness), [fight_gadget]);
        let attach = (
            AbilityGroupChange::Attach,
            groups(&[ROGUE_DIARY_TEAM_GROUP]),
            groups(&[ROGUE_DIARY_AVATAR_GROUP]),
        );
        assert_eq!(buff_changes(&mut harness), [attach]);
    }

    #[test]
    fn only_ability_cards_with_a_group_in_the_pack_give_buffs() {
        let data = pack();
        let (team, avatars) = card_groups(&data, &[2, 7, 8, 9, 99]);
        assert_eq!(team, [ROGUE_DIARY_TEAM_GROUP]);
        assert_eq!(avatars, [ROGUE_DIARY_AVATAR_GROUP]);
    }

    #[test]
    fn a_started_room_raises_its_fight_with_its_tide_challenge_and_hp_correction() {
        let mut harness = running(1);
        let player = harness.player;
        events(&mut harness);

        start_room(&mut harness.world, player, true).unwrap();

        let hard = [HARD_TIDE, HARD_CHALLENGE, 10];
        assert_eq!(
            events(&mut harness),
            [(GROUPS[0], RogueDiaryEvent::StartFight, hard)]
        );
        finish_room(&mut harness.world, player, GROUPS[0], true).unwrap();

        let fight_gadget = (GROUPS[0], RogueDiaryEvent::CreateFightGadget, [1, 0, 0]);
        assert_eq!(events(&mut harness), [fight_gadget]);
        start_room(&mut harness.world, player, false).unwrap();

        let normal = [33001, 0, 10];
        assert_eq!(
            events(&mut harness),
            [(GROUPS[0], RogueDiaryEvent::StartFight, normal)]
        );
    }

    #[test]
    fn a_won_room_opens_access_then_raises_the_next_groups_fight_and_a_rounds_end_the_repair() {
        let mut harness = running(1);
        events(&mut harness);

        clear_room(&mut harness, false).unwrap();
        let won_first = [
            (GROUPS[0], RogueDiaryEvent::StartFight, [33001, 0, 10]),
            (GROUPS[0], RogueDiaryEvent::OpenAccess, [0, 0, 0]),
            (GROUPS[1], RogueDiaryEvent::CreateFightGadget, [0, 0, 0]),
        ];
        assert_eq!(events(&mut harness), won_first);

        clear_room(&mut harness, false).unwrap();
        let won_last = [
            (GROUPS[1], RogueDiaryEvent::StartFight, [33002, 0, 10]),
            (GROUPS[1], RogueDiaryEvent::CreateRepairGadget, [0, 0, 0]),
        ];
        assert_eq!(events(&mut harness), won_last);
    }

    #[test]
    fn a_finished_repair_swaps_the_card_buffs_and_raises_the_next_rounds_fight_gadget() {
        let mut harness = running_with(started(FIXED_DRAW_STAGE), &[2, 7]);
        buff_changes(&mut harness);

        repaired_keeping_card_2(&mut harness);

        let swapped = [
            (
                AbilityGroupChange::Detach,
                groups(&[ROGUE_DIARY_TEAM_GROUP]),
                groups(&[ROGUE_DIARY_AVATAR_GROUP]),
            ),
            (
                AbilityGroupChange::Attach,
                Vec::new(),
                groups(&[ROGUE_DIARY_AVATAR_GROUP]),
            ),
        ];
        assert_eq!(buff_changes(&mut harness), swapped);
        let raised = events(&mut harness);
        let after_repair = [
            (GROUPS[1], RogueDiaryEvent::OpenAccess, [0, 0, 0]),
            (GROUPS[0], RogueDiaryEvent::CreateFightGadget, [1, 0, 0]),
        ];
        assert_eq!(raised[raised.len() - 2..], after_repair);
    }

    #[test]
    fn the_boss_rooms_fight_gadget_says_so() {
        let mut harness = running(1);

        to_the_last_room(&mut harness);

        let last = events(&mut harness).pop();
        let boss_gadget = (GROUPS[1], RogueDiaryEvent::CreateFightGadget, [0, 1, 0]);
        assert_eq!(last, Some(boss_gadget));
    }

    #[test]
    fn a_repair_after_a_dungeons_last_room_only_opens_its_exit() {
        let mut harness = running(4);
        let player = harness.player;

        to_the_last_room(&mut harness);
        clear_room(&mut harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();
        events(&mut harness);

        finish_repair(&mut harness.world, player, &[], &team()).unwrap();

        let exit = (GROUPS[1], RogueDiaryEvent::OpenAccess, [1, 0, 0]);
        assert_eq!(events(&mut harness), [exit]);
    }

    #[test]
    fn a_reload_after_a_fought_round_raises_the_repair_gadget_and_the_buffs_again() {
        let mut harness = running_with(started(FIXED_DRAW_STAGE), &[2, 7]);
        let player = harness.player;

        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();
        buff_changes(&mut harness);
        events(&mut harness);

        on_dungeon_left(&mut harness.world, player);
        on_dungeon_loaded(&mut harness.world, player, DungeonId(DUNGEON)).unwrap();

        let team_group = groups(&[ROGUE_DIARY_TEAM_GROUP]);
        let avatar_group = groups(&[ROGUE_DIARY_AVATAR_GROUP]);
        let detach = (
            AbilityGroupChange::Detach,
            team_group.clone(),
            avatar_group.clone(),
        );
        let attach = (AbilityGroupChange::Attach, team_group, avatar_group);
        assert_eq!(buff_changes(&mut harness), [detach, attach]);

        let repair_gadget = (GROUPS[1], RogueDiaryEvent::CreateRepairGadget, [0, 0, 0]);
        assert_eq!(events(&mut harness), [repair_gadget]);
    }

    #[test]
    fn the_settle_and_leaving_leave_none_of_the_held_cards_buffs_on() {
        let mut harness = running_with(started(FIXED_DRAW_STAGE), &[2, 7]);
        let player = harness.player;

        repaired_keeping_card_2(&mut harness);
        clear_room(&mut harness, true).unwrap();

        let mut changes = buff_changes(&mut harness);
        assert_eq!(
            held_groups(&changes),
            BTreeSet::from([ROGUE_DIARY_AVATAR_GROUP.to_owned()])
        );

        clear_room(&mut harness, false).unwrap();
        changes.extend(buff_changes(&mut harness));
        assert!(held_groups(&changes).is_empty());
        on_dungeon_left(&mut harness.world, player);
        changes.extend(buff_changes(&mut harness));

        assert!(held_groups(&changes).is_empty());
        assert_eq!(harness.sent_of::<RogueDiaryDungeonSettleNotify>().len(), 1);
    }

    #[test]
    fn leaving_a_closed_diary_still_detaches_the_held_cards_buffs() {
        let mut harness = running_with(started(FIXED_DRAW_STAGE), &[2, 7]);
        let player = harness.player;

        buff_changes(&mut harness);

        let mut detail =
            read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY)).unwrap();
        detail.is_content_closed = true;
        write_detail(&mut harness.world, player, ActivityId(DIARY), &detail);

        on_dungeon_left(&mut harness.world, player);

        let detach = (
            AbilityGroupChange::Detach,
            groups(&[ROGUE_DIARY_TEAM_GROUP]),
            groups(&[ROGUE_DIARY_AVATAR_GROUP]),
        );
        assert_eq!(buff_changes(&mut harness), [detach]);
        assert!(harness.world.get::<RogueDiaryRuntime>(player).is_none());
    }

    #[test]
    fn reloading_a_fought_and_repaired_round_is_refused_and_drops_the_run() {
        let mut harness = running(4);
        let player = harness.player;

        to_the_last_room(&mut harness);
        clear_room(&mut harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();
        finish_repair(&mut harness.world, player, &[], &team()).unwrap();
        on_dungeon_left(&mut harness.world, player);
        buff_changes(&mut harness);
        events(&mut harness);

        let loaded = on_dungeon_loaded(&mut harness.world, player, DungeonId(DUNGEON));

        assert_eq!(loaded, Err(Retcode::FAIL));

        let detail = read_detail::<RogueDiaryDetailBin>(&harness.world, player, ActivityId(DIARY));
        assert!(detail.unwrap().progress.is_none());
        assert!(harness.world.get::<RogueDiaryRuntime>(player).is_none());
        assert!(events(&mut harness).is_empty());
        assert!(buff_changes(&mut harness).is_empty());
    }

    #[test]
    fn a_hard_start_without_a_hard_tide_fights_the_normal_one_with_the_challenge() {
        let mut harness = running(1);
        let player = harness.player;

        clear_room(&mut harness, false).unwrap();
        clear_room(&mut harness, false).unwrap();
        repair_info(&mut harness.world, player).unwrap();

        let drawn = progress(&harness).optional_cards;
        let fresh = [member(SPARE, false)];
        finish_repair(&mut harness.world, player, &drawn[..1], &fresh).unwrap();
        events(&mut harness);

        start_room(&mut harness.world, player, true).unwrap();

        let round_2_hard = [33003, NO_HARD_TIDE_CHALLENGE, 20];
        assert_eq!(
            events(&mut harness),
            [(GROUPS[0], RogueDiaryEvent::StartFight, round_2_hard)]
        );
    }

    #[test]
    fn an_activity_without_a_preview_row_has_no_entry_scene() {
        let data = pack();
        let without_row = check_entry_scene(&data, ActivityId(DIARY + 1), WORLD_SCENE);
        assert_eq!(without_row, Err(Retcode::FAIL));
        assert_eq!(
            check_entry_scene(&data, ActivityId(DIARY), WORLD_SCENE),
            Ok(())
        );
    }

    #[test]
    fn a_rooms_info_lists_its_pool_monsters_once_each_at_the_dungeons_revise_level() {
        let mut harness = running(1);

        let info = harness.sent_of::<RogueDiaryDungeonInfoNotify>();
        let rooms = &info.last().expect("the dungeon info").room_list;

        let first = RogueDiaryRoomInfo {
            config_id: 33001,
            is_boss: false,
            monster_list: vec![
                monster(21010301, 21),
                monster(21010501, 23),
                monster(21020101, 25),
            ],
            ..RogueDiaryRoomInfo::default()
        };

        assert_eq!(rooms[..], [first, RogueDiaryRoomInfo::default()]);
    }

    #[test]
    fn a_dungeons_last_room_lists_the_next_dungeons_rooms_once_its_repair_is_drawn() {
        let mut harness = running(4);
        let player = harness.player;
        to_the_last_room(&mut harness);
        clear_room(&mut harness, false).unwrap();
        harness.sent();

        repair_info(&mut harness.world, player).unwrap();

        let info = harness.sent_of::<RogueDiaryDungeonInfoNotify>();
        let rooms = &info.last().expect("the dungeon info").room_list;
        let first = rooms.iter().find(|room| room.config_id == 33001);
        let levels: Vec<u32> = first
            .expect("room 33001 of the next dungeon")
            .monster_list
            .iter()
            .map(|monster| monster.value)
            .collect();
        assert_eq!(levels, [31, 33, 35]);
    }
}
