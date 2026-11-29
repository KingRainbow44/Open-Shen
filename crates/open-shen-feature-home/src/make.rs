//! Furniture crafting: slots on the trust rank's count, fast finish, friend help, first-make exp.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::{
    ActionReasonType, FunitureMakeMakeInfoChangeNotify, FurnitureMakeBeHelpedData,
    FurnitureMakeBeHelpedNotify, FurnitureMakeCancelReq, FurnitureMakeCancelRsp, FurnitureMakeData,
    FurnitureMakeFinishNotify, FurnitureMakeMakeInfo, FurnitureMakeReq, FurnitureMakeRsp,
    FurnitureMakeSlot, FurnitureMakeSlotUnlockReq, FurnitureMakeSlotUnlockRsp,
    FurnitureMakeStartReq, FurnitureMakeStartRsp, ItemParam, Retcode, TakeFurnitureMakeAllReq,
    TakeFurnitureMakeAllRsp, TakeFurnitureMakeReq, TakeFurnitureMakeRsp,
};
use open_shen_types::{AvatarId, ItemCount, ItemId, ItemLimitType, Uid};
use tracing::warn;

use crate::snapshot::HomeSnapshot;
use crate::trust::{AddHomeExp, HomeExpReason};
use crate::{OPEN_STATE, now_secs, return_share, send_to, unlock, watchers};

const ACCELERATE: &str = "CONST_VALUE_HOME_ACCELERATE_PARAM";
/// Official keeps the last 20 helpers.
const HELPED_KEPT: usize = 20;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct FurnitureMaking {
    /// Official `make_slot_vec_`: a slot's index is its position, so a take shifts the rest.
    pub slots: Vec<MakeSlot>,
    /// Furniture item id to times made; only zero against nonzero matters.
    pub make_times: BTreeMap<ItemId, u32>,
    /// Official `helped_data_deq_`: never cleared by the day start, only capped.
    pub helped_by: Vec<HelpRecord>,
    /// 7.2's slot count the client has played the unlock effect for; 3.4 has none.
    pub unlocked_slots: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MakeSlot {
    pub make_id: u32,
    pub avatar_id: AvatarId,
    pub begin_secs: u32,
    pub duration_secs: u32,
    pub accelerated_secs: u32,
}

impl MakeSlot {
    /// Official `FurnitureMakeData::getFinishTime`.
    pub fn finish_at(&self) -> u32 {
        let left = self.duration_secs.saturating_sub(self.accelerated_secs);
        self.begin_secs.saturating_add(left)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpRecord {
    pub uid: Uid,
    pub name: String,
    pub icon: u32,
    pub time_secs: u32,
}

/// Slots per trust rank, index 0 for rank 1, for a pack whose map lacks the slot count's name.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct MakeSlotFallback(pub Vec<u32>);

#[derive(Component)]
struct FinishTimer(TimerId);

/// The fast finish took everything left of the craft, or the slot was already due.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub output: Vec<ItemCount>,
    pub returned: Vec<ItemCount>,
    /// One per take, in take order.
    pub make_ids: Vec<u32>,
}

/// One slot of 7.2's batch take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakeEntry {
    pub make_id: u32,
    pub index: u32,
    pub fast: bool,
}

/// Official `getMaxSlotSize`: the level row's count, else the configured fallback.
pub fn max_slots(row_count: Option<u32>, level: u32, fallback: &[u32]) -> u32 {
    row_count.unwrap_or_else(|| {
        let index = level.saturating_sub(1) as usize;
        fallback.get(index).copied().unwrap_or(0)
    })
}

pub fn making(world: &World, player: Entity) -> FurnitureMaking {
    world
        .get::<FurnitureMaking>(player)
        .cloned()
        .unwrap_or_default()
}

fn making_mut(world: &mut World, player: Entity) -> Mut<'_, FurnitureMaking> {
    crate::part_mut(world, player)
}

/// Official `isInMyHome`: crafting runs only in the owner's own home world.
fn in_own_home(world: &World, player: Entity) -> bool {
    let owner = world.get_resource::<WorldOwner>();
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    owner.is_some_and(|owner| owner.kind == WorldKind::Home && Some(owner.uid) == uid)
}

