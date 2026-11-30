//! Expeditions: sending avatars out, their timers, calling them back and the rewards.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AvatarExpeditionAllDataReq, AvatarExpeditionAllDataRsp,
    AvatarExpeditionBasicInfo, AvatarExpeditionCallBackReq, AvatarExpeditionCallBackRsp,
    AvatarExpeditionDataNotify, AvatarExpeditionGetRewardReq, AvatarExpeditionGetRewardRsp,
    AvatarExpeditionInfo, AvatarExpeditionItemData, AvatarExpeditionStartReq,
    AvatarExpeditionStartRsp, AvatarExpeditionState, ItemParam, Retcode,
};
use open_shen_resources::{ExpeditionOpenCondType, ExpeditionRow, ProudSkillRow};
use open_shen_types::{
    AvatarId, Guid, ItemCount, ItemId, ItemLimitType, LifeState, PointId, SceneId, Uid, UnixMillis,
};
use tracing::{debug, error, warn};

use super::{avatars, by_guid, choose_avatar, is_formal, life_state};
use crate::basic::cond::{self, CondKey, CondKind};
use crate::basic::open_state::OpenStateId;
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{ActionReason, check_loose, grant, roll_drop};

const OPEN_STATE_EXPEDITION: OpenStateId = OpenStateId(39);
const INIT_LIMIT: &str = "CONST_VALUE_EXPEDITION_INIT_LIMIT";
const HOUR: Duration = Duration::from_secs(3600);
const SHORTEN_TIME: &str = "PROUD_EFFECT_EXPEDITION_SHORTEN_TIME";
const EXTRA_OUTPUT: &str = "PROUD_EFFECT_EXPEDITION_EXTRA_OUTPUT";
/// Official `randomExtraItemsForLifeEffectTalent` pads the share by one `f32` epsilon.
const SHARE_EPSILON: f32 = f32::EPSILON;
/// Official rolls the share's fraction only above this.
const FRACTION_FLOOR: f32 = 1e-4;
const FRACTION_SCALE: u32 = 1_000_000;

/// Formal avatars away or back from one; absent is the client's `NONE`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct AvatarExpedition {
    pub state: ExpeditionState,
    pub id: u32,
    pub hours: u32,
    pub started: UnixMillis,
    /// Fixed at the start from the avatar's proud skills, as official.
    pub shorten_ratio: f32,
}

/// The client's `AvatarExpeditionState` past `NONE`; official never sets `LOCKED`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ExpeditionState {
    Doing = 1,
    FinishWaitReward = 2,
    CallbackWaitReward = 3,
}

impl ExpeditionState {
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Doing),
            2 => Some(Self::FinishWaitReward),
            3 => Some(Self::CallbackWaitReward),
            _ => None,
        }
    }
}

impl AvatarExpedition {
    fn ends(&self) -> UnixMillis {
        let duration = expedition_duration(self.hours, self.shorten_ratio);
        self.started.saturating_add(duration)
    }

    fn info(&self) -> AvatarExpeditionInfo {
        AvatarExpeditionInfo {
            state: AvatarExpeditionState(self.state as i32),
            exp_id: self.id,
            hour_time: self.hours,
            start_time: self.started.as_secs() as u32,
            shorten_ratio: self.shorten_ratio,
            ..Default::default()
        }
    }
}

/// One avatar and the expedition and hours asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StartEntry {
    guid: Guid,
    id: u32,
    hours: u32,
}

impl StartEntry {
    fn basic_info(&self) -> AvatarExpeditionBasicInfo {
        AvatarExpeditionBasicInfo {
            avatar_guid: self.guid.0,
            exp_id: self.id,
            hour_time: self.hours,
            ..Default::default()
        }
    }
}

/// Built only by `check_start`.
#[derive(Debug)]
pub struct StartPlan {
    avatar: Entity,
    id: u32,
    hours: u32,
}

/// Official `getAvatarExpeditionCountLimit`: `init` plus each `adds` entry at or below `level`.
pub fn expedition_slots(init: u32, adds: impl IntoIterator<Item = (u32, u32)>, level: u32) -> u32 {
    adds.into_iter()
        .filter(|(at, _)| *at <= level)
        .fold(init, |slots, (_, add)| slots.saturating_add(add))
}

fn slot_limit(world: &World, player: Entity) -> u32 {
    let data = &world.resource::<GameData>().0;
    let init = data
        .item()
        .const_values
        .get(INIT_LIMIT)
        .and_then(|values| values.first()?.parse().ok())
        .unwrap_or(0);
    let adds = data
        .avatar()
        .player_levels
        .iter()
        .map(|row| (row.level, row.expedition_limit_add));

    expedition_slots(init, adds, crate::basic::level(world, player))
}

/// Official `hourToSec`: the ratio clamped to 0..=1, and never under a second.
pub fn expedition_duration(hours: u32, shorten_ratio: f32) -> Duration {
    let kept = 1.0 - shorten_ratio.clamp(0.0, 1.0);
    let secs = (kept * (hours as f32 * HOUR.as_secs_f32())) as u64;
    Duration::from_secs(secs.max(1))
}

/// Official `startExpedition`: the city's best `SHORTEN_TIME` ratio among the skills, at most 1.
pub fn shorten_ratio<'a>(city_id: u32, skills: impl IntoIterator<Item = &'a ProudSkillRow>) -> f32 {
    skills
        .into_iter()
        .filter(|row| row.life_effect_type == SHORTEN_TIME)
        .filter_map(shorten_effect)
        .filter(|(city, _)| *city == city_id)
        .fold(0.0, |best: f32, (_, ratio)| best.max(ratio))
        .min(1.0)
}

/// Official `rewriteLifeEffectConfig`: the city, then the ratio; a malformed row is skipped.
fn shorten_effect(row: &ProudSkillRow) -> Option<(u32, f32)> {
    let params = &row.life_effect_params;
    let city = params.first()?.trim().parse().ok()?;
    let ratio = params.get(1)?.trim().parse().ok()?;
    Some((city, ratio))
}

/// Official `LifeEffectExpeditionExtraOutput` from its params: city, hours, chance, ratio.
struct ExtraOutput {
    city_id: u32,
    hours: u32,
    chance_per_10000: u32,
    ratio: f32,
}

/// A malformed row is skipped, as official load drops it.
fn extra_output(row: &ProudSkillRow) -> Option<ExtraOutput> {
    if row.life_effect_type != EXTRA_OUTPUT {
        return None;
    }
    let [city_id, hours, chance, ratio, ..] = &row.life_effect_params[..] else {
        return None;
    };

    Some(ExtraOutput {
        city_id: city_id.trim().parse().ok()?,
        hours: hours.trim().parse().ok()?,
        chance_per_10000: chance.trim().parse().ok()?,
        ratio: ratio.trim().parse().ok()?,
    })
}

/// Official `takeReward`: the best ratio in (0, 1) among the city's skills for the hours that hit.
fn extra_ratio<'a>(
    city_id: u32,
    hours: u32,
    skills: impl IntoIterator<Item = &'a ProudSkillRow>,
    rng: &mut WorldRng,
) -> f32 {
    let mut best: f32 = 0.0;
    for extra in skills.into_iter().filter_map(extra_output) {
        if extra.city_id != city_id || extra.hours != hours {
            continue;
        }
        if !rng.chance(extra.chance_per_10000, 10_000) {
            continue;
        }
        if extra.ratio > 0.0 && extra.ratio < 1.0 {
            best = best.max(extra.ratio);
        } else {
            warn!(
                "expedition extra output ratio {} is outside (0, 1)",
                extra.ratio
            );
        }
    }

    best
}