fn slot_count(world: &World, player: Entity) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let level = HomeSnapshot::of(world, player).level();
    let row_count = data
        .home()
        .levels
        .get(level)
        .and_then(|row| row.furniture_make_slot_count);
    let fallback = world
        .get_resource::<MakeSlotFallback>()
        .map(|fallback| fallback.0.clone())
        .unwrap_or_default();
    max_slots(row_count, level, &fallback)
}

/// Official checks a take or cancel with an index or make id off its slot as one error.
fn slot_at(world: &World, player: Entity, make_id: u32, index: u32) -> Result<MakeSlot, Retcode> {
    let making = world.get::<FurnitureMaking>(player);
    let slot = making.and_then(|making| making.slots.get(index as usize).copied());
    slot.filter(|slot| slot.make_id == make_id)
        .ok_or(Retcode::FURNITURE_MAKE_INDEX_ERROR)
}

/// Official `startMake`.
pub fn start(
    world: &mut World,
    player: Entity,
    make_id: u32,
    avatar_id: AvatarId,
) -> Result<(), Retcode> {
    if !in_own_home(world, player) {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().furniture_makes.get(make_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    if avatar_id.0 == 0 {
        return Err(Retcode::AVATAR_ID_ERROR);
    }
    if !unlock::unlocks(world, player)
        .formulas
        .contains(&row.furniture_item_id)
    {
        return Err(Retcode::FURNITURE_MAKE_LOCKED);
    }
    if making(world, player).slots.len() as u32 >= slot_count(world, player) {
        return Err(Retcode::FURNITURE_MAKE_SLOT_FULL);
    }
    let cost = Cost(row.material_items.clone());
    let paid = item::check_cost(world, player, &cost, ActionReasonType::FURNITURE_MAKE_START)?;
    item::pay(world, paid);
    let slot = MakeSlot {
        make_id,
        avatar_id,
        begin_secs: now_secs(world),
        duration_secs: row.make_secs,
        accelerated_secs: 0,
    };
    making_mut(world, player).slots.push(slot);
    check_finish(world, player);
    Ok(())
}

/// Official `takeFurnitureMake`.
pub fn take(
    world: &mut World,
    player: Entity,
    make_id: u32,
    index: u32,
    fast: bool,
) -> Result<Taken, Retcode> {
    if !in_own_home(world, player) {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let slot = slot_at(world, player, make_id, index)?;
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().furniture_makes.get(make_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    let finished = slot.finish_at() <= now_secs(world);
    let fast_cost = match (fast, finished) {
        (true, true) => return Err(Retcode::FURNITURE_MAKE_IS_FINISH),
        (false, false) => return Err(Retcode::FURNITURE_MAKE_UNFINISH),
        (true, false) => {
            let consts = &data.item().const_values;
            let Some(fast_item) = consts.u32_at(ACCELERATE, 2) else {
                warn!("{ACCELERATE} names no fast finish item");
                return Err(Retcode::NOT_FOUND_CONFIG);
            };
            let line = ItemCount {
                item: ItemId(fast_item),
                count: row.quick_fetch_material_num,
            };
            let reason = ActionReasonType::FURNITURE_MAKE_FAST_FINISH;
            Some(item::check_cost(world, player, &Cost(vec![line]), reason)?)
        }
        (false, true) => None,
    };
    let output = vec![ItemCount {
        item: row.furniture_item_id,
        count: row.count,
    }];
    let take_reason = ActionReason::limited(
        ActionReasonType::FURNITURE_MAKE_TAKE,
        ItemLimitType::FURNITURE_MAKE,
    );
    item::check_grant(world, player, &output, take_reason)?;
    let returned = return_share::furniture_return(world, player, slot.avatar_id, row);
    let return_reason = ActionReason::limited(
        ActionReasonType::FURNITURE_MAKE_RETURN,
        ItemLimitType::HOME_FURNITURE_MAKE_RETURN,
    );
    if !returned.is_empty() {
        item::check_grant(world, player, &returned, return_reason)?;
        let both = [&output[..], &returned[..]].concat();
        let both_reason = ActionReason::limited(
            ActionReasonType::FURNITURE_MAKE_TAKE,
            ItemLimitType::UNLIMITED,
        );
        item::check_grant(world, player, &both, both_reason)?;
    }

    if let Some(paid) = fast_cost {
        item::pay(world, paid);
    }
    making_mut(world, player).slots.remove(index as usize);
    item::grant(world, player, &output, take_reason);
    if !returned.is_empty() {
        item::grant(world, player, &returned, return_reason);
    }
    let furniture = row.furniture_item_id;
    let times = making(world, player)
        .make_times
        .get(&furniture)
        .copied()
        .unwrap_or(0);
    if times == 0
        && let Some(&PlayerUid(owner)) = world.get::<PlayerUid>(player)
    {
        let exp = AddHomeExp {
            owner,
            exp: row.exp,
            reason: HomeExpReason::FurnitureMake,
        };
        request(world, exp);
    }
    making_mut(world, player)
        .make_times
        .insert(furniture, times + 1);
    let notify = FunitureMakeMakeInfoChangeNotify {
        make_info: Some(FurnitureMakeMakeInfo {
            furniture_id: furniture.0,
            make_count: times + 1,
            ..FurnitureMakeMakeInfo::default()
        }),
        ..FunitureMakeMakeInfoChangeNotify::default()
    };
    send_to(world, player, notify);
    watchers::furniture_made(world, player);
    check_finish(world, player);
    Ok(Taken {
        output,
        returned,
        make_ids: vec![make_id],
    })
}

/// 7.2's batch take, highest index first so no take shifts a later slot; a refusal stops it.
pub fn take_all(
    world: &mut World,
    player: Entity,
    entries: &[TakeEntry],
) -> (Taken, Result<(), Retcode>) {
    let mut ordered = entries.to_vec();
    ordered.sort_by_key(|entry| Reverse(entry.index));

    let mut all = Taken::default();
    for entry in ordered {
        match take(world, player, entry.make_id, entry.index, entry.fast) {
            Ok(taken) => {
                all.output.extend(taken.output);
                all.returned.extend(taken.returned);
                all.make_ids.extend(taken.make_ids);
            }
            Err(retcode) => return (all, Err(retcode)),
        }
    }

    (all, Ok(()))
}

/// Official `cancelFurnitureMake`: an unfinished slot refunds every material.
pub fn cancel_make(
    world: &mut World,
    player: Entity,
    make_id: u32,
    index: u32,
) -> Result<(), Retcode> {
    if !in_own_home(world, player) {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let slot = slot_at(world, player, make_id, index)?;
    if slot.finish_at() <= now_secs(world) {
        return Err(Retcode::FURNITURE_MAKE_IS_FINISH);
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().furniture_makes.get(make_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    let reason = ActionReason::limited(
        ActionReasonType::FURNITURE_MAKE_CANCEL,
        ItemLimitType::FURNITURE_MAKE_CANCEL,
    );
    item::check_grant(world, player, &row.material_items, reason)?;
    making_mut(world, player).slots.remove(index as usize);
    item::grant(world, player, &row.material_items, reason);
    check_finish(world, player);
    Ok(())
}

/// Official `onOfflineOpExec` for a friend's help: each unfinished slot gains time up to its cap.
pub fn apply_help(world: &mut World, player: Entity, helper: HelpRecord) {
    let data = world.resource::<GameData>().0.clone();
    let help_secs = data.item().const_values.u32_at(ACCELERATE, 1).unwrap_or(0);
    let now = now_secs(world);
    let mut making = making_mut(world, player);
    for slot in &mut making.slots {
        let Some(row) = data.home().furniture_makes.get(slot.make_id) else {
            continue;
        };
        if slot.finish_at() > now && slot.accelerated_secs < row.max_accelerate_secs {
            let room = row.max_accelerate_secs - slot.accelerated_secs;
            slot.accelerated_secs += help_secs.min(room);
        }
    }
    making.helped_by.push(helper);
    if making.helped_by.len() > HELPED_KEPT {
        making.helped_by.remove(0);
    }
    let making = making.clone();
    let notify = FurnitureMakeBeHelpedNotify {
        furniture_make_helped_data: making.helped_by.last().map(helped_proto),
        furniture_make_slot: Some(slot_proto(&making)),
        ..FurnitureMakeBeHelpedNotify::default()
    };
    send_to(world, player, notify);
    check_finish(world, player);
}

/// Official `checkAndNotifyFurnitureFinish`: a due slot is announced, else the next one is timed.
pub(crate) fn check_finish(world: &mut World, player: Entity) {
    if let Some(FinishTimer(old)) = world.entity_mut(player).take::<FinishTimer>() {
        cancel(world, old);
    }
    let Some(making) = world.get::<FurnitureMaking>(player) else {
        return;
    };
    let now = now_secs(world);
    if making.slots.iter().any(|slot| slot.finish_at() <= now) {
        return send_to(world, player, FurnitureMakeFinishNotify::default());
    }
    let Some(next) = making.slots.iter().map(MakeSlot::finish_at).min() else {
        return;
    };
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(u64::from(next.saturating_sub(now).max(1))),
        repeat: Repeat::Once,
        owner: player,
        callback: |world, fired| {
            world.entity_mut(fired.owner).remove::<FinishTimer>();
            check_finish(world, fired.owner);
        },
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(FinishTimer(id));
        }
        Err(error) => warn!("furniture finish timer not scheduled: {error}"),
    }
}

/// Each craft keeps its time left and is pushed, as 7.2 asks `FurnitureMakeReq` once a session.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    let mut makings = world.query::<(Entity, &mut FurnitureMaking)>();
    let mut moved = Vec::new();
    for (player, mut making) in makings.iter_mut(world) {
        if making.slots.is_empty() {
            continue;
        }
        for slot in &mut making.slots {
            slot.begin_secs = slot.begin_secs.saturating_sub(back);
        }
        moved.push(player);
    }

    for player in moved {
        let pushed = make_rsp(&making(world, player));
        send_to(world, player, pushed);
        check_finish(world, player);
    }
}

fn slot_proto(making: &FurnitureMaking) -> FurnitureMakeSlot {
    let data = making
        .slots
        .iter()
        .zip(0u32..)
        .map(|(slot, index)| FurnitureMakeData {
            index,
            make_id: slot.make_id,
            avatar_id: slot.avatar_id.0,
            begin_time: slot.begin_secs,
            dur_time: slot.duration_secs,
            accelerate_time: slot.accelerated_secs,
            ..FurnitureMakeData::default()
        });
    FurnitureMakeSlot {
        furniture_make_data_list: data.collect(),
        ..FurnitureMakeSlot::default()
    }
}

fn helped_proto(help: &HelpRecord) -> FurnitureMakeBeHelpedData {
    FurnitureMakeBeHelpedData {
        uid: help.uid.0,
        player_name: help.name.clone(),
        icon: help.icon,
        time: help.time_secs,
        ..FurnitureMakeBeHelpedData::default()
    }
}

fn item_params(lines: &[ItemCount]) -> Vec<ItemParam> {
    lines
        .iter()
        .map(|line| ItemParam {
            item_id: line.item.0,
            count: line.count,
            ..ItemParam::default()
        })
        .collect()
}

/// Official `onFurnitureMakeReq`; the helps this player gave are stage 2's.
pub(crate) fn on_make(
    world: &mut World,
    ctx: &HandlerCtx,
    _: FurnitureMakeReq,
) -> FurnitureMakeRsp {
    make_rsp(&making(world, ctx.player))
}

fn make_rsp(making: &FurnitureMaking) -> FurnitureMakeRsp {
    let make_info = making
        .make_times
        .iter()
        .map(|(item, &make_count)| FurnitureMakeMakeInfo {
            furniture_id: item.0,
            make_count,
            ..FurnitureMakeMakeInfo::default()
        });
    FurnitureMakeRsp {
        furniture_make_slot: Some(slot_proto(making)),
        helped_data_list: making.helped_by.iter().map(helped_proto).collect(),
        make_info_list: make_info.collect(),
        furniture_make_slot_num: making.unlocked_slots,
        ..FurnitureMakeRsp::default()
    }
}

pub(crate) fn on_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FurnitureMakeStartReq,
) -> FurnitureMakeStartRsp {
    match start(world, ctx.player, req.make_id, AvatarId(req.avatar_id)) {
        Ok(()) => FurnitureMakeStartRsp {
            furniture_make_slot: Some(slot_proto(&making(world, ctx.player))),
            ..FurnitureMakeStartRsp::default()
        },
        Err(retcode) => FurnitureMakeStartRsp {
            retcode: retcode.0,
            ..FurnitureMakeStartRsp::default()
        },
    }
}

pub(crate) fn on_take(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeFurnitureMakeReq,
) -> TakeFurnitureMakeRsp {
    let mut rsp = TakeFurnitureMakeRsp {
        make_id: req.make_id,
        ..TakeFurnitureMakeRsp::default()
    };
    match take(
        world,
        ctx.player,
        req.make_id,
        req.index,
        req.is_fast_finish,
    ) {
        Ok(taken) => {
            rsp.output_item_list = item_params(&taken.output);
            rsp.return_item_list = item_params(&taken.returned);
            rsp.furniture_make_slot = Some(slot_proto(&making(world, ctx.player)));
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }
    rsp
}

pub(crate) fn on_take_all(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeFurnitureMakeAllReq,
) -> TakeFurnitureMakeAllRsp {
    let entries: Vec<TakeEntry> = req
        .take_info_list
        .iter()
        .map(|info| TakeEntry {
            make_id: info.make_id,
            index: info.index,
            fast: info.is_fast_finish,
        })
        .collect();
    let (taken, result) = take_all(world, ctx.player, &entries);
    TakeFurnitureMakeAllRsp {
        output_item_list: item_params(&taken.output),
        return_item_list: item_params(&taken.returned),
        furniture_make_slot: Some(slot_proto(&making(world, ctx.player))),
        retcode: result.err().map_or(0, |retcode| retcode.0),
        make_id_list: taken.make_ids,
        ..TakeFurnitureMakeAllRsp::default()
    }
}

/// 7.2's slot unlock effect, kept as sent: the count only steers the client's own effect.
pub(crate) fn on_slot_unlock(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FurnitureMakeSlotUnlockReq,
) -> FurnitureMakeSlotUnlockRsp {
    making_mut(world, ctx.player).unlocked_slots = req.furniture_make_slot_num;
    FurnitureMakeSlotUnlockRsp {
        furniture_make_slot_num: req.furniture_make_slot_num,
        ..FurnitureMakeSlotUnlockRsp::default()
    }
}

pub(crate) fn on_cancel(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FurnitureMakeCancelReq,
) -> FurnitureMakeCancelRsp {
    let mut rsp = FurnitureMakeCancelRsp {
        make_id: req.make_id,
        ..FurnitureMakeCancelRsp::default()
    };
    match cancel_make(world, ctx.player, req.make_id, req.index) {
        Ok(()) => rsp.furniture_make_slot = Some(slot_proto(&making(world, ctx.player))),
        Err(retcode) => rsp.retcode = retcode.0,
    }
    rsp
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
    use open_shen_proto::game::TakeFurnitureMakeInfo;
    use open_shen_types::ClientSeq;

    use super::*;
    use crate::testing::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn slot(begin_secs: u32, accelerated_secs: u32) -> MakeSlot {
        MakeSlot {
            make_id: CHAIR_MAKE,
            avatar_id: COMPANION,
            begin_secs,
            duration_secs: MAKE_SECS,
            accelerated_secs,
        }
    }

    /// The owner at home with the pot open, both formulas and the materials for two crafts.
    fn crafting() -> Harness {
        let mut harness = Harness::at_home();
        harness.open(crate::OPEN_STATE);
        for formula in [CHAIR_FORMULA, TABLE_FORMULA] {
            harness.give(formula, 1);
            unlock::on_item_used(&mut harness.world, harness.player, formula);
        }
        harness.give(ORE, 16);
        harness.give(PINE, 8);
        harness.sent();
        harness
    }

    fn start_chair(harness: &mut Harness) -> Result<(), Retcode> {
        start(&mut harness.world, harness.player, CHAIR_MAKE, COMPANION)
    }

    fn ctx(harness: &Harness) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: harness.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    fn entry(make_id: u32, index: u32, fast: bool) -> TakeEntry {
        TakeEntry {
            make_id,
            index,
            fast,
        }
    }

    /// Two slots, the chair at 0 and the table at 1, both finished.
    fn two_finished() -> Harness {
        let mut harness = crafting();
        crate::snapshot::on_level(&mut harness.world, harness.player, 2, 0);
        start_chair(&mut harness).unwrap();
        start(&mut harness.world, harness.player, TABLE_MAKE, COMPANION).unwrap();
        harness.advance_secs(u64::from(MAKE_SECS));
        harness
    }

    #[test]
    fn a_slot_finishes_at_begin_plus_duration_minus_acceleration() {
        assert_eq!(slot(1000, 600).finish_at(), 1000 + MAKE_SECS - 600);
        assert_eq!(slot(1000, MAKE_SECS * 2).finish_at(), 1000);
    }

    #[test]
    fn max_slots_reads_the_level_rows_slot_count() {
        assert_eq!(max_slots(Some(2), 2, &[7, 7, 7]), 2);
    }

    #[test]
    fn max_slots_falls_back_to_config_without_the_name() {
        assert_eq!(max_slots(None, 3, &[1, 2, 5]), 5);
        assert_eq!(max_slots(None, 4, &[1, 2, 5]), 0);
    }

    #[test]
    fn starting_pays_the_materials_and_fills_a_slot() {
        let mut harness = crafting();

        start_chair(&mut harness).unwrap();

        assert_eq!((harness.count(ORE), harness.count(PINE)), (8, 4));
        let [made] = making(&harness.world, harness.player)
            .slots
            .try_into()
            .unwrap();
        assert_eq!(made, slot(harness.now_secs(), 0));
    }

    #[test]
    fn starting_outside_the_own_home_is_refused() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);

        let result = start_chair(&mut harness);

        assert_eq!(result, Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD));
    }

    #[test]
    fn starting_needs_the_formula_and_a_free_slot() {
        let mut harness = Harness::at_home();
        harness.open(crate::OPEN_STATE);
        harness.give(ORE, 16);
        harness.give(PINE, 8);

        let locked = start_chair(&mut harness);
        harness.give(CHAIR_FORMULA, 1);
        unlock::on_item_used(&mut harness.world, harness.player, CHAIR_FORMULA);
        start_chair(&mut harness).unwrap();
        let full = start_chair(&mut harness);

        assert_eq!(locked, Err(Retcode::FURNITURE_MAKE_LOCKED));
        assert_eq!(full, Err(Retcode::FURNITURE_MAKE_SLOT_FULL));
    }

    #[test]
    fn a_clock_set_back_keeps_a_running_craft_its_remaining_time() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();
        let begun = harness.now_secs();
        harness.sent();

        let now = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(&mut harness.world, now.saturating_sub(HOUR));
        harness.settle();
        harness.advance_secs(u64::from(MAKE_SECS) - 1);
        let early = harness.sent_of::<FurnitureMakeFinishNotify>().len();
        harness.advance_secs(1);

        let [made] = making(&harness.world, harness.player)
            .slots
            .try_into()
            .unwrap();
        assert_eq!(made.begin_secs, begun - 3600);
        assert_eq!(early, 0);
        assert_eq!(harness.sent_of::<FurnitureMakeFinishNotify>().len(), 1);
    }

    #[test]
    fn a_clock_set_back_pushes_the_rebased_slots_to_the_open_page() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();
        let begun = harness.now_secs();
        harness.sent();

        let now = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(&mut harness.world, now.saturating_sub(HOUR));
        harness.settle();

        let [pushed] = harness.sent_of::<FurnitureMakeRsp>().try_into().unwrap();
        let slots = pushed.furniture_make_slot.unwrap().furniture_make_data_list;
        let [slot] = slots.try_into().unwrap();
        assert_eq!(slot.begin_time, begun - 3600);
        assert_eq!(slot.make_id, CHAIR_MAKE);
    }

    #[test]
    fn a_clock_set_back_pushes_nothing_without_a_craft() {
        let mut harness = crafting();

        let now = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(&mut harness.world, now.saturating_sub(HOUR));
        harness.settle();

        assert!(harness.sent_of::<FurnitureMakeRsp>().is_empty());
    }

    #[test]
    fn taking_an_unfinished_slot_without_fast_finish_is_refused() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();

        let early = take(&mut harness.world, harness.player, CHAIR_MAKE, 0, false);

        assert_eq!(early, Err(Retcode::FURNITURE_MAKE_UNFINISH));
        assert_eq!(harness.count(CHAIR), 0);
    }

    #[test]
    fn a_finished_slot_grants_the_furniture_and_frees_the_slot() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();
        harness.advance_secs(u64::from(MAKE_SECS));

        let notified = harness.sent_of::<FurnitureMakeFinishNotify>().len();
        let taken = take(&mut harness.world, harness.player, CHAIR_MAKE, 0, false).unwrap();

        assert_eq!(notified, 1);
        assert_eq!(taken.output, [line(CHAIR, 1)]);
        assert_eq!(harness.count(CHAIR), 1);
        assert!(making(&harness.world, harness.player).slots.is_empty());
    }

    #[test]
    fn fast_finish_pays_the_accelerate_item() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();

        let broke = take(&mut harness.world, harness.player, CHAIR_MAKE, 0, true);
        harness.give(FAST_FINISH, 1);
        take(&mut harness.world, harness.player, CHAIR_MAKE, 0, true).unwrap();

        assert_eq!(broke, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!((harness.count(FAST_FINISH), harness.count(CHAIR)), (0, 1));
    }

    #[test]
    fn fast_finishing_a_finished_slot_is_refused() {
        let mut harness = crafting();
        harness.give(FAST_FINISH, 1);
        start_chair(&mut harness).unwrap();
        harness.advance_secs(u64::from(MAKE_SECS));

        let result = take(&mut harness.world, harness.player, CHAIR_MAKE, 0, true);

        assert_eq!(result, Err(Retcode::FURNITURE_MAKE_IS_FINISH));
        assert_eq!(harness.count(FAST_FINISH), 1);
    }

    #[test]
    fn a_wrong_make_id_for_the_index_is_refused() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();

        let result = take(&mut harness.world, harness.player, TABLE_MAKE, 0, false);

        assert_eq!(result, Err(Retcode::FURNITURE_MAKE_INDEX_ERROR));
    }

    #[test]
    fn only_the_first_make_of_an_item_grants_trust_exp() {
        let mut harness = crafting();
        crate::snapshot::on_level(&mut harness.world, harness.player, 2, 0);
        harness.give(FAST_FINISH, 2);
        start_chair(&mut harness).unwrap();
        start_chair(&mut harness).unwrap();

        take(&mut harness.world, harness.player, CHAIR_MAKE, 0, true).unwrap();
        take(&mut harness.world, harness.player, CHAIR_MAKE, 0, true).unwrap();
        harness.settle();

        let exp = AddHomeExp {
            owner: UID,
            exp: CHAIR_EXP,
            reason: HomeExpReason::FurnitureMake,
        };
        assert_eq!(harness.recorded::<AddHomeExp>(), [exp]);
        let times = making(&harness.world, harness.player).make_times;
        assert_eq!(times, BTreeMap::from([(CHAIR, 2)]));
    }

    #[test]
    fn a_returner_gets_half_the_materials_back_on_matching_furniture() {
        let mut harness = crafting();
        harness.give(FAST_FINISH, 1);
        start(&mut harness.world, harness.player, TABLE_MAKE, RETURNER).unwrap();

        let taken = take(&mut harness.world, harness.player, TABLE_MAKE, 0, true).unwrap();

        assert_eq!(taken.returned, [line(PINE, 2), line(ORE, 4)]);
        assert_eq!((harness.count(ORE), harness.count(PINE)), (12, 6));
    }

    #[test]
    fn taking_all_runs_each_take_from_the_highest_index_down() {
        let mut harness = two_finished();

        let entries = [entry(CHAIR_MAKE, 0, false), entry(TABLE_MAKE, 1, false)];
        let (taken, result) = take_all(&mut harness.world, harness.player, &entries);

        assert_eq!(result, Ok(()));
        assert_eq!(taken.output, [line(TABLE, 1), line(CHAIR, 1)]);
        assert_eq!(taken.make_ids, [TABLE_MAKE, CHAIR_MAKE]);
        assert_eq!((harness.count(CHAIR), harness.count(TABLE)), (1, 1));
        assert!(making(&harness.world, harness.player).slots.is_empty());
    }

    #[test]
    fn get_now_through_take_all_pays_the_accelerate_item() {
        let mut harness = crafting();
        harness.give(FAST_FINISH, 1);
        start_chair(&mut harness).unwrap();
        let ctx = ctx(&harness);

        let fast = TakeFurnitureMakeInfo {
            make_id: CHAIR_MAKE,
            is_fast_finish: true,
            ..TakeFurnitureMakeInfo::default()
        };
        let req = TakeFurnitureMakeAllReq {
            take_info_list: vec![fast],
            ..TakeFurnitureMakeAllReq::default()
        };
        let rsp = on_take_all(&mut harness.world, &ctx, req);

        let chair = ItemParam {
            item_id: CHAIR.0,
            count: 1,
            ..ItemParam::default()
        };
        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.output_item_list, [chair]);
        assert_eq!(rsp.make_id_list, [CHAIR_MAKE]);
        assert_eq!(rsp.furniture_make_slot, Some(FurnitureMakeSlot::default()));
        assert_eq!((harness.count(FAST_FINISH), harness.count(CHAIR)), (0, 1));
    }

    #[test]
    fn a_refused_take_stops_the_batch_and_keeps_the_takes_before_it() {
        let mut harness = two_finished();

        let entries = [entry(CHAIR_MAKE, 0, true), entry(TABLE_MAKE, 1, false)];
        let (taken, result) = take_all(&mut harness.world, harness.player, &entries);

        assert_eq!(result, Err(Retcode::FURNITURE_MAKE_IS_FINISH));
        assert_eq!(taken.output, [line(TABLE, 1)]);
        let [left] = making(&harness.world, harness.player)
            .slots
            .try_into()
            .unwrap();
        assert_eq!(left.make_id, CHAIR_MAKE);
    }

    #[test]
    fn the_unlocked_slot_count_is_kept_and_sent_with_the_slots() {
        let mut harness = crafting();
        let ctx = ctx(&harness);

        let req = FurnitureMakeSlotUnlockReq {
            furniture_make_slot_num: 2,
            ..FurnitureMakeSlotUnlockReq::default()
        };
        let rsp = on_slot_unlock(&mut harness.world, &ctx, req);
        let slots = on_make(&mut harness.world, &ctx, FurnitureMakeReq::default());

        assert_eq!((rsp.furniture_make_slot_num, rsp.retcode), (2, 0));
        assert_eq!(slots.furniture_make_slot_num, 2);
    }

    #[test]
    fn cancelling_refunds_every_material() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();

        cancel_make(&mut harness.world, harness.player, CHAIR_MAKE, 0).unwrap();

        assert_eq!((harness.count(ORE), harness.count(PINE)), (16, 8));
        assert!(making(&harness.world, harness.player).slots.is_empty());
    }

    #[test]
    fn cancelling_into_a_full_stack_is_refused_and_keeps_the_slot() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();
        harness.give(ORE, 9999 - 8);

        let result = cancel_make(&mut harness.world, harness.player, CHAIR_MAKE, 0);

        assert!(result.is_err());
        assert_eq!(harness.count(ORE), 9999);
        assert_eq!(making(&harness.world, harness.player).slots.len(), 1);
    }

    #[test]
    fn a_new_day_keeps_the_friends_who_helped() {
        let mut harness = crafting();
        let helper = HelpRecord {
            uid: Uid(10002),
            name: "Friend".to_owned(),
            icon: 1,
            time_secs: harness.now_secs(),
        };
        apply_help(&mut harness.world, harness.player, helper);

        let refresh = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::DailyRefresh { boundaries: 1 },
        };
        crate::on_player_event(&mut harness.world, &refresh);

        assert_eq!(making(&harness.world, harness.player).helped_by.len(), 1);
    }

    #[test]
    fn help_acceleration_is_capped_per_slot() {
        let mut harness = crafting();
        start_chair(&mut harness).unwrap();
        let helper = HelpRecord {
            uid: Uid(10002),
            name: "Friend".to_owned(),
            icon: 1,
            time_secs: harness.now_secs(),
        };

        for _ in 0..3 {
            apply_help(&mut harness.world, harness.player, helper.clone());
        }

        let making = making(&harness.world, harness.player);
        assert_eq!(making.slots[0].accelerated_secs, MAX_ACCELERATE_SECS);
        assert_eq!(making.helped_by.len(), 3);
        assert_eq!(harness.sent_of::<FurnitureMakeBeHelpedNotify>().len(), 3);
    }
}