/// Official `randomExtraItemsForLifeEffectTalent` for one batch, its fraction rolled.
fn extra_share(
    reward: &BTreeMap<ItemId, u32>,
    ratio: f32,
    rng: &mut WorldRng,
) -> BTreeMap<ItemId, u32> {
    let total = reward
        .values()
        .fold(0u32, |sum, count| sum.saturating_add(*count));
    if total == 0 {
        return BTreeMap::new();
    }

    let share = ratio * total as f32 + SHARE_EPSILON;
    let mut to_return = 1;
    if share >= 1.0 {
        let fraction = share - share.trunc();
        let rolled = fraction > FRACTION_FLOOR
            && rng.chance((fraction * FRACTION_SCALE as f32) as u32, FRACTION_SCALE);
        to_return = share as u32 + u32::from(rolled);
    }

    let mut back = BTreeMap::new();
    let mut weights = Vec::new();
    let mut given: u64 = 0;
    for (&item, &count) in reward {
        let scaled = u64::from(to_return) * u64::from(count);
        let whole = (scaled / u64::from(total)) as u32;
        back.insert(item, whole);
        weights.push((item, (scaled % u64::from(total)) as u32));
        given += u64::from(whole);
    }
    for _ in 0..reward.len() {
        let total_weight: u32 = weights.iter().map(|(_, weight)| weight).sum();
        if given >= u64::from(to_return) || total_weight == 0 {
            break;
        }
        let mut pick = rng.range(1..=total_weight);
        for (item, weight) in &mut weights {
            if pick <= *weight {
                *back.entry(*item).or_default() += 1;
                *weight = 0;
                given += 1;
                break;
            }
            pick -= *weight;
        }
    }
    back.retain(|_, count| *count > 0);

    back
}

/// Official `isExpeditionOpened`: every cond with a non-zero `para` holds.
fn is_opened(world: &World, player: Entity, row: &ExpeditionRow) -> bool {
    row.open_condition_vec
        .iter()
        .filter(|cond| cond.para != 0)
        .all(|cond| match cond.cond_type {
            ExpeditionOpenCondType::Level => crate::basic::level(world, player) >= cond.para,
            ExpeditionOpenCondType::Point => crate::scene_progress::is_point_unlocked(
                world,
                player,
                SceneId(cond.para2),
                PointId(cond.para),
            ),
            ExpeditionOpenCondType::Quest => {
                let key = CondKey {
                    kind: CondKind::QuestFinished,
                    params: [cond.para, 0],
                };
                cond::eval(world, player, key)
            }
            ExpeditionOpenCondType::Unknown => false,
        })
}

fn away(world: &World, player: Entity) -> impl Iterator<Item = (Entity, AvatarExpedition)> + '_ {
    avatars(world, player).into_iter().filter_map(|avatar| {
        let expedition = world.get::<AvatarExpedition>(avatar)?;
        Some((avatar, *expedition))
    })
}

/// The opening expedition's official `isAvatarInExpedition`; feature-activity installs it.
#[derive(Resource, Clone, Copy)]
pub struct ExpeditionPathAvatars(pub fn(&World, Entity, AvatarId) -> bool);

/// False when no feature installed the check.
fn on_expedition_path(world: &World, player: Entity, avatar: Entity) -> bool {
    let Some(check) = world.get_resource::<ExpeditionPathAvatars>() else {
        return false;
    };

    let avatar_id = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id);
    avatar_id.is_some_and(|avatar_id| (check.0)(world, player, avatar_id))
}

/// Official `onAvatarExpeditionStartReq`'s checks; the life state is the world view's.
pub fn check_start(
    world: &World,
    player: Entity,
    guid: Guid,
    id: u32,
    hours: u32,
) -> Result<StartPlan, Retcode> {
    if !crate::basic::is_open(world, player, OPEN_STATE_EXPEDITION) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    if away(world, player).count() >= slot_limit(world, player) as usize {
        return Err(Retcode::AVATAR_EXPEDITION_COUNT_LIMIT);
    }
    if away(world, player).any(|(_, expedition)| expedition.id == id) {
        return Err(Retcode::FAIL);
    }
    let avatar = by_guid(world, player, guid)
        .filter(|avatar| is_formal(world, *avatar))
        .ok_or(Retcode::FAIL)?;
    if life_state(world, avatar) != LifeState::Alive {
        return Err(Retcode::AVATAR_EXPEDITION_AVATAR_DIE);
    }
    if choose_avatar(world, player) == Some(guid) {
        return Err(Retcode::AVATAR_EXPEDITION_MAIN_FORBID);
    }
    if on_expedition_path(world, player, avatar) {
        return Err(Retcode::FAIL);
    }

    if world.get::<AvatarExpedition>(avatar).is_some() {
        return Err(Retcode::FAIL);
    }
    let data = &world.resource::<GameData>().0;
    let row = data.avatar().expeditions.get(id).ok_or(Retcode::FAIL)?;
    if !is_opened(world, player, row) {
        return Err(Retcode::FAIL);
    }
    if !row
        .time_reward_vec
        .iter()
        .any(|reward| reward.htime == hours)
    {
        return Err(Retcode::FAIL);
    }
    Ok(StartPlan { avatar, id, hours })
}

pub fn start(world: &mut World, plan: StartPlan) {
    let expedition = AvatarExpedition {
        state: ExpeditionState::Doing,
        id: plan.id,
        hours: plan.hours,
        started: world.resource::<WallClock>().now(),
        shorten_ratio: avatar_shorten_ratio(world, plan.avatar, plan.id),
    };
    world.entity_mut(plan.avatar).insert(expedition);
    schedule_finish(world, plan.avatar, expedition.ends());

    let (Some((player, _)), Some(guid)) = (
        owner_of(world, plan.avatar),
        world.get::<ObjectGuid>(plan.avatar),
    ) else {
        return;
    };
    let started = PlayerEventKind::ExpeditionStarted {
        guid: guid.0,
        expedition_id: plan.id,
    };
    emit_player(world, player, started);
}

fn avatar_shorten_ratio(world: &World, avatar: Entity, id: u32) -> f32 {
    let tables = world.resource::<GameData>().0.avatar();
    let Some(row) = tables.expeditions.get(id) else {
        return 0.0;
    };
    let skills = super::level::inherent_proud(world, avatar);
    let rows = skills
        .iter()
        .filter_map(|skill| tables.proud_skills.get(*skill));

    shorten_ratio(row.city_id, rows)
}

/// The 7.2 client's `basic_info_list`, or the single entry older clients send.
fn requested_starts(req: &AvatarExpeditionStartReq) -> Vec<StartEntry> {
    if req.basic_info_list.is_empty() {
        return vec![StartEntry {
            guid: Guid(req.avatar_guid),
            id: req.exp_id,
            hours: req.hour_time,
        }];
    }
    req.basic_info_list
        .iter()
        .map(|info| StartEntry {
            guid: Guid(info.avatar_guid),
            id: info.exp_id,
            hours: info.hour_time,
        })
        .collect()
}

/// Starts each entry in turn and lists the refusals in order; the first refusal if none start.
fn start_all(
    world: &mut World,
    player: Entity,
    entries: &[StartEntry],
) -> Result<(Vec<StartEntry>, Vec<Retcode>), Retcode> {
    let mut started = Vec::new();
    let mut refusals = Vec::new();
    for entry in entries {
        match check_start(world, player, entry.guid, entry.id, entry.hours) {
            Ok(plan) => {
                start(world, plan);
                started.push(*entry);
            }
            Err(retcode) => {
                debug!(
                    "expedition {} of avatar {} refused with {}",
                    entry.id, entry.guid, retcode.0
                );
                refusals.push(retcode);
            }
        }
    }

    if started.is_empty() {
        return Err(refusals.first().copied().unwrap_or(Retcode::FAIL));
    }

    Ok((started, refusals))
}

fn schedule_finish(world: &mut World, avatar: Entity, ends: UnixMillis) {
    let now = world.resource::<WallClock>().now();
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: ends.saturating_since(now),
        repeat: Repeat::Once,
        owner: avatar,
        callback: on_finish,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        error!("expedition timer for {avatar} not scheduled: {error}");
    }
}

/// Fired before the end (a clock rewind, or a called back expedition's timer), it re-arms.
fn on_finish(world: &mut World, fired: Fired) {
    let avatar = fired.owner;
    if restart_if_ahead(world, avatar) {
        return;
    }
    if !finish_if_due(world, avatar) {
        rearm_if_doing(world, avatar);
        return;
    }
    let (Some((player, uid)), Some(guid)) =
        (owner_of(world, avatar), world.get::<ObjectGuid>(avatar))
    else {
        return;
    };
    let guid = guid.0;
    let Some(expedition) = world.get::<AvatarExpedition>(avatar).copied() else {
        return;
    };

    let notify = AvatarExpeditionDataNotify {
        expedition_info_map: BTreeMap::from([(guid.0, expedition.info())]),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);

    let finished = PlayerEventKind::ExpeditionFinished {
        guid,
        expedition_id: expedition.id,
    };
    emit_player(world, player, finished);
}

/// A running expedition keeps the time it had left and is sent again.
pub(super) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let mut running = world.query::<(Entity, &ObjectGuid, &mut AvatarExpedition)>();
    let mut moved = Vec::new();
    for (avatar, guid, mut expedition) in running.iter_mut(world) {
        if expedition.state == ExpeditionState::Doing {
            expedition.started = expedition.started.saturating_sub(rewound.back);
            moved.push((avatar, guid.0, *expedition));
        }
    }

    let mut by_owner: BTreeMap<Uid, BTreeMap<u64, AvatarExpeditionInfo>> = BTreeMap::new();
    for (avatar, guid, expedition) in moved {
        // A timer the rewind's own wake fired before this ran re-armed at the old end.
        schedule_finish(world, avatar, expedition.ends());
        if let Some((_, uid)) = owner_of(world, avatar) {
            by_owner
                .entry(uid)
                .or_default()
                .insert(guid.0, expedition.info());
        }
    }
    for (uid, expedition_info_map) in by_owner {
        let notify = AvatarExpeditionDataNotify {
            expedition_info_map,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

fn finish_if_due(world: &mut World, avatar: Entity) -> bool {
    let now = world.resource::<WallClock>().now();
    let Some(mut expedition) = world.get_mut::<AvatarExpedition>(avatar) else {
        return false;
    };
    if expedition.state != ExpeditionState::Doing || expedition.ends() > now {
        return false;
    }
    expedition.state = ExpeditionState::FinishWaitReward;
    true
}

/// A start later than now was stamped before the admin clock went back; it starts again now.
fn restart_if_ahead(world: &mut World, avatar: Entity) -> bool {
    let now = world.resource::<WallClock>().now();
    let Some(mut expedition) = world.get_mut::<AvatarExpedition>(avatar) else {
        return false;
    };
    if expedition.state != ExpeditionState::Doing || expedition.started <= now {
        return false;
    }

    expedition.started = now;
    let ends = expedition.ends();
    schedule_finish(world, avatar, ends);

    true
}

/// `Spawned`: a finished expedition waits for its reward silently, a running one is rescheduled.
pub(super) fn resume(world: &mut World, avatar: Entity) {
    if restart_if_ahead(world, avatar) || finish_if_due(world, avatar) {
        return;
    }
    rearm_if_doing(world, avatar);
}

fn rearm_if_doing(world: &mut World, avatar: Entity) {
    let Some(expedition) = world.get::<AvatarExpedition>(avatar).copied() else {
        return;
    };
    if expedition.state == ExpeditionState::Doing {
        schedule_finish(world, avatar, expedition.ends());
    }
}

/// Official `callBack` on each avatar; an unknown or idle one is skipped.
pub fn call_back(world: &mut World, player: Entity, guids: &[Guid]) {
    for guid in guids {
        let Some(avatar) = by_guid(world, player, *guid).filter(|avatar| is_formal(world, *avatar))
        else {
            continue;
        };
        let Some(expedition) = world.get::<AvatarExpedition>(avatar).copied() else {
            continue;
        };
        match expedition.state {
            ExpeditionState::Doing => {
                world.entity_mut(avatar).remove::<AvatarExpedition>();
            }
            ExpeditionState::FinishWaitReward => {
                let back = AvatarExpedition {
                    state: ExpeditionState::CallbackWaitReward,
                    ..expedition
                };
                world.entity_mut(avatar).insert(back);
            }
            ExpeditionState::CallbackWaitReward => {}
        }
    }
}

/// The hours' drop and what an extra output passive added to it; both are granted.
#[derive(Debug, PartialEq)]
pub struct Taken {
    pub items: Vec<ItemCount>,
    pub extra: Vec<ItemCount>,
}

/// Official `takeReward`: one roll of the hours' drop and its extra share, then the avatar is free.
pub fn take_reward(world: &mut World, player: Entity, guid: Guid) -> Result<Taken, Retcode> {
    let avatar = by_guid(world, player, guid)
        .filter(|avatar| is_formal(world, *avatar))
        .ok_or(Retcode::FAIL)?;
    let expedition = world
        .get::<AvatarExpedition>(avatar)
        .copied()
        .filter(|expedition| expedition.state != ExpeditionState::Doing)
        .ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .avatar()
        .expeditions
        .get(expedition.id)
        .ok_or(Retcode::FAIL)?;
    let reward = row
        .time_reward_vec
        .iter()
        .find(|reward| reward.htime == expedition.hours)
        .ok_or(Retcode::FAIL)?;

    let level = crate::basic::level(world, player);
    let reason = ActionReason::limited(ActionReasonType::EXPEDITION, ItemLimitType::EXPEDITION);
    let rolled = roll_drop(
        world,
        player,
        reward.reward_drop_id,
        1,
        level,
        reason.item_limit,
    );
    let items = rolled.map_err(|error| {
        warn!("{error}; expedition {} keeps its reward", expedition.id);
        Retcode::FAIL
    })?;
    check_loose(world, player, &items, reason)?;
    let extra = extra_items(world, avatar, row.city_id, expedition.hours, &items);
    let mut granted = items.clone();
    granted.extend(extra.iter().copied());
    grant(world, player, &granted, reason);
    world.entity_mut(avatar).remove::<AvatarExpedition>();
    Ok(Taken { items, extra })
}

fn extra_items(
    world: &mut World,
    avatar: Entity,
    city_id: u32,
    hours: u32,
    items: &[ItemCount],
) -> Vec<ItemCount> {
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.avatar().proud_skills;
    let skills = super::level::inherent_proud(world, avatar);
    let mut rng = world.resource_mut::<WorldRng>();
    let skills = skills.iter().filter_map(|skill| rows.get(*skill));
    let ratio = extra_ratio(city_id, hours, skills, &mut rng);
    if ratio <= 0.0 {
        return Vec::new();
    }

    let mut reward = BTreeMap::new();
    for line in items {
        *reward.entry(line.item).or_insert(0u32) += line.count;
    }
    let share = extra_share(&reward, ratio, &mut rng);

    share
        .into_iter()
        .map(|(item, count)| ItemCount { item, count })
        .collect()
}

/// The asked avatar, or with the 7.2 claim-all flag every one waiting for its reward.
pub fn reward_targets(
    asked: Guid,
    claim_all: bool,
    away: impl IntoIterator<Item = (Guid, ExpeditionState)>,
) -> Vec<Guid> {
    if !claim_all {
        return vec![asked];
    }
    let mut waiting: Vec<Guid> = away
        .into_iter()
        .filter(|(_, state)| *state != ExpeditionState::Doing)
        .map(|(guid, _)| guid)
        .collect();
    waiting.sort_unstable();
    waiting
}

/// Every formal avatar with an expedition, the map each response carries.
fn busy_map(world: &World, player: Entity) -> BTreeMap<u64, AvatarExpeditionInfo> {
    away(world, player)
        .filter(|(avatar, _)| is_formal(world, *avatar))
        .filter_map(|(avatar, expedition)| {
            Some((world.get::<ObjectGuid>(avatar)?.0.0, expedition.info()))
        })
        .collect()
}

/// Every formal avatar, idle ones included: the login burst's notify, after the avatar data.
pub(super) fn all_data_notify(world: &World, player: Entity) -> Option<AvatarExpeditionDataNotify> {
    let expedition_info_map: BTreeMap<_, _> = avatars(world, player)
        .into_iter()
        .filter(|avatar| is_formal(world, *avatar))
        .filter_map(|avatar| {
            let guid = world.get::<ObjectGuid>(avatar)?.0.0;
            let info = world
                .get::<AvatarExpedition>(avatar)
                .map(AvatarExpedition::info)
                .unwrap_or_default();
            Some((guid, info))
        })
        .collect();

    (!expedition_info_map.is_empty()).then(|| AvatarExpeditionDataNotify {
        expedition_info_map,
        ..Default::default()
    })
}

pub(crate) fn on_all_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: AvatarExpeditionAllDataReq,
) -> AvatarExpeditionAllDataRsp {
    let player = ctx.player;
    let data = world.resource::<GameData>().0.clone();
    let open_expedition_list = data
        .avatar()
        .expeditions
        .iter()
        .filter(|row| is_opened(world, player, row))
        .map(|row| row.id)
        .collect();
    AvatarExpeditionAllDataRsp {
        open_expedition_list,
        expedition_info_map: busy_map(world, player),
        expedition_count_limit: slot_limit(world, player),
        ..Default::default()
    }
}

pub(crate) fn on_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarExpeditionStartReq,
) -> AvatarExpeditionStartRsp {
    let entries = requested_starts(&req);
    let (started, refusals) = match start_all(world, ctx.player, &entries) {
        Ok(outcome) => outcome,
        Err(retcode) => {
            return AvatarExpeditionStartRsp {
                retcode: retcode.0,
                ..Default::default()
            };
        }
    };
    AvatarExpeditionStartRsp {
        expedition_info_map: busy_map(world, ctx.player),
        basic_info_list: started.iter().map(StartEntry::basic_info).collect(),
        retcode_list: refusals.iter().map(|retcode| retcode.0).collect(),
        ..Default::default()
    }
}

pub(crate) fn on_call_back(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarExpeditionCallBackReq,
) -> AvatarExpeditionCallBackRsp {
    let guids: Vec<Guid> = req.avatar_guid.into_iter().map(Guid).collect();
    call_back(world, ctx.player, &guids);
    AvatarExpeditionCallBackRsp {
        expedition_info_map: busy_map(world, ctx.player),
        ..Default::default()
    }
}

/// The 3.4 client reads `item_list`, the 7.2 client only `item_data_list`; both are filled.
pub(crate) fn on_get_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarExpeditionGetRewardReq,
) -> AvatarExpeditionGetRewardRsp {
    let player = ctx.player;
    let away: Vec<_> = away(world, player)
        .filter(|(avatar, _)| is_formal(world, *avatar))
        .filter_map(|(avatar, expedition)| Some((world.get::<ObjectGuid>(avatar)?.0, expedition)))
        .collect();
    let states = away
        .iter()
        .map(|(guid, expedition)| (*guid, expedition.state));
    let targets = reward_targets(Guid(req.avatar_guid), req.is_claim_all, states);

    let mut item_list = Vec::new();
    let mut extra_item_list = Vec::new();
    let mut item_data_list = Vec::new();
    let mut retcode_list = Vec::new();
    for guid in targets {
        let expedition = away
            .iter()
            .find(|(away_guid, _)| *away_guid == guid)
            .map(|(_, expedition)| *expedition);
        let taken = match take_reward(world, player, guid) {
            Ok(taken) => taken,
            Err(retcode) => {
                warn!(
                    "expedition reward of avatar {guid} refused with {}",
                    retcode.0
                );
                retcode_list.push(retcode.0);
                continue;
            }
        };
        let items = item_params(&taken.items);
        let extra = item_params(&taken.extra);
        item_list.extend(items.iter().cloned());
        extra_item_list.extend(extra.iter().cloned());
        item_data_list.push(AvatarExpeditionItemData {
            item_list: items,
            extra_item_list: extra,
            basic_info: expedition.map(|expedition| AvatarExpeditionBasicInfo {
                avatar_guid: guid.0,
                exp_id: expedition.id,
                hour_time: expedition.hours,
                shorten_ratio: expedition.shorten_ratio,
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    if item_data_list.is_empty() {
        return AvatarExpeditionGetRewardRsp {
            retcode: retcode_list.first().copied().unwrap_or(Retcode::FAIL.0),
            ..Default::default()
        };
    }

    AvatarExpeditionGetRewardRsp {
        item_list,
        extra_item_list,
        item_data_list,
        retcode_list,
        expedition_info_map: busy_map(world, player),
        ..Default::default()
    }
}

fn item_params(lines: &[ItemCount]) -> Vec<ItemParam> {
    let params = lines.iter().map(|line| ItemParam {
        item_id: line.item.0,
        count: line.count,
        ..Default::default()
    });
    params.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::{
        AddNotify, AvatarDepots, ObtainOutcome, ProudSkillId, WorldAvatarView, by_id, obtain,
    };
    use crate::basic::props::{PlayerProp, set_prop};
    use crate::basic::testing::{
        AETHER, EXPEDITION, Harness, LUMINE, NOW, ORE, OTHER_AVATAR, WAYPOINT_EXPEDITION,
    };
    use crate::item::count;
    use crate::scene_progress::tests::{TEYVAT, WAYPOINT};
    use crate::team::tests::born;

    const THREE_HOURS: u64 = 3 * 3_600_000;
    const FOUR_HOURS: u64 = 4 * 3_600_000;
    const WEEK: u64 = 7 * 24 * 3_600_000;
    const NO_ROW: u32 = 9_999_999;

    fn every_item(rsp: &AvatarExpeditionGetRewardRsp) -> Vec<ItemParam> {
        let lists = rsp.item_data_list.iter();
        lists.flat_map(|data| data.item_list.clone()).collect()
    }

    fn at_rank(harness: &mut Harness, level: u32) {
        let player = harness.player;
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
        crate::basic::open_state::recheck_all(&mut harness.world, player);
        harness.settle();
        harness.sent();
    }

    fn obtained(harness: &mut Harness, avatar_id: open_shen_types::AvatarId) -> (Entity, Guid) {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            avatar_id,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        harness.sent();
        (by_id(&harness.world, player, avatar_id).unwrap(), guid)
    }

    fn entry(guid: Guid, id: u32) -> StartEntry {
        StartEntry { guid, id, hours: 4 }
    }

    fn start_req(entries: &[StartEntry]) -> AvatarExpeditionStartReq {
        AvatarExpeditionStartReq {
            basic_info_list: entries.iter().map(StartEntry::basic_info).collect(),
            ..Default::default()
        }
    }

    fn sent_out(harness: &mut Harness, guid: Guid, id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let plan = check_start(&harness.world, player, guid, id, 4)?;
        start(&mut harness.world, plan);
        Ok(())
    }

    #[test]
    fn expedition_slots_are_five_from_rank_thirty_six() {
        let adds = [(26, 1), (31, 1), (36, 1), (40, 0)];
        assert_eq!(expedition_slots(2, adds, 25), 2);
        assert_eq!(expedition_slots(2, adds, 26), 3);
        assert_eq!(expedition_slots(2, adds, 35), 4);
        assert_eq!(expedition_slots(2, adds, 36), 5);
        assert_eq!(expedition_slots(2, adds, 60), 5);
    }

    fn life_effect(kind: &str, params: [&str; 2]) -> ProudSkillRow {
        ProudSkillRow {
            life_effect_type: kind.to_owned(),
            life_effect_params: params.iter().map(|param| (*param).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_shorten_ratio_is_the_best_one_for_the_expedition_s_city() {
        let fischl = life_effect(SHORTEN_TIME, ["1", "0.25"]);
        let stronger = life_effect(SHORTEN_TIME, ["1", "0.4"]);
        let liyue = life_effect(SHORTEN_TIME, ["2", "0.5"]);
        let output = life_effect("PROUD_EFFECT_EXPEDITION_EXTRA_OUTPUT", ["1", "20"]);
        let malformed = life_effect(SHORTEN_TIME, ["1", ""]);
        let whole = life_effect(SHORTEN_TIME, ["1", "1.5"]);

        assert_eq!(shorten_ratio(1, [&fischl, &liyue, &output]), 0.25);
        assert_eq!(shorten_ratio(1, [&fischl, &stronger]), 0.4);
        assert_eq!(shorten_ratio(3, [&fischl, &liyue]), 0.0);
        assert_eq!(shorten_ratio(1, [&malformed, &output]), 0.0);
        assert_eq!(shorten_ratio(1, [&whole]), 1.0);
    }

    fn extra(params: [&str; 4]) -> ProudSkillRow {
        ProudSkillRow {
            life_effect_type: EXTRA_OUTPUT.to_owned(),
            life_effect_params: params.iter().map(|param| (*param).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_extra_ratio_is_the_best_hit_for_the_city_and_the_hours() {
        let mondstadt = extra(["1", "20", "10000", "0.25"]);
        let stronger = extra(["1", "20", "10000", "0.4"]);
        let liyue = extra(["2", "20", "10000", "0.5"]);
        let shorter = extra(["1", "4", "10000", "0.5"]);
        let never = extra(["1", "20", "0", "0.9"]);
        let whole = extra(["1", "20", "10000", "1"]);
        let malformed = extra(["1", "20", "", "0.5"]);
        let shorten = life_effect(SHORTEN_TIME, ["1", "0.5"]);
        let mut rng = WorldRng::from_seed(1);
        let mut ratio = |hours, skills: &[&ProudSkillRow]| {
            extra_ratio(1, hours, skills.iter().copied(), &mut rng)
        };

        assert_eq!(ratio(20, &[&mondstadt, &liyue, &shorter, &shorten]), 0.25);
        assert_eq!(ratio(20, &[&mondstadt, &stronger]), 0.4);
        assert_eq!(ratio(20, &[&never, &whole, &malformed]), 0.0);
        assert_eq!(ratio(4, &[&mondstadt]), 0.0);
    }

    #[test]
    fn the_extra_share_takes_the_ratio_of_each_item() {
        let reward = BTreeMap::from([(ItemId(1), 16), (ItemId(2), 4)]);
        let mut rng = WorldRng::from_seed(1);

        let share = extra_share(&reward, 0.25, &mut rng);

        assert_eq!(share, BTreeMap::from([(ItemId(1), 4), (ItemId(2), 1)]));
    }

    #[test]
    fn an_extra_share_under_one_unit_still_gives_one() {
        let reward = BTreeMap::from([(ItemId(1), 1)]);
        let mut rng = WorldRng::from_seed(1);

        let share = extra_share(&reward, 0.25, &mut rng);

        assert_eq!(share, BTreeMap::from([(ItemId(1), 1)]));
    }

    #[test]
    fn the_extra_share_rolls_its_fraction_and_hands_leftovers_out_one_each() {
        let ten = BTreeMap::from([(ItemId(1), 10)]);
        let split = BTreeMap::from([(ItemId(1), 3), (ItemId(2), 1)]);
        let mut counts = std::collections::BTreeSet::new();
        let mut split_totals = std::collections::BTreeSet::new();

        for seed in 0..64 {
            let mut rng = WorldRng::from_seed(seed);
            counts.insert(extra_share(&ten, 0.25, &mut rng)[&ItemId(1)]);
            let share = extra_share(&split, 0.25, &mut rng);
            split_totals.insert(share.values().sum::<u32>());
        }

        assert_eq!(counts, std::collections::BTreeSet::from([2, 3]));
        assert_eq!(split_totals, std::collections::BTreeSet::from([1]));
    }

    #[test]
    fn the_duration_takes_the_ratio_off_and_lasts_at_least_a_second() {
        assert_eq!(expedition_duration(4, 0.0), Duration::from_secs(4 * 3600));
        assert_eq!(expedition_duration(4, 0.25), Duration::from_secs(3 * 3600));
        assert_eq!(
            expedition_duration(20, 0.25),
            Duration::from_secs(15 * 3600)
        );
        assert_eq!(expedition_duration(4, -1.0), Duration::from_secs(4 * 3600));
        assert_eq!(expedition_duration(4, 1.0), Duration::from_secs(1));
        assert_eq!(expedition_duration(4, 2.0), Duration::from_secs(1));
    }

    #[test]
    fn a_city_shorten_proud_skill_brings_the_avatar_back_early() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        crate::scene_progress::unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        let (other_avatar, other) = obtained(&mut harness, LUMINE);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        sent_out(&mut harness, other, WAYPOINT_EXPEDITION).unwrap();
        let state = |harness: &Harness, avatar| {
            let expedition = harness.world.get::<AvatarExpedition>(avatar).copied();
            expedition.map(|expedition| expedition.state)
        };

        harness.set_now(UnixMillis(NOW.0 + THREE_HOURS - 1000));
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(state(&harness, avatar), Some(ExpeditionState::Doing));
        harness.set_now(UnixMillis(NOW.0 + THREE_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(
            state(&harness, avatar),
            Some(ExpeditionState::FinishWaitReward)
        );
        assert_eq!(state(&harness, other_avatar), Some(ExpeditionState::Doing));

        let sent = harness.sent();
        let notify = AvatarExpeditionDataNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(notify.expedition_info_map[&guid.0].shorten_ratio, 0.25);
        let away = harness.world.get::<AvatarExpedition>(other_avatar).unwrap();
        assert_eq!(away.shorten_ratio, 0.0);
    }

    #[test]
    fn an_expedition_finishes_after_its_hours_even_across_a_relog() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        let away = harness.world.get::<AvatarExpedition>(avatar).copied();
        assert_eq!(away.map(|away| away.state), Some(ExpeditionState::Doing));

        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        let back = harness.world.get::<AvatarExpedition>(avatar).copied();
        assert_eq!(
            back.map(|back| back.state),
            Some(ExpeditionState::FinishWaitReward)
        );
        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        let notify = AvatarExpeditionDataNotify::try_from(sent[0].clone()).unwrap();
        let info = &notify.expedition_info_map[&guid.0];
        assert_eq!(info.state, AvatarExpeditionState::FINISH_WAIT_REWARD);

        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        let envelope = harness.snapshot();
        let later = UnixMillis(NOW.0 + FOUR_HOURS);
        let restored = Harness::restored(&envelope, later, false);
        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        let back = restored.world.get::<AvatarExpedition>(avatar).copied();
        assert_eq!(
            back.map(|back| back.state),
            Some(ExpeditionState::FinishWaitReward)
        );
        assert_eq!(
            back.map(|back| (back.id, back.hours)),
            Some((EXPEDITION, 4))
        );
    }

    #[test]
    fn an_expedition_the_timer_finishes_tells_the_watchers() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();

        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();

        let finished = PlayerEventKind::ExpeditionFinished {
            guid,
            expedition_id: EXPEDITION,
        };
        assert!(harness.events().contains(&finished));
    }

    #[test]
    fn each_avatar_sent_out_tells_the_watchers() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);

        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        harness.settle();

        let started = PlayerEventKind::ExpeditionStarted {
            guid,
            expedition_id: EXPEDITION,
        };
        assert_eq!(
            harness
                .events()
                .iter()
                .filter(|kind| **kind == started)
                .count(),
            1
        );
    }

    #[test]
    fn a_running_expedition_is_rescheduled_on_load() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, UnixMillis(NOW.0 + 1000), false);
        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        let away = restored.world.get::<AvatarExpedition>(avatar).copied();
        assert_eq!(away.map(|away| away.state), Some(ExpeditionState::Doing));
        restored.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut restored.world, &mut |_| {});
        let back = restored.world.get::<AvatarExpedition>(avatar).copied();
        assert_eq!(
            back.map(|back| back.state),
            Some(ExpeditionState::FinishWaitReward)
        );
    }

    #[test]
    fn an_expedition_started_before_the_clock_went_back_restarts_on_load() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        harness.set_now(UnixMillis(NOW.0 + WEEK));
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        let away = restored.world.get::<AvatarExpedition>(avatar).copied();
        restored.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut restored.world, &mut |_| {});
        let back = restored.world.get::<AvatarExpedition>(avatar).copied();

        assert_eq!(away.map(|away| away.started), Some(NOW));
        assert_eq!(
            back.map(|back| back.state),
            Some(ExpeditionState::FinishWaitReward)
        );
    }

    #[test]
    fn an_expedition_still_running_when_the_clock_went_back_finishes_at_its_end() {
        const HOUR: u64 = 3_600_000;
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        harness.set_now(UnixMillis(NOW.0 + HOUR));
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        let ends = harness
            .world
            .get::<AvatarExpedition>(avatar)
            .unwrap()
            .ends();
        let state = |harness: &Harness| {
            let expedition = harness.world.get::<AvatarExpedition>(avatar).copied();
            expedition.map(|expedition| expedition.state)
        };

        harness.set_now(UnixMillis(NOW.0 + 3 * HOUR));
        rewind_wall_clock(&mut harness.world, UnixMillis(NOW.0 + 2 * HOUR));
        harness.set_now(UnixMillis(ends.0 - HOUR));
        fire_due(&mut harness.world, &mut |_| {});
        let early = state(&harness);
        harness.set_now(ends);
        fire_due(&mut harness.world, &mut |_| {});

        assert_eq!(early, Some(ExpeditionState::Doing));
        assert_eq!(state(&harness), Some(ExpeditionState::FinishWaitReward));
    }

    #[test]
    fn a_clock_set_back_keeps_a_running_expedition_its_remaining_time_and_resends_it() {
        const HOUR: Duration = Duration::from_secs(3600);
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        let expedition = *harness.world.get::<AvatarExpedition>(avatar).unwrap();
        harness.sent();

        rewind_wall_clock(&mut harness.world, NOW.saturating_sub(HOUR));
        harness.settle();
        let resent: Vec<_> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| AvatarExpeditionDataNotify::try_from(packet).ok())
            .collect();
        harness.set_now(expedition.ends().saturating_sub(HOUR));
        fire_due(&mut harness.world, &mut |_| {});

        let moved = expedition.started.saturating_sub(HOUR);
        assert_eq!(resent.len(), 1);
        let info = &resent[0].expedition_info_map[&guid.0];
        assert_eq!(info.start_time, moved.as_secs() as u32);
        let state = harness.world.get::<AvatarExpedition>(avatar).unwrap().state;
        assert_eq!(state, ExpeditionState::FinishWaitReward);
    }

    #[test]
    fn calling_back_gives_no_reward() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();

        call_back(&mut harness.world, player, &[guid, Guid(9)]);

        assert!(harness.world.get::<AvatarExpedition>(avatar).is_none());
        assert_eq!(count(&harness.world, player, ORE), 0);
        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        assert!(harness.world.get::<AvatarExpedition>(avatar).is_none());
        assert_eq!(
            take_reward(&mut harness.world, player, guid),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn calling_back_a_finished_expedition_keeps_its_reward() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});

        call_back(&mut harness.world, player, &[guid]);

        let back = harness.world.get::<AvatarExpedition>(avatar).copied();
        assert_eq!(
            back.map(|back| back.state),
            Some(ExpeditionState::CallbackWaitReward)
        );
        assert_eq!(
            take_reward(&mut harness.world, player, guid)
                .unwrap()
                .items
                .len(),
            1
        );
    }

    #[test]
    fn taking_the_reward_rolls_its_drop_and_frees_the_avatar() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        assert_eq!(
            take_reward(&mut harness.world, player, guid),
            Err(Retcode::FAIL)
        );
        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});

        let items = take_reward(&mut harness.world, player, guid).unwrap().items;

        assert_eq!(
            items,
            [ItemCount {
                item: ORE,
                count: 2
            }]
        );
        assert_eq!(count(&harness.world, player, ORE), 2);
        assert!(harness.world.get::<AvatarExpedition>(avatar).is_none());
        assert!(check_start(&harness.world, player, guid, EXPEDITION, 4).is_ok());
    }

    #[test]
    fn an_extra_output_passive_adds_its_share_of_the_reward() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        let (avatar, guid) = obtained(&mut harness, OTHER_AVATAR);
        let mut depots = harness.world.get_mut::<AvatarDepots>(avatar).unwrap();
        let current = depots.current;
        let state = depots.depots.get_mut(&current).unwrap();
        state.inherent_proud.insert(ProudSkillId(903_201));
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        let ore = |count| ItemCount { item: ORE, count };

        let taken = take_reward(&mut harness.world, player, guid).unwrap();

        assert_eq!((taken.items, taken.extra), (vec![ore(2)], vec![ore(1)]));
        assert_eq!(count(&harness.world, player, ORE), 3);
    }

    #[test]
    fn the_reward_answer_lists_the_items_in_both_the_3_4_and_the_7_2_list() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        let ctx = harness.ctx();
        let req = AvatarExpeditionGetRewardReq {
            avatar_guid: guid.0,
            ..Default::default()
        };

        let rsp = on_get_reward(&mut harness.world, &ctx, req);

        let ore = ItemParam {
            item_id: ORE.0,
            count: 2,
            ..Default::default()
        };
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.item_list, std::slice::from_ref(&ore));
        let [data] = rsp.item_data_list.as_slice() else {
            panic!("one entry: {:?}", rsp.item_data_list);
        };
        assert_eq!(data.item_list, [ore]);
        let basic = data.basic_info.as_ref().unwrap();
        assert_eq!((basic.exp_id, basic.hour_time), (EXPEDITION, 4));
        assert_eq!(basic.avatar_guid, guid.0);
        assert_eq!(basic.shorten_ratio, 0.25);
    }

    #[test]
    fn claim_all_picks_every_waiting_avatar_in_guid_order() {
        let away = [
            (Guid(9), ExpeditionState::CallbackWaitReward),
            (Guid(3), ExpeditionState::Doing),
            (Guid(5), ExpeditionState::FinishWaitReward),
        ];

        assert_eq!(reward_targets(Guid(3), false, away), [Guid(3)]);
        assert_eq!(reward_targets(Guid(3), true, away), [Guid(5), Guid(9)]);
        assert!(reward_targets(Guid(3), true, []).is_empty());
    }

    #[test]
    fn claim_all_takes_every_finished_expedition_in_one_answer() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        crate::scene_progress::unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        let (first_avatar, first) = obtained(&mut harness, OTHER_AVATAR);
        let (second_avatar, second) = obtained(&mut harness, LUMINE);
        sent_out(&mut harness, first, EXPEDITION).unwrap();
        sent_out(&mut harness, second, WAYPOINT_EXPEDITION).unwrap();
        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        let ctx = harness.ctx();
        let req = AvatarExpeditionGetRewardReq {
            avatar_guid: first.0,
            is_claim_all: true,
            ..Default::default()
        };

        let rsp = on_get_reward(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let taken: Vec<_> = rsp
            .item_data_list
            .iter()
            .filter_map(|data| data.basic_info.as_ref().map(|basic| basic.exp_id))
            .collect();
        let mut expected = [(first, EXPEDITION), (second, WAYPOINT_EXPEDITION)];
        expected.sort_unstable_by_key(|(guid, _)| *guid);
        assert_eq!(taken, expected.map(|(_, id)| id));
        assert_eq!(rsp.item_list, every_item(&rsp));
        assert!(rsp.retcode_list.is_empty());
        assert!(
            harness
                .world
                .get::<AvatarExpedition>(first_avatar)
                .is_none()
        );
        assert!(
            harness
                .world
                .get::<AvatarExpedition>(second_avatar)
                .is_none()
        );

        let ctx = harness.ctx();
        let req = AvatarExpeditionGetRewardReq {
            is_claim_all: true,
            ..Default::default()
        };
        let none_left = on_get_reward(&mut harness.world, &ctx, req);
        assert_eq!(none_left.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn claim_all_takes_the_rest_past_a_refused_expedition() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        crate::scene_progress::unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        let (first_avatar, first) = obtained(&mut harness, OTHER_AVATAR);
        let (broken_avatar, broken) = obtained(&mut harness, AETHER);
        let (last_avatar, last) = obtained(&mut harness, LUMINE);
        assert!(first < broken && broken < last);
        sent_out(&mut harness, first, EXPEDITION).unwrap();
        sent_out(&mut harness, last, WAYPOINT_EXPEDITION).unwrap();
        harness
            .world
            .entity_mut(broken_avatar)
            .insert(AvatarExpedition {
                state: ExpeditionState::FinishWaitReward,
                id: NO_ROW,
                hours: 4,
                started: NOW,
                shorten_ratio: 0.0,
            });
        harness.set_now(UnixMillis(NOW.0 + FOUR_HOURS));
        fire_due(&mut harness.world, &mut |_| {});
        let ctx = harness.ctx();
        let req = AvatarExpeditionGetRewardReq {
            avatar_guid: first.0,
            is_claim_all: true,
            ..Default::default()
        };

        let rsp = on_get_reward(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.retcode_list, [Retcode::FAIL.0]);
        assert_eq!(rsp.item_data_list.len(), 2);
        assert_eq!(rsp.item_list, every_item(&rsp));
        assert!(
            harness
                .world
                .get::<AvatarExpedition>(first_avatar)
                .is_none()
        );
        assert!(harness.world.get::<AvatarExpedition>(last_avatar).is_none());
        assert_eq!(
            rsp.expedition_info_map.keys().copied().collect::<Vec<_>>(),
            [broken.0]
        );
    }

    #[test]
    fn a_start_request_reads_the_7_2_list_before_the_single_fields() {
        let single = AvatarExpeditionStartReq {
            avatar_guid: 3,
            exp_id: EXPEDITION,
            hour_time: 4,
            ..Default::default()
        };
        assert_eq!(requested_starts(&single), [entry(Guid(3), EXPEDITION)]);

        let listed = [
            entry(Guid(5), WAYPOINT_EXPEDITION),
            entry(Guid(7), EXPEDITION),
        ];
        let both = AvatarExpeditionStartReq {
            basic_info_list: start_req(&listed).basic_info_list,
            ..single
        };
        assert_eq!(requested_starts(&both), listed);
    }

    #[test]
    fn one_request_sends_two_avatars_and_answers_with_both() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        crate::scene_progress::unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        let (first_avatar, first) = obtained(&mut harness, OTHER_AVATAR);
        let (second_avatar, second) = obtained(&mut harness, LUMINE);
        let listed = [entry(first, EXPEDITION), entry(second, WAYPOINT_EXPEDITION)];
        let ctx = harness.ctx();

        let rsp = on_start(&mut harness.world, &ctx, start_req(&listed));

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.basic_info_list, start_req(&listed).basic_info_list);
        assert_eq!(rsp.expedition_info_map.len(), 2);
        for (guid, id) in [(first, EXPEDITION), (second, WAYPOINT_EXPEDITION)] {
            let info = &rsp.expedition_info_map[&guid.0];
            assert_eq!(
                (info.state, info.exp_id),
                (AvatarExpeditionState::DOING, id)
            );
        }
        for avatar in [first_avatar, second_avatar] {
            let away = harness.world.get::<AvatarExpedition>(avatar).copied();
            assert_eq!(away.map(|away| away.state), Some(ExpeditionState::Doing));
        }
    }

    #[test]
    fn a_refused_entry_is_skipped_and_an_all_refused_request_answers_its_retcode() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let traveler = born(&mut harness);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let (other_avatar, other) = obtained(&mut harness, LUMINE);
        let listed = [
            entry(traveler, EXPEDITION),
            entry(guid, EXPEDITION),
            entry(other, EXPEDITION),
        ];
        let ctx = harness.ctx();

        let rsp = on_start(&mut harness.world, &ctx, start_req(&listed));

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            rsp.basic_info_list,
            start_req(&listed[1..2]).basic_info_list
        );
        let busy: Vec<_> = rsp.expedition_info_map.keys().copied().collect();
        assert_eq!(busy, [guid.0]);
        assert!(
            harness
                .world
                .get::<AvatarExpedition>(other_avatar)
                .is_none()
        );

        let refused = start_req(&[entry(traveler, WAYPOINT_EXPEDITION)]);
        let rsp = on_start(&mut harness.world, &ctx, refused);
        assert_eq!(rsp.retcode, Retcode::AVATAR_EXPEDITION_MAIN_FORBID.0);
        assert!(rsp.expedition_info_map.is_empty());
        assert!(rsp.basic_info_list.is_empty());
    }

    #[test]
    fn a_partly_refused_start_lists_each_refused_entrys_retcode_in_order() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let traveler = born(&mut harness);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let (_, other) = obtained(&mut harness, LUMINE);
        let listed = [
            entry(traveler, EXPEDITION),
            entry(guid, EXPEDITION),
            entry(other, EXPEDITION),
        ];
        let ctx = harness.ctx();

        let partly = on_start(&mut harness.world, &ctx, start_req(&listed));
        let refused = start_req(&[entry(traveler, WAYPOINT_EXPEDITION)]);
        let all_refused = on_start(&mut harness.world, &ctx, refused);

        assert_eq!(partly.retcode, Retcode::SUCC.0);
        let refusals = [Retcode::AVATAR_EXPEDITION_MAIN_FORBID.0, Retcode::FAIL.0];
        assert_eq!(partly.retcode_list, refusals);
        assert_eq!(
            all_refused.retcode,
            Retcode::AVATAR_EXPEDITION_MAIN_FORBID.0
        );
        assert!(all_refused.retcode_list.is_empty());
    }

    #[test]
    fn the_traveler_cannot_go_on_an_expedition() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        let traveler = born(&mut harness);

        let refused = check_start(&harness.world, player, traveler, EXPEDITION, 4);

        assert_eq!(refused.unwrap_err(), Retcode::AVATAR_EXPEDITION_MAIN_FORBID);
    }

    #[test]
    fn a_fallen_avatar_cannot_go_on_an_expedition_before_the_traveler_check() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        let traveler = born(&mut harness);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        harness.world.insert_resource(WorldAvatarView {
            life_state: Some(|_, _| Some(LifeState::Dead)),
            ..WorldAvatarView::default()
        });
        let world = &harness.world;

        let fallen = check_start(world, player, guid, EXPEDITION, 4);
        let fallen_traveler = check_start(world, player, traveler, EXPEDITION, 4);

        assert_eq!(fallen.unwrap_err(), Retcode::AVATAR_EXPEDITION_AVATAR_DIE);
        assert_eq!(
            fallen_traveler.unwrap_err(),
            Retcode::AVATAR_EXPEDITION_AVATAR_DIE
        );
    }

    #[test]
    fn an_avatar_on_an_expedition_path_cannot_go_on_an_expedition() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        let (_, on_path) = obtained(&mut harness, OTHER_AVATAR);
        let (_, free) = obtained(&mut harness, LUMINE);
        harness
            .world
            .insert_resource(ExpeditionPathAvatars(|_, _, avatar_id| {
                avatar_id == OTHER_AVATAR
            }));
        let world = &harness.world;

        let refused = check_start(world, player, on_path, EXPEDITION, 4);
        let started = check_start(world, player, free, EXPEDITION, 4);

        assert_eq!(refused.unwrap_err(), Retcode::FAIL);
        assert!(started.is_ok());
    }

    #[test]
    fn starting_past_the_slot_limit_is_refused() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let player = harness.player;
        crate::scene_progress::unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        let third = born(&mut harness);
        let (_, first) = obtained(&mut harness, OTHER_AVATAR);
        let (_, second) = obtained(&mut harness, LUMINE);
        sent_out(&mut harness, first, EXPEDITION).unwrap();
        sent_out(&mut harness, second, WAYPOINT_EXPEDITION).unwrap();

        let refused = sent_out(&mut harness, third, EXPEDITION);

        assert_eq!(refused, Err(Retcode::AVATAR_EXPEDITION_COUNT_LIMIT));
    }

    #[test]
    fn an_expedition_needs_its_open_state_conds_hours_and_a_free_avatar() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let (_, other) = obtained(&mut harness, LUMINE);
        let shut = check_start(&harness.world, player, guid, EXPEDITION, 4);
        assert_eq!(shut.unwrap_err(), Retcode::OPEN_STATE_NOT_OPEN);
        at_rank(&mut harness, 14);
        let world = &harness.world;

        let locked = check_start(world, player, guid, WAYPOINT_EXPEDITION, 4);
        assert_eq!(locked.unwrap_err(), Retcode::FAIL);
        let hours = check_start(world, player, guid, EXPEDITION, 5);
        assert_eq!(hours.unwrap_err(), Retcode::FAIL);
        let unknown = check_start(world, player, guid, 999, 4);
        assert_eq!(unknown.unwrap_err(), Retcode::FAIL);
        let stranger = check_start(world, player, Guid(9), EXPEDITION, 4);
        assert_eq!(stranger.unwrap_err(), Retcode::FAIL);

        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        assert_eq!(
            sent_out(&mut harness, other, EXPEDITION),
            Err(Retcode::FAIL)
        );
        crate::scene_progress::unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        assert_eq!(
            sent_out(&mut harness, guid, WAYPOINT_EXPEDITION),
            Err(Retcode::FAIL)
        );
        assert_eq!(sent_out(&mut harness, other, WAYPOINT_EXPEDITION), Ok(()));
    }

    #[test]
    fn the_all_data_answer_lists_the_open_expeditions_the_limit_and_the_busy_avatars() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let (_, idle) = obtained(&mut harness, LUMINE);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();
        let ctx = harness.ctx();

        let rsp = on_all_data(
            &mut harness.world,
            &ctx,
            AvatarExpeditionAllDataReq::default(),
        );

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.open_expedition_list, [EXPEDITION]);
        assert_eq!(rsp.expedition_count_limit, 2);
        let busy: Vec<_> = rsp.expedition_info_map.keys().copied().collect();
        assert_eq!(busy, [guid.0]);
        let info = &rsp.expedition_info_map[&guid.0];
        assert_eq!((info.exp_id, info.hour_time), (EXPEDITION, 4));
        assert_eq!(info.start_time, (NOW.0 / 1000) as u32);
        assert!(!rsp.expedition_info_map.contains_key(&idle.0));
    }

    #[test]
    fn the_burst_lists_every_formal_avatar_s_expedition_state() {
        let mut harness = Harness::spawned();
        at_rank(&mut harness, 14);
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let (_, idle) = obtained(&mut harness, LUMINE);
        sent_out(&mut harness, guid, EXPEDITION).unwrap();

        let notify = all_data_notify(&harness.world, harness.player).unwrap();

        let states: Vec<_> = notify
            .expedition_info_map
            .iter()
            .map(|(guid, info)| (*guid, info.state))
            .collect();
        let none = AvatarExpeditionState::NONE;
        let doing = AvatarExpeditionState::DOING;
        assert_eq!(states, [(guid.0, doing), (idle.0, none)]);
        let fresh = Harness::spawned();
        assert!(all_data_notify(&fresh.world, fresh.player).is_none());
    }
}
