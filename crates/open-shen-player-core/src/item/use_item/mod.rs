//! Item use.

pub(super) mod cooldown;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, PropChangeReason, Retcode};
use open_shen_resources::{
    ItemUse, ItemUseOp, ItemUseTarget, MaterialRow, ResourcePack, drop, reward,
};
use open_shen_types::{
    DropId, GadgetId, Guid, ItemCount, ItemId, ItemLimitType, ItemType, LifeState, RewardId,
};
use tracing::warn;

use super::pay::{Cost, CostToken, check_cost, owned_equipment, pay};
use super::{
    ActionReason, ItemStacks, check_and_record_reward, check_grant, check_loose, classify, grant,
    roll_drop, stack_limit,
};
use crate::event::{PlayerEventKind, emit_player};
use crate::scene_progress::{ChainNotify, chain_level, set_chain_level};
use cooldown::{in_cooldown, start};

/// World effects the seam applies, with amounts already multiplied.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemEffect {
    /// `ITEM_USE_ADD_ELEM_ENERGY` on the scene team: `same` for the element's avatars.
    ElemEnergy {
        element: u32,
        same: f32,
        other: f32,
    },
    /// `ITEM_USE_ADD_ALL_ENERGY` on the scene team.
    AllEnergy {
        value: f32,
    },
    /// `ITEM_USE_ADD_CUR_STAMINA`, in stamina points, not times the count.
    Stamina {
        points: f32,
    },
    /// `ITEM_USE_ADD_CUR_HP` on the targets, where the seam's heal skips the dead.
    CurHp {
        hp: f32,
        avatars: Vec<Guid>,
    },
    Relive {
        avatars: Vec<Guid>,
    },
    /// 0 ms takes the buff row's time and never times the count.
    TeamBuff {
        buff: u32,
        duration_ms: u32,
    },
    AvatarBuff {
        buff: u32,
        duration_ms: u32,
        avatars: Vec<Guid>,
    },
    /// `ITEM_USE_MAKE_GADGET`: one gadget ahead of the current avatar, never times the count.
    MakeGadget {
        gadget_id: GadgetId,
    },
    /// After every op.
    Satiation {
        avatars: Vec<Guid>,
        param_a: f32,
        param_b: f32,
        count: u32,
    },
    /// What a selector chest's pick granted, which leaves the seam nothing to apply.
    Picked {
        items: Vec<ItemCount>,
    },
}

/// One of the player's avatars as the world sees it, filled by the seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseTarget {
    pub guid: Guid,
    pub life: LifeState,
    pub satiation_full: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UseTargets {
    /// The player's field avatars in slot order.
    pub team: Vec<UseTarget>,
    pub current: Option<UseTarget>,
    /// `target_guid`'s avatar, when it is one of the player's.
    pub chosen: Option<UseTarget>,
    /// The avatar chosen at the born screen.
    pub player_avatar: Option<UseTarget>,
}

/// Ops a feature outside this module runs on `ItemUsed`.
///
/// Any other unbuilt op refuses the item.
#[derive(Resource, Default)]
pub struct UseOpClaims(Vec<(ItemUseOp, Option<UseOpCheck>)>);

impl UseOpClaims {
    /// `None` for an unclaimed op, else the check it was claimed with, if any.
    fn get(&self, op: ItemUseOp) -> Option<Option<UseOpCheck>> {
        let claim = self.0.iter().find(|(claimed, _)| *claimed == op);
        claim.map(|(_, check)| *check)
    }
}

/// A claiming feature's own refusal, run by `check_use` before the item is taken.
pub type UseOpCheck = fn(&mut World, Entity) -> Result<(), Retcode>;

pub fn claim_use_op(world: &mut World, op: ItemUseOp) {
    claim(world, op, None);
}

pub fn claim_checked_use_op(world: &mut World, op: ItemUseOp, check: UseOpCheck) {
    claim(world, op, Some(check));
}

fn claim(world: &mut World, op: ItemUseOp, check: Option<UseOpCheck>) {
    let mut claims = world.get_resource_or_init::<UseOpClaims>();
    let Some((_, held)) = claims.0.iter_mut().find(|(claimed, _)| *claimed == op) else {
        claims.0.push((op, check));
        return;
    };

    debug_assert!(
        held.is_none() || check.is_none(),
        "{op:?} claimed with two checks"
    );
    *held = held.or(check);
}

/// Built only by `check_use`.
#[derive(Debug)]
pub struct UsePlan {
    item: ItemId,
    count: u32,
    option_idx: u32,
    cost: CostToken,
    targets: Vec<Guid>,
}

impl UsePlan {
    pub fn item(&self) -> ItemId {
        self.item
    }
}

const REASON: ActionReasonType = ActionReasonType::PLAYER_USE_ITEM;

/// Not built: an unknown target, unclaimed ops.
const BUILT_OPS: [ItemUseOp; 16] = [
    ItemUseOp::AddItem,
    ItemUseOp::CombineItem,
    ItemUseOp::OpenRandomChest,
    ItemUseOp::ChestSelectItem,
    ItemUseOp::AddSelectItem,
    ItemUseOp::GrantSelectReward,
    ItemUseOp::MakeGadget,
    ItemUseOp::AddElemEnergy,
    ItemUseOp::AddAllEnergy,
    ItemUseOp::AddCurStamina,
    ItemUseOp::AddPersistStamina,
    ItemUseOp::AddCurHp,
    ItemUseOp::ReliveAvatar,
    ItemUseOp::AddServerBuff,
    ItemUseOp::AddGadgetChainLevel,
    ItemUseOp::AddAvatarExtraProperty,
];

/// Checks that the item may be used, `option_idx` being 1-based.
///
/// `allowed` is the caller's own verdict, returned after the cooldown check.
pub fn check_use(
    world: &mut World,
    player: Entity,
    guid: Guid,
    count: u32,
    option_idx: u32,
    targets: &UseTargets,
    allowed: Result<(), Retcode>,
) -> Result<UsePlan, Retcode> {
    if count == 0 {
        return Err(Retcode::FAIL);
    }

    let item = stack_item(world, player, guid)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .item()
        .materials
        .get(item)
        .filter(|row| row.item_type == ItemType::Material)
        .ok_or(Retcode::ITEM_NOT_USABLE)?;

    let max_use_count = if row.use_on_gain {
        stack_limit(&data, item)
    } else {
        row.max_use_count
    };

    if max_use_count < count {
        return Err(Retcode::ITEM_INVALID_USE_COUNT);
    }

    check_player_gates(world, player, row)?;
    allowed?;

    let cost = Cost(vec![ItemCount { item, count }]);
    let cost =
        check_cost(world, player, &cost, REASON).map_err(|_| Retcode::ITEM_INVALID_USE_COUNT)?;
    if !is_built(world, row) {
        return Err(Retcode::ITEM_NOT_USABLE);
    }

    let chosen = use_targets(row.use_target, targets)?;
    let chosen = filter_satiated(row, chosen)?;
    for item_use in &row.item_use {
        check_op(world, player, &data, item_use, count, option_idx, targets)?;
        check_claimed(world, player, item_use.use_op)?;
    }

    let targets = chosen.iter().map(|target| target.guid).collect();

    Ok(UsePlan { item, count, option_idx, cost, targets })
}

/// The item of the guid's stack, or why an equipment guid cannot be used.
fn stack_item(world: &World, player: Entity, guid: Guid) -> Result<ItemId, Retcode> {
    let Some(item) = world
        .get::<ItemStacks>(player)
        .and_then(|stacks| stacks.item_by_guid(guid))
    else {
        return Err(match owned_equipment(world, player, guid) {
            Some(_) => Retcode::ITEM_NOT_USABLE,
            None => Retcode::ITEM_NOT_EXIST,
        });
    };

    Ok(item)
}

/// The player level and cooldown checks of a material.
fn check_player_gates(world: &World, player: Entity, row: &MaterialRow) -> Result<(), Retcode> {
    if row.use_level > crate::basic::level(world, player) {
        return Err(Retcode::ITEM_NEED_PLAYER_LEVEL);
    }

    if in_cooldown(world, player, row.cd_group) {
        return Err(Retcode::ITEM_IN_COOLDOWN);
    }

    Ok(())
}

fn use_targets(kind: ItemUseTarget, targets: &UseTargets) -> Result<Vec<UseTarget>, Retcode> {
    let one = |target: Option<UseTarget>| target.map(|target| vec![target]);
    let found = match kind {
        ItemUseTarget::None => Some(Vec::new()),
        ItemUseTarget::CurTeam => Some(targets.team.clone()),
        ItemUseTarget::CurAvatar => one(targets.current),
        ItemUseTarget::SpecifyAvatar
        | ItemUseTarget::SpecifyAliveAvatar
        | ItemUseTarget::SpecifyDeadAvatar => one(targets.chosen),
        ItemUseTarget::PlayerAvatar => {
            let player_avatar = targets.player_avatar.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
            Some(vec![player_avatar])
        }
        ItemUseTarget::Other => None,
    };

    let found = found.ok_or(Retcode::ITEM_INVALID_TARGET)?;
    let alive = found.iter().all(|target| target.life == LifeState::Alive);
    let dead = found.iter().all(|target| target.life == LifeState::Dead);

    match kind {
        ItemUseTarget::SpecifyAliveAvatar if !alive => Err(Retcode::AVATAR_NOT_ALIVE),
        ItemUseTarget::SpecifyDeadAvatar if !dead => Err(Retcode::AVATAR_NOT_DEAD),
        _ => Ok(found),
    }
}

/// A satiation dish feeds only the living who are not full.
fn filter_satiated(row: &MaterialRow, targets: Vec<UseTarget>) -> Result<Vec<UseTarget>, Retcode> {
    if row.satiation_params.is_empty() {
        return Ok(targets);
    }

    let hungry: Vec<_> = targets
        .into_iter()
        .filter(|target| !target.satiation_full && target.life == LifeState::Alive)
        .collect();
    if hungry.is_empty() {
        return Err(Retcode::ALL_TARGET_SATIATION_FULL);
    }

    Ok(hungry)
}

fn is_built(world: &World, row: &MaterialRow) -> bool {
    let claims = world.get_resource::<UseOpClaims>();
    let claimed = |op| claims.is_some_and(|claims| claims.get(op).is_some());
    let runs = |op: ItemUseOp| BUILT_OPS.contains(&op) || claimed(op);

    row.use_target != ItemUseTarget::Other
        && row.item_use.iter().all(|item_use| runs(item_use.use_op))
}

/// The use config check and the chest's loose grant check.
fn check_op(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    item_use: &ItemUse,
    count: u32,
    option_idx: u32,
    targets: &UseTargets,
) -> Result<(), Retcode> {
    match item_use.use_op {
        ItemUseOp::AddItem => {
            let line = added_item(item_use, count).ok_or(Retcode::FAIL)?;
            match check_added(world, player, item_use.use_op, line) {
                Err(Retcode::RESIN_EXCEED_LIMIT) => Err(Retcode::RESIN_GAIN_FAILED),
                checked => checked,
            }
        }
        ItemUseOp::CombineItem => {
            let (need, line) = combined_item(item_use).ok_or(Retcode::FAIL)?;
            if count != need {
                return Err(Retcode::ITEM_COMBINE_COUNT_NOT_ENOUGH);
            }

            check_added(world, player, item_use.use_op, line)
        }
        ItemUseOp::ChestSelectItem => {
            let line = selected_item(item_use, option_idx, count).ok_or(Retcode::FAIL)?;
            check_added(world, player, item_use.use_op, line)
        }
        ItemUseOp::AddSelectItem => {
            let line = selected_single(item_use, option_idx).ok_or(Retcode::FAIL)?;
            check_added(world, player, item_use.use_op, line)
        }
        ItemUseOp::GrantSelectReward => {
            let reward_id = selected_id(item_use, option_idx).ok_or(Retcode::FAIL)?;
            let items = reward::items(data, RewardId(reward_id)).map_err(|_| Retcode::FAIL)?;
            let reason = ActionReason::limited(ActionReasonType::NONE, use_limit(item_use.use_op));

            check_grant(world, player, &items, reason)
        }
        ItemUseOp::OpenRandomChest => {
            let drop = chest_drop(item_use).ok_or(Retcode::FAIL)?;
            data.drops().drops.get(drop).ok_or(Retcode::FAIL)?;
            let mut reachable = Vec::new();
            for item in drop::reachable_items(data, drop) {
                // An item the bag can't hold refuses rather than vanishing.
                classify(data, item).ok_or(Retcode::FAIL)?;
                reachable.push(ItemCount { item, count: 1 });
            }

            let reason = ActionReason::limited(REASON, use_limit(item_use.use_op));

            check_loose(world, player, &reachable, reason)
        }
        ItemUseOp::ReliveAvatar => check_relive(targets),
        ItemUseOp::UnlockCookRecipe
        | ItemUseOp::UnlockForge
        | ItemUseOp::UnlockCombine
        | ItemUseOp::UnlockFurnitureSuite => check_unlock(data, item_use),
        _ => Ok(()),
    }
}

fn check_claimed(world: &mut World, player: Entity, op: ItemUseOp) -> Result<(), Retcode> {
    let claims = world.get_resource::<UseOpClaims>();
    let check = claims.and_then(|claims| claims.get(op)).flatten();

    match check {
        Some(check) => check(world, player),
        None => Ok(()),
    }
}

/// The add check with reason `NONE` and the exceed notify cleared.
fn check_added(
    world: &mut World,
    player: Entity,
    op: ItemUseOp,
    line: ItemCount,
) -> Result<(), Retcode> {
    let reason = ActionReason {
        is_show_check_add_item_exceed_limit_notify: false,
        ..ActionReason::limited(ActionReasonType::NONE, use_limit(op))
    };
    check_grant(world, player, &[line], reason)
}

/// The use check for the craft and suite unlocks: param 0 names a row of its table.
fn check_unlock(data: &ResourcePack, item_use: &ItemUse) -> Result<(), Retcode> {
    let param = item_use.use_param.first();
    let id: u32 = param
        .and_then(|param| param.trim().parse().ok())
        .ok_or(Retcode::FAIL)?;
    let known = match item_use.use_op {
        ItemUseOp::UnlockCookRecipe => data.craft().recipes.get(id).is_some(),
        ItemUseOp::UnlockForge => data.craft().forges.get(id).is_some(),
        ItemUseOp::UnlockFurnitureSuite => data.home().suites.get(id).is_some(),
        _ => data.craft().combines.get(id).is_some(),
    };

    known.then_some(()).ok_or(Retcode::FAIL)
}

/// The use check for `ITEM_USE_RELIVE_AVATAR`.
fn check_relive(targets: &UseTargets) -> Result<(), Retcode> {
    if targets
        .team
        .iter()
        .all(|target| target.life != LifeState::Alive)
    {
        return Err(Retcode::AVATAR_IS_REVIVING);
    }

    let chosen = targets.chosen.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    if targets
        .current
        .is_some_and(|current| current.guid == chosen.guid)
    {
        return Err(Retcode::CAN_NOT_USE_REVIVE_ITEM_FOR_CUR_AVATAR);
    }

    Ok(())
}

/// Pays, runs the player-side ops, emits `ItemUsed`, starts the cooldown.
pub fn consume(world: &mut World, plan: UsePlan) -> Vec<ItemEffect> {
    let UsePlan { item, count, option_idx, cost, targets } = plan;
    let player = cost.player();
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return Vec::new();
    };

    pay(world, cost);

    let mut effects = Vec::new();
    for item_use in &row.item_use {
        effects.extend(world_effect(item_use, row.use_target, count, &targets));
        match item_use.use_op {
            ItemUseOp::AddItem => {
                let line = added_item(item_use, count);
                grant_added(world, player, item_use.use_op, line);
            }
            ItemUseOp::CombineItem => {
                let line = combined_item(item_use).map(|(_, line)| line);
                grant_added(world, player, item_use.use_op, line);
            }
            ItemUseOp::OpenRandomChest => open_chest(world, player, item_use, count),
            ItemUseOp::ChestSelectItem => {
                let line = selected_item(item_use, option_idx, count);
                grant_added(world, player, item_use.use_op, line);
                effects.extend(picked(line.into_iter().collect()));
            }
            ItemUseOp::AddSelectItem => {
                let line = selected_single(item_use, option_idx);
                grant_added(world, player, item_use.use_op, line);
                effects.extend(picked(line.into_iter().collect()));
            }
            ItemUseOp::GrantSelectReward => {
                let items = grant_selected_reward(world, player, item_use, option_idx);
                effects.extend(picked(items));
            }
            ItemUseOp::AddPersistStamina => add_persist_stamina(world, player, item_use, count),
            ItemUseOp::AddGadgetChainLevel => add_chain_levels(world, player, item_use, count),
            ItemUseOp::AddAvatarExtraProperty if row.use_target == ItemUseTarget::PlayerAvatar => {
                add_extra_props(world, player, item_use, count, &targets);
            }
            _ => {}
        }
    }

    if let [param_a, param_b, ..] = row.satiation_params[..] {
        effects.push(ItemEffect::Satiation { avatars: targets, param_a, param_b, count });
    }

    emit_player(world, player, PlayerEventKind::ItemUsed { item, count });
    start(world, player, row.cd_group, row.cd_time_s);

    effects
}

/// What one op does to the world, `None` for an op of the player's own data.
fn world_effect(
    item_use: &ItemUse,
    target: ItemUseTarget,
    count: u32,
    avatars: &[Guid],
) -> Option<ItemEffect> {
    match item_use.use_op {
        ItemUseOp::MakeGadget => made_gadget(item_use),
        ItemUseOp::AddElemEnergy => elem_energy(item_use, count),
        ItemUseOp::AddAllEnergy => {
            let value = param_f32(item_use, 0)? * count as f32;
            Some(ItemEffect::AllEnergy { value })
        }
        ItemUseOp::AddCurStamina => {
            let points = param_f32(item_use, 0)?;
            Some(ItemEffect::Stamina { points })
        }
        ItemUseOp::AddCurHp => {
            let hp = param_f32(item_use, 0)? * count as f32;
            Some(ItemEffect::CurHp { hp, avatars: avatars.to_vec() })
        }
        ItemUseOp::ReliveAvatar => Some(ItemEffect::Relive { avatars: avatars.to_vec() }),
        ItemUseOp::AddServerBuff => server_buff(item_use, target, avatars),
        _ => None,
    }
}

/// The world effects of a material used on gain, its player side having run in the grant.
pub fn gained_effects(
    data: &ResourcePack,
    item: ItemId,
    count: u32,
    targets: &UseTargets,
) -> Result<Vec<ItemEffect>, Retcode> {
    let row = data.item().materials.get(item);
    let row = row.ok_or(Retcode::ITEM_NOT_USABLE)?;
    let avatars: Vec<Guid> = use_targets(row.use_target, targets)?
        .iter()
        .map(|target| target.guid)
        .collect();
    let effect = |item_use| world_effect(item_use, row.use_target, count, &avatars);

    Ok(row.item_use.iter().filter_map(effect).collect())
}

/// Adds param 0 times the count to the persisted stamina limit, in stamina, not hundredths.
fn add_persist_stamina(world: &mut World, player: Entity, item_use: &ItemUse, count: u32) {
    let Some(stamina) = param_f32(item_use, 0) else {
        warn!(
            "stamina limit item params {:?} unreadable",
            item_use.use_param
        );
        return;
    };

    let hundredths = (stamina * count as f32 * 100.0) as u32;
    let reason = PropChangeReason::ITEM;
    crate::basic::add_stamina_limit(world, player, StaminaValue(hundredths), reason);
}

/// Adds under the op's limit.
///
/// `None` failed its check, so never gets here.
fn grant_added(world: &mut World, player: Entity, op: ItemUseOp, line: Option<ItemCount>) {
    if let Some(line) = line {
        let reason = ActionReason::limited(REASON, use_limit(op));
        grant(world, player, &[line], reason);
    }
}

/// Grants under the use item reward limit, its check having already passed.
fn grant_selected_reward(
    world: &mut World,
    player: Entity,
    item_use: &ItemUse,
    option_idx: u32,
) -> Vec<ItemCount> {
    let Some(reward_id) = selected_id(item_use, option_idx).map(RewardId) else {
        return Vec::new();
    };

    let data = world.resource::<GameData>().0.clone();
    let Ok(items) = reward::items(&data, reward_id) else {
        return Vec::new();
    };

    let reason = ActionReason::limited(REASON, use_limit(item_use.use_op));
    if !check_and_record_reward(world, player, reward_id, reason.item_limit) {
        return Vec::new();
    }

    grant(world, player, &items, reason);

    items
}

fn picked(items: Vec<ItemCount>) -> Option<ItemEffect> {
    (!items.is_empty()).then_some(ItemEffect::Picked { items })
}

/// A missing single pick fails.
pub fn selected_items(
    data: &ResourcePack,
    chest: ItemId,
    option_idx: u32,
) -> Result<Vec<(ItemLimitType, ItemCount)>, Retcode> {
    let Some(row) = data.item().materials.get(chest) else {
        return Ok(Vec::new());
    };

    let mut lines = Vec::new();
    for item_use in &row.item_use {
        let limit = use_limit(item_use.use_op);
        match item_use.use_op {
            ItemUseOp::GrantSelectReward => {
                let reward_id = selected_id(item_use, option_idx).map(RewardId);
                let items = reward_id.and_then(|id| reward::items(data, id).ok());
                lines.extend(items.into_iter().flatten().map(|line| (limit, line)));
            }
            ItemUseOp::AddSelectItem => {
                let line = selected_single(item_use, option_idx).ok_or(Retcode::FAIL)?;
                lines.push((limit, line));
            }
            _ => {}
        }
    }

    Ok(lines)
}

/// Param 0 is `"11,12,13"`.
///
/// Option 0 and 1 both pick the first.
fn selected_id(item_use: &ItemUse, option_idx: u32) -> Option<u32> {
    let id = option_entry(item_use, option_idx)?.parse().ok()?;
    (id != 0).then_some(id)
}

/// Parses `"104112:1,104122:1"`, the count times the uses.
fn selected_item(item_use: &ItemUse, option_idx: u32, count: u32) -> Option<ItemCount> {
    let (item, each) = option_entry(item_use, option_idx)?.split_once(':')?;
    let item: u32 = item.parse().ok()?;
    let each: u32 = each.parse().ok()?;
    if item == 0 || each == 0 {
        return None;
    }

    Some(ItemCount {
        item: ItemId(item),
        count: each.saturating_mul(count),
    })
}

fn option_entry(item_use: &ItemUse, option_idx: u32) -> Option<&str> {
    let index = option_idx.saturating_sub(1) as usize;
    item_use.use_param.first()?.split(',').nth(index)
}

/// `ITEM_USE_ADD_SELECT_ITEM` grants one whatever the used count.
fn selected_single(item_use: &ItemUse, option_idx: u32) -> Option<ItemCount> {
    let item = ItemId(selected_id(item_use, option_idx)?);
    Some(ItemCount { item, count: 1 })
}

fn open_chest(world: &mut World, player: Entity, item_use: &ItemUse, count: u32) {
    let Some(drop) = chest_drop(item_use) else {
        return;
    };

    let level = crate::basic::level(world, player);
    let reason = ActionReason::limited(REASON, use_limit(item_use.use_op));

    match roll_drop(world, player, drop, count, level, reason.item_limit) {
        Ok(items) => {
            grant(world, player, &items, reason);
        }
        Err(error) => warn!("{error}; the used chest gives nothing"),
    }
}

/// `["106", "60"]`: the item and how many per use.
pub(super) fn added_item(item_use: &ItemUse, count: u32) -> Option<ItemCount> {
    let item = ItemId(item_use.use_param.first()?.parse().ok()?);
    let each: u32 = item_use.use_param.get(1)?.parse().ok()?;

    Some(ItemCount { item, count: each.saturating_mul(count) })
}

/// The count a combine takes, and the one line it makes whatever that count.
fn combined_item(item_use: &ItemUse) -> Option<(u32, ItemCount)> {
    let [need, item, made, ..] = &item_use.use_param[..] else {
        return None;
    };
    let line = ItemCount {
        item: ItemId(item.parse().ok()?),
        count: made.parse().ok()?,
    };

    Some((need.parse().ok()?, line))
}

/// A chest's roll counts apart.
fn use_limit(op: ItemUseOp) -> ItemLimitType {
    match op {
        ItemUseOp::AddItem
        | ItemUseOp::CombineItem
        | ItemUseOp::ChestSelectItem
        | ItemUseOp::AddSelectItem => ItemLimitType::USE_ITEM,
        ItemUseOp::GrantSelectReward => ItemLimitType::USE_ITEM_REWARD,
        ItemUseOp::OpenRandomChest => ItemLimitType::RANDOM_CHEST,
        _ => ItemLimitType::NONE,
    }
}

fn chest_drop(item_use: &ItemUse) -> Option<DropId> {
    Some(DropId(item_use.use_param.first()?.parse().ok()?))
}

/// `["1", "50", ""]`: the element, then its own avatars' energy and the others', blank being 0.
fn elem_energy(item_use: &ItemUse, count: u32) -> Option<ItemEffect> {
    let element = item_use.use_param.first()?.parse().ok()?;
    let times = count as f32;

    Some(ItemEffect::ElemEnergy {
        element,
        same: param_f32(item_use, 1).unwrap_or(0.0) * times,
        other: param_f32(item_use, 2).unwrap_or(0.0) * times,
    })
}

/// `["100102", "31"]`: the buff and its seconds, blank for the row's time.
fn server_buff(item_use: &ItemUse, target: ItemUseTarget, avatars: &[Guid]) -> Option<ItemEffect> {
    let buff: u32 = item_use.use_param.first()?.parse().ok()?;
    if buff == 0 {
        return None;
    }

    let duration_ms = (param_f32(item_use, 1).unwrap_or(0.0) * 1000.0) as i32 as u32;

    Some(match target {
        ItemUseTarget::CurTeam => ItemEffect::TeamBuff { buff, duration_ms },
        _ => ItemEffect::AvatarBuff { buff, duration_ms, avatars: avatars.to_vec() },
    })
}

/// `["100010", "1"]`: the chain and the levels each use adds, past `maxLevel` clamped.
fn add_chain_levels(world: &mut World, player: Entity, item_use: &ItemUse, count: u32) {
    let param = |slot: usize| item_use.use_param.get(slot)?.parse::<u32>().ok();
    let (Some(chain_id), Some(levels)) = (param(0), param(1)) else {
        warn!("chain item params {:?} unreadable", item_use.use_param);
        return;
    };

    let level = chain_level(world, player, chain_id).unwrap_or(0);
    let raised = level.saturating_add(levels.saturating_mul(count));
    set_chain_level(world, player, chain_id, raised, ChainNotify::Send);
}

/// Param 0 is the extra prop id.
///
/// A bad one is logged and skipped.
fn add_extra_props(
    world: &mut World,
    player: Entity,
    item_use: &ItemUse,
    count: u32,
    targets: &[Guid],
) {
    let Some(id) = item_use
        .use_param
        .first()
        .and_then(|id| id.trim().parse().ok())
    else {
        warn!("extra prop item has no id in {:?}", item_use.use_param);
        return;
    };

    for guid in targets {
        if let Some(avatar) = crate::avatar::by_guid(world, player, *guid) {
            crate::avatar::add_extra_prop(world, avatar, id, count);
        }
    }
}

/// Gives up on a param 0 that is no number.
fn made_gadget(item_use: &ItemUse) -> Option<ItemEffect> {
    let gadget_id = item_use.use_param.first()?.parse().ok()?;
    Some(ItemEffect::MakeGadget { gadget_id: GadgetId(gadget_id) })
}

fn param_f32(item_use: &ItemUse, slot: usize) -> Option<f32> {
    item_use.use_param.get(slot)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{
        GadgetChainLevelChangeNotify, ItemCdGroupTimeNotify, PlayerPropChangeReasonNotify,
    };
    use open_shen_resources::{GadgetChainRow, Table};
    use open_shen_types::FightProp;

    use super::*;
    use crate::avatar::{AvatarExtraProps, by_guid};
    use crate::basic::prop;
    use crate::basic::props::PlayerProp;
    use crate::basic::testing::{
        BLANK_FORMULA, BUFF_DISH, CHAIN_ITEM, CLAIMABLE, DULL_BLADE, ENERGY_DISH, EXTRA_PROP,
        EXTRA_PROP_ITEM, FINE_ORE, FORGE_FORMULA, FRAGILE_RESIN, GADGET_ITEM, HEAL_DISH, HP_ITEM,
        Harness, ITEM_CHAIN, ITEM_SELECTOR, LOOT_CHEST, ORE, ORE_PIECE, ORE_SELECTOR, REVIVE_DISH,
        REWARD_SELECTOR, SCARLET_QUARTZ, SINGLE, SINGLE_PIECE, STAMINA_DISH, STAMINA_LIMIT_ITEM,
        STRAY_COMBINE, STRAY_FORGE, STRAY_RECIPE, STRAY_SUITE_SCROLL, SUITE_SCROLL, test_pack,
    };
    use crate::item::{EquipInit, count, grant, grant_equipment};
    use crate::scene_progress::GadgetChains;
    use crate::team::tests::born;

    fn holding(items: &[(ItemId, u32)]) -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let items: Vec<_> = items
            .iter()
            .map(|&(item, count)| ItemCount { item, count })
            .collect();
        grant(
            &mut harness.world,
            player,
            &items,
            ActionReasonType::GM.into(),
        );
        harness.settle();
        harness.sent();

        harness
    }

    fn guid_of(harness: &Harness, item: ItemId) -> Guid {
        let stacks = harness.world.get::<ItemStacks>(harness.player).unwrap();
        stacks.stack(item).unwrap().guid
    }

    fn try_use(
        harness: &mut Harness,
        item: ItemId,
        count: u32,
    ) -> Result<Vec<ItemEffect>, Retcode> {
        use_on(harness, item, count, &UseTargets::default())
    }

    fn use_on(
        harness: &mut Harness,
        item: ItemId,
        count: u32,
        targets: &UseTargets,
    ) -> Result<Vec<ItemEffect>, Retcode> {
        let player = harness.player;
        let guid = guid_of(harness, item);
        let plan = check_use(&mut harness.world, player, guid, count, 0, targets, Ok(()))?;

        Ok(consume(&mut harness.world, plan))
    }

    fn pick(
        harness: &mut Harness,
        item: ItemId,
        count: u32,
        option_idx: u32,
    ) -> Result<Vec<ItemEffect>, Retcode> {
        let player = harness.player;
        let guid = guid_of(harness, item);
        let targets = UseTargets::default();
        let plan = check_use(
            &mut harness.world,
            player,
            guid,
            count,
            option_idx,
            &targets,
            Ok(()),
        )?;

        Ok(consume(&mut harness.world, plan))
    }

    fn option_list(param: &str) -> ItemUse {
        ItemUse {
            use_op: ItemUseOp::ChestSelectItem,
            use_param: vec![param.to_owned(), String::new()],
        }
    }

    const ALIVE: UseTarget = UseTarget {
        guid: Guid(11),
        life: LifeState::Alive,
        satiation_full: false,
    };
    const FULL: UseTarget = UseTarget { guid: Guid(12), satiation_full: true, ..ALIVE };
    const DEAD: UseTarget = UseTarget { guid: Guid(13), life: LifeState::Dead, ..ALIVE };

    /// `ALIVE` is current, `chosen` is the request's target.
    fn team_of(team: &[UseTarget], chosen: Option<UseTarget>) -> UseTargets {
        UseTargets {
            team: team.to_vec(),
            current: team.first().copied(),
            chosen,
            ..UseTargets::default()
        }
    }

    #[test]
    fn an_extra_prop_item_raises_the_hero_s_extra_props_up_to_the_rows_max_count() {
        let mut harness = holding(&[(EXTRA_PROP_ITEM, 5)]);
        let hero = born(&mut harness);
        let refused = try_use(&mut harness, EXTRA_PROP_ITEM, 1);
        assert_eq!(refused.unwrap_err(), Retcode::CAN_NOT_FIND_AVATAR);

        let targets = UseTargets {
            player_avatar: Some(UseTarget { guid: hero, ..ALIVE }),
            ..UseTargets::default()
        };

        use_on(&mut harness, EXTRA_PROP_ITEM, 1, &targets).unwrap();
        use_on(&mut harness, EXTRA_PROP_ITEM, 2, &targets).unwrap();

        let avatar = by_guid(&harness.world, harness.player, hero).unwrap();
        let extra = harness.world.get::<AvatarExtraProps>(avatar).unwrap();
        assert_eq!(extra.0, [(EXTRA_PROP, 2)].into());
        let sources = harness.world.get::<PropSources>(avatar).unwrap();
        let props = &sources.get(PropSource::Extra).unwrap().0;
        assert_eq!(props, &[(FightProp::BaseAttack, 6.0)]);
        assert_eq!(count(&harness.world, harness.player, EXTRA_PROP_ITEM), 2);
    }

    #[test]
    fn a_gained_scarlet_quartz_buffs_the_team_for_its_seconds() {
        let targets = team_of(&[ALIVE], None);

        let effects = gained_effects(&test_pack(), SCARLET_QUARTZ, 1, &targets).unwrap();

        let buff = ItemEffect::TeamBuff { buff: 500_101, duration_ms: 25_000 };
        assert_eq!(effects, [buff]);
    }

    #[test]
    fn a_gadget_item_makes_its_gadget() {
        let mut harness = holding(&[(GADGET_ITEM, 2)]);

        let effects = try_use(&mut harness, GADGET_ITEM, 1).unwrap();

        let made = ItemEffect::MakeGadget { gadget_id: GadgetId(70_300_080) };
        assert_eq!(effects, [made]);
        assert_eq!(count(&harness.world, harness.player, GADGET_ITEM), 1);
    }

    #[test]
    fn a_stamina_dish_gives_its_stamina_once_then_waits_out_its_cooldown() {
        let mut harness = holding(&[(STAMINA_DISH, 2)]);

        let effects = try_use(&mut harness, STAMINA_DISH, 1).unwrap();
        harness.settle();

        assert_eq!(effects, [ItemEffect::Stamina { points: 40.0 }]);
        assert_eq!(count(&harness.world, harness.player, STAMINA_DISH), 1);
        let sent = harness.sent();
        let cooldown = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::ItemCdGroupTimeNotify)
            .map(|packet| ItemCdGroupTimeNotify::try_from(packet.clone()).unwrap())
            .unwrap();
        assert_eq!(
            cooldown.item_cd_map.keys().copied().collect::<Vec<_>>(),
            [98]
        );
        let again = try_use(&mut harness, STAMINA_DISH, 1);
        assert_eq!(again.unwrap_err(), Retcode::ITEM_IN_COOLDOWN);
        assert_eq!(count(&harness.world, harness.player, STAMINA_DISH), 1);
    }

    #[test]
    fn an_energy_dish_names_its_element_and_both_amounts() {
        let mut harness = holding(&[(ENERGY_DISH, 1)]);
        let effects = try_use(&mut harness, ENERGY_DISH, 1).unwrap();
        let energy = ItemEffect::ElemEnergy { element: 1, same: 50.0, other: 0.0 };
        assert_eq!(effects, [energy]);
    }

    #[test]
    fn a_count_of_0_past_the_use_limit_or_past_what_is_held_is_refused() {
        let mut harness = holding(&[(STAMINA_DISH, 1), (FRAGILE_RESIN, 1)]);
        assert_eq!(
            try_use(&mut harness, STAMINA_DISH, 0).unwrap_err(),
            Retcode::FAIL
        );
        assert_eq!(
            try_use(&mut harness, STAMINA_DISH, 2).unwrap_err(),
            Retcode::ITEM_INVALID_USE_COUNT
        );
        assert_eq!(
            try_use(&mut harness, FRAGILE_RESIN, 2).unwrap_err(),
            Retcode::ITEM_INVALID_USE_COUNT
        );
        let player = harness.player;
        let nothing = check_use(
            &mut harness.world,
            player,
            Guid(42),
            1,
            0,
            &UseTargets::default(),
            Ok(()),
        );
        assert_eq!(nothing.unwrap_err(), Retcode::ITEM_NOT_EXIST);
    }

    #[test]
    fn a_refused_allow_verdict_comes_after_the_item_exists() {
        let mut harness = holding(&[(STAMINA_DISH, 1)]);
        let player = harness.player;
        let guid = guid_of(&harness, STAMINA_DISH);
        let targets = UseTargets::default();
        let refused = Err(Retcode::IN_TOWER_LEVEL);

        let missing = check_use(
            &mut harness.world,
            player,
            Guid(42),
            1,
            0,
            &targets,
            refused,
        );
        let held = check_use(&mut harness.world, player, guid, 1, 0, &targets, refused);

        assert_eq!(missing.unwrap_err(), Retcode::ITEM_NOT_EXIST);
        assert_eq!(held.unwrap_err(), Retcode::IN_TOWER_LEVEL);
    }

    #[test]
    fn a_weapon_guid_is_not_usable() {
        let mut harness = holding(&[]);
        let player = harness.player;
        let blade = grant_equipment(
            &mut harness.world,
            player,
            DULL_BLADE,
            EquipInit::NEW_WEAPON,
        );
        let guid = blade.obtained[0].guid.unwrap();

        let refused = check_use(
            &mut harness.world,
            player,
            guid,
            1,
            0,
            &UseTargets::default(),
            Ok(()),
        );
        assert_eq!(refused.unwrap_err(), Retcode::ITEM_NOT_USABLE);
    }

    #[test]
    fn a_team_hp_item_heals_its_param_times_the_count() {
        let mut harness = holding(&[(HP_ITEM, 2)]);
        let targets = team_of(&[ALIVE, DEAD], None);

        let effects = use_on(&mut harness, HP_ITEM, 2, &targets).unwrap();

        let heal = ItemEffect::CurHp { hp: 600.0, avatars: vec![ALIVE.guid, DEAD.guid] };
        assert_eq!(effects, [heal]);
        assert_eq!(count(&harness.world, harness.player, HP_ITEM), 0);
    }

    /// `ITEM_CHAIN` at `level` of 5, its row in the pack.
    fn with_chain(harness: &mut Harness, level: u32) {
        let row = GadgetChainRow {
            chain_id: ITEM_CHAIN,
            max_level: 5,
            ..GadgetChainRow::default()
        };

        let mut gadget = crate::scene_progress::tests::gadget_tables();
        gadget.chains = Table::from_rows("chains", vec![row]).unwrap();
        let mut pack = test_pack();
        pack.set_gadget(gadget);
        harness.world.insert_resource(GameData(Arc::new(pack)));
        let chains = GadgetChains(BTreeMap::from([(ITEM_CHAIN, level)]));
        harness.world.entity_mut(harness.player).insert(chains);
    }

    #[test]
    fn a_chain_item_raises_its_chain_by_its_levels_and_tells_the_player() {
        let mut harness = holding(&[(CHAIN_ITEM, 1)]);
        with_chain(&mut harness, 1);

        let effects = try_use(&mut harness, CHAIN_ITEM, 1).unwrap();
        harness.settle();

        assert!(effects.is_empty());
        assert_eq!(
            chain_level(&harness.world, harness.player, ITEM_CHAIN),
            Some(3)
        );
        let told: Vec<_> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| GadgetChainLevelChangeNotify::try_from(packet).ok())
            .collect();
        assert_eq!(told.len(), 1);
        assert_eq!(
            told[0].gadget_chain_level_map,
            BTreeMap::from([(ITEM_CHAIN, 3)])
        );
        assert_eq!(count(&harness.world, harness.player, CHAIN_ITEM), 0);
    }

    #[test]
    fn a_chain_item_stops_at_its_chains_max_level() {
        let mut harness = holding(&[(CHAIN_ITEM, 1)]);
        with_chain(&mut harness, 4);

        try_use(&mut harness, CHAIN_ITEM, 1).unwrap();

        assert_eq!(
            chain_level(&harness.world, harness.player, ITEM_CHAIN),
            Some(5)
        );
    }

    #[test]
    fn a_team_dish_adds_a_team_buff_with_its_own_time() {
        let mut harness = holding(&[(BUFF_DISH, 1)]);
        let targets = team_of(&[ALIVE], None);

        let effects = use_on(&mut harness, BUFF_DISH, 1, &targets).unwrap();

        let buff = ItemEffect::TeamBuff { buff: 120_201, duration_ms: 300_000 };
        assert_eq!(effects, [buff]);
    }

    #[test]
    fn a_healing_dish_buffs_its_chosen_avatar_and_fills_its_satiation() {
        let mut harness = holding(&[(HEAL_DISH, 1)]);
        let targets = team_of(&[ALIVE, FULL], Some(ALIVE));

        let effects = use_on(&mut harness, HEAL_DISH, 1, &targets).unwrap();

        let avatars = vec![ALIVE.guid];
        let buff = ItemEffect::AvatarBuff {
            buff: 100_102,
            duration_ms: 31_000,
            avatars: avatars.clone(),
        };

        let satiation = ItemEffect::Satiation {
            avatars,
            param_a: 14.0,
            param_b: 69_000.0,
            count: 1,
        };

        assert_eq!(effects, [buff, satiation]);
    }

    #[test]
    fn a_full_avatar_refuses_a_satiation_dish() {
        let mut harness = holding(&[(HEAL_DISH, 1)]);
        let targets = team_of(&[ALIVE, FULL], Some(FULL));

        let refused = use_on(&mut harness, HEAL_DISH, 1, &targets);

        assert_eq!(refused.unwrap_err(), Retcode::ALL_TARGET_SATIATION_FULL);
        assert_eq!(count(&harness.world, harness.player, HEAL_DISH), 1);
    }

    #[test]
    fn a_dead_avatar_target_is_refused_for_a_healing_item() {
        let mut harness = holding(&[(HEAL_DISH, 1)]);
        let targets = team_of(&[ALIVE, DEAD], Some(DEAD));

        let refused = use_on(&mut harness, HEAL_DISH, 1, &targets);

        assert_eq!(refused.unwrap_err(), Retcode::AVATAR_NOT_ALIVE);
    }

    #[test]
    fn a_missing_target_is_an_invalid_target() {
        let mut harness = holding(&[(HEAL_DISH, 1), (REVIVE_DISH, 1)]);
        let targets = team_of(&[ALIVE], None);

        let heal = use_on(&mut harness, HEAL_DISH, 1, &targets);
        let revive = use_on(&mut harness, REVIVE_DISH, 1, &targets);

        assert_eq!(heal.unwrap_err(), Retcode::ITEM_INVALID_TARGET);
        assert_eq!(revive.unwrap_err(), Retcode::ITEM_INVALID_TARGET);
    }

    #[test]
    fn a_revive_item_needs_a_dead_target() {
        let mut harness = holding(&[(REVIVE_DISH, 1)]);
        let targets = team_of(&[ALIVE, FULL], Some(FULL));

        let refused = use_on(&mut harness, REVIVE_DISH, 1, &targets);

        assert_eq!(refused.unwrap_err(), Retcode::AVATAR_NOT_DEAD);
    }

    #[test]
    fn a_revive_dish_relives_then_buffs_its_dead_target() {
        let mut harness = holding(&[(REVIVE_DISH, 1)]);
        let targets = team_of(&[ALIVE, DEAD], Some(DEAD));

        let effects = use_on(&mut harness, REVIVE_DISH, 1, &targets).unwrap();

        let avatars = vec![DEAD.guid];
        let relive = ItemEffect::Relive { avatars: avatars.clone() };
        let buff = ItemEffect::AvatarBuff { buff: 200_102, duration_ms: 0, avatars };
        assert_eq!(effects, [relive, buff]);
        assert_eq!(count(&harness.world, harness.player, REVIVE_DISH), 0);
    }

    #[test]
    fn a_revive_dish_is_refused_for_the_current_avatar_or_a_dead_team() {
        let mut harness = holding(&[(REVIVE_DISH, 1)]);
        let dead_current = UseTargets {
            current: Some(DEAD),
            ..team_of(&[ALIVE, DEAD], Some(DEAD))
        };

        let all_dead = team_of(&[DEAD], Some(DEAD));

        let current = use_on(&mut harness, REVIVE_DISH, 1, &dead_current);
        let team = use_on(&mut harness, REVIVE_DISH, 1, &all_dead);

        assert_eq!(
            current.unwrap_err(),
            Retcode::CAN_NOT_USE_REVIVE_ITEM_FOR_CUR_AVATAR
        );
        assert_eq!(team.unwrap_err(), Retcode::AVATAR_IS_REVIVING);
        assert_eq!(count(&harness.world, harness.player, REVIVE_DISH), 1);
    }

    #[test]
    fn a_claimed_op_is_used_up_and_left_to_its_feature() {
        let mut harness = holding(&[(CLAIMABLE, 1)]);
        let refused = try_use(&mut harness, CLAIMABLE, 1);
        assert_eq!(refused.unwrap_err(), Retcode::ITEM_NOT_USABLE);

        claim_use_op(&mut harness.world, ItemUseOp::AddExp);
        let effects = try_use(&mut harness, CLAIMABLE, 1).unwrap();
        harness.settle();
        assert!(effects.is_empty());
        assert_eq!(count(&harness.world, harness.player, CLAIMABLE), 0);
        let used = PlayerEventKind::ItemUsed { item: CLAIMABLE, count: 1 };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn fragile_resin_adds_its_resin_times_the_count_unless_resin_is_full() {
        let mut harness = holding(&[(FRAGILE_RESIN, 3)]);
        try_use(&mut harness, FRAGILE_RESIN, 2).unwrap();
        assert_eq!(count(&harness.world, harness.player, ItemId(106)), 120);

        let player = harness.player;
        let resin = ItemCount { item: ItemId(106), count: 2000 - 120 };
        grant(
            &mut harness.world,
            player,
            &[resin],
            ActionReasonType::GM.into(),
        );
        let full = try_use(&mut harness, FRAGILE_RESIN, 1);
        assert_eq!(full.unwrap_err(), Retcode::RESIN_GAIN_FAILED);
        assert_eq!(count(&harness.world, harness.player, FRAGILE_RESIN), 1);
    }

    #[test]
    fn an_option_picks_its_entry_one_based_and_0_picks_the_first() {
        let ids = option_list("11435,12435,14435");
        assert_eq!(selected_id(&ids, 1), Some(11435));
        assert_eq!(selected_id(&ids, 3), Some(14435));
        assert_eq!(selected_id(&ids, 0), Some(11435));

        let chest = option_list("104112:1,104122:3");
        let picked = selected_item(&chest, 2, 4);
        let line = ItemCount { item: ItemId(104122), count: 12 };
        assert_eq!(picked, Some(line));
    }

    #[test]
    fn an_option_past_the_list_or_an_entry_of_the_wrong_form_picks_nothing() {
        assert_eq!(selected_id(&option_list("11435,12435"), 3), None);
        assert_eq!(selected_id(&option_list("11435,x"), 2), None);
        assert_eq!(selected_id(&option_list(""), 1), None);
        assert_eq!(selected_item(&option_list("104112:1"), 2, 1), None);
        assert_eq!(selected_item(&option_list("104112"), 1, 1), None);
        assert_eq!(selected_item(&option_list("104112:0"), 1, 1), None);
        assert_eq!(selected_item(&option_list("0:1"), 1, 1), None);
        assert_eq!(selected_item(&option_list("104112:1:2"), 1, 1), None);
    }

    #[test]
    fn a_selector_chest_grants_its_chosen_item_times_the_count() {
        let mut harness = holding(&[(ORE_SELECTOR, 5)]);
        pick(&mut harness, ORE_SELECTOR, 3, 1).unwrap();
        pick(&mut harness, ORE_SELECTOR, 1, 2).unwrap();

        let world = &harness.world;
        assert_eq!(count(world, harness.player, ORE), 6);
        assert_eq!(count(world, harness.player, FINE_ORE), 1);
        assert_eq!(count(world, harness.player, ORE_SELECTOR), 1);
    }

    #[test]
    fn a_selector_chest_refuses_an_option_out_of_range_or_naming_no_item_and_keeps_the_chest() {
        let mut harness = holding(&[(ORE_SELECTOR, 1)]);
        assert_eq!(
            pick(&mut harness, ORE_SELECTOR, 1, 4).unwrap_err(),
            Retcode::FAIL
        );
        assert_eq!(
            pick(&mut harness, ORE_SELECTOR, 1, 3).unwrap_err(),
            Retcode::FAIL
        );
        assert_eq!(count(&harness.world, harness.player, ORE_SELECTOR), 1);
    }

    #[test]
    fn an_item_selector_grants_one_of_its_pick_whatever_the_count() {
        let mut harness = holding(&[(ITEM_SELECTOR, 2)]);
        pick(&mut harness, ITEM_SELECTOR, 2, 2).unwrap();

        assert_eq!(count(&harness.world, harness.player, FINE_ORE), 1);
        assert_eq!(count(&harness.world, harness.player, ITEM_SELECTOR), 0);
    }

    #[test]
    fn a_reward_selector_grants_its_chosen_reward_and_refuses_one_without_a_row() {
        let mut harness = holding(&[(REWARD_SELECTOR, 2)]);
        pick(&mut harness, REWARD_SELECTOR, 1, 1).unwrap();
        assert_eq!(count(&harness.world, harness.player, ItemId(202)), 1000);

        let missing = pick(&mut harness, REWARD_SELECTOR, 1, 3);
        assert_eq!(missing.unwrap_err(), Retcode::FAIL);
        assert_eq!(count(&harness.world, harness.player, REWARD_SELECTOR), 1);
    }

    #[test]
    fn a_reward_selector_grants_once_per_request_and_a_once_reward_never_again() {
        let mut harness = holding(&[(REWARD_SELECTOR, 3)]);
        pick(&mut harness, REWARD_SELECTOR, 2, 2).unwrap();
        assert_eq!(count(&harness.world, harness.player, ORE), 1);

        pick(&mut harness, REWARD_SELECTOR, 1, 2).unwrap();
        assert_eq!(count(&harness.world, harness.player, ORE), 1);
        assert_eq!(count(&harness.world, harness.player, REWARD_SELECTOR), 0);
    }

    #[test]
    fn a_reward_selector_is_refused_at_check_time_by_the_used_item_reward_limit() {
        let mut harness = holding(&[(REWARD_SELECTOR, 1)]);
        let reason = ActionReason::limited(REASON, ItemLimitType::USE_ITEM_REWARD);
        let ore = ItemCount { item: ORE, count: 2 };
        grant(&mut harness.world, harness.player, &[ore], reason);

        let refused = pick(&mut harness, REWARD_SELECTOR, 1, 2);
        assert_eq!(refused.unwrap_err(), Retcode::ITEM_EXCEED_OUTPUT_LIMIT);
        assert_eq!(count(&harness.world, harness.player, REWARD_SELECTOR), 1);
    }

    #[test]
    fn a_used_selector_reports_the_pick_it_granted() {
        let mut harness = holding(&[(ORE_SELECTOR, 2), (ITEM_SELECTOR, 1), (REWARD_SELECTOR, 2)]);
        let mut picked = |item, count, option_idx| {
            let effects = pick(&mut harness, item, count, option_idx).unwrap();
            let picks = effects.into_iter().filter_map(|effect| match effect {
                ItemEffect::Picked { items } => Some(items),
                _ => None,
            });

            picks.flatten().collect::<Vec<_>>()
        };

        let line = |item, count| ItemCount { item, count };

        assert_eq!(picked(ORE_SELECTOR, 2, 1), [line(ORE, 4)]);
        assert_eq!(picked(ITEM_SELECTOR, 1, 2), [line(FINE_ORE, 1)]);
        assert_eq!(picked(REWARD_SELECTOR, 1, 2), [line(ORE, 1)]);
        assert!(picked(REWARD_SELECTOR, 1, 2).is_empty());
    }

    #[test]
    fn a_selectors_pick_lines_carry_their_ops_limit_and_a_missing_single_pick_fails() {
        let data = test_pack();
        let line = |item, count| ItemCount { item, count };

        assert_eq!(
            selected_items(&data, ITEM_SELECTOR, 2),
            Ok(vec![(ItemLimitType::USE_ITEM, line(FINE_ORE, 1))])
        );
        assert_eq!(selected_items(&data, ITEM_SELECTOR, 3), Err(Retcode::FAIL));
        assert_eq!(
            selected_items(&data, REWARD_SELECTOR, 2),
            Ok(vec![(ItemLimitType::USE_ITEM_REWARD, line(ORE, 1))])
        );
        assert_eq!(selected_items(&data, REWARD_SELECTOR, 3), Ok(Vec::new()));
        assert_eq!(selected_items(&data, ORE_SELECTOR, 1), Ok(Vec::new()));
    }

    #[test]
    fn a_stamina_limit_item_raises_the_limit_by_its_param_times_the_count() {
        let mut harness = holding(&[(STAMINA_LIMIT_ITEM, 3)]);
        try_use(&mut harness, STAMINA_LIMIT_ITEM, 2).unwrap();
        harness.settle();

        let limit = prop(&harness.world, harness.player, PlayerProp::MaxStamina);
        assert_eq!(limit, 14_000);
        let notify = harness
            .sent()
            .into_iter()
            .find(|packet| packet.kind() == MessageKind::PlayerPropChangeReasonNotify)
            .map(|packet| PlayerPropChangeReasonNotify::try_from(packet).unwrap())
            .unwrap();
        let shown = (notify.old_value, notify.cur_value, notify.reason);
        assert_eq!(shown, (100.0, 140.0, PropChangeReason::ITEM));
    }

    #[test]
    fn a_chest_material_rolls_its_drop_once_per_use() {
        let mut harness = holding(&[(LOOT_CHEST, 3)]);
        try_use(&mut harness, LOOT_CHEST, 3).unwrap();
        assert_eq!(count(&harness.world, harness.player, ORE), 6);
        assert_eq!(count(&harness.world, harness.player, LOOT_CHEST), 0);
    }

    #[test]
    fn an_added_item_counts_as_a_used_item_and_a_chest_roll_as_a_random_chest() {
        assert_eq!(use_limit(ItemUseOp::AddItem), ItemLimitType::USE_ITEM);
        assert_eq!(
            use_limit(ItemUseOp::OpenRandomChest),
            ItemLimitType::RANDOM_CHEST
        );
        assert_eq!(use_limit(ItemUseOp::AddCurHp), ItemLimitType::NONE);
    }

    #[test]
    fn an_unlock_item_naming_no_row_is_refused_and_kept() {
        let strays = [STRAY_RECIPE, STRAY_FORGE, STRAY_COMBINE, BLANK_FORMULA];
        let held: Vec<_> = strays.iter().map(|&item| (item, 1)).collect();
        let mut harness = holding(&held);
        let ops = [
            ItemUseOp::UnlockCookRecipe,
            ItemUseOp::UnlockForge,
            ItemUseOp::UnlockCombine,
        ];
        for op in ops {
            claim_use_op(&mut harness.world, op);
        }

        for item in strays {
            assert_eq!(try_use(&mut harness, item, 1).unwrap_err(), Retcode::FAIL);
            assert_eq!(count(&harness.world, harness.player, item), 1);
        }
    }

    #[test]
    fn a_suite_unlock_item_needs_its_suite_row() {
        let mut harness = holding(&[(SUITE_SCROLL, 1), (STRAY_SUITE_SCROLL, 1)]);
        claim_use_op(&mut harness.world, ItemUseOp::UnlockFurnitureSuite);

        let stray = try_use(&mut harness, STRAY_SUITE_SCROLL, 1);
        try_use(&mut harness, SUITE_SCROLL, 1).unwrap();

        assert_eq!(stray.unwrap_err(), Retcode::FAIL);
        assert_eq!(count(&harness.world, harness.player, STRAY_SUITE_SCROLL), 1);
        assert_eq!(count(&harness.world, harness.player, SUITE_SCROLL), 0);
    }

    #[test]
    fn an_unlock_item_naming_a_row_is_used() {
        let mut harness = holding(&[(FORGE_FORMULA, 1)]);
        claim_use_op(&mut harness.world, ItemUseOp::UnlockForge);

        try_use(&mut harness, FORGE_FORMULA, 1).unwrap();

        assert_eq!(count(&harness.world, harness.player, FORGE_FORMULA), 0);
    }

    #[test]
    fn a_claimed_op_whose_check_refuses_keeps_the_item() {
        let mut harness = holding(&[(FORGE_FORMULA, 1)]);
        let refuse: UseOpCheck = |_, _| Err(Retcode::FAIL);
        claim_checked_use_op(&mut harness.world, ItemUseOp::UnlockForge, refuse);

        let refused = try_use(&mut harness, FORGE_FORMULA, 1);

        assert_eq!(refused.unwrap_err(), Retcode::FAIL);
        assert_eq!(count(&harness.world, harness.player, FORGE_FORMULA), 1);
    }

    #[test]
    fn a_check_survives_unchecked_claims_of_its_op_on_either_side() {
        let mut harness = holding(&[(FORGE_FORMULA, 1)]);
        let refuse: UseOpCheck = |_, _| Err(Retcode::FAIL);
        claim_use_op(&mut harness.world, ItemUseOp::UnlockForge);
        claim_checked_use_op(&mut harness.world, ItemUseOp::UnlockForge, refuse);
        claim_use_op(&mut harness.world, ItemUseOp::UnlockForge);

        let refused = try_use(&mut harness, FORGE_FORMULA, 1);

        assert_eq!(refused.unwrap_err(), Retcode::FAIL);
        assert_eq!(count(&harness.world, harness.player, FORGE_FORMULA), 1);
    }

    #[test]
    fn a_combine_item_takes_exactly_its_count_and_makes_its_item() {
        let mut harness = holding(&[(ORE_PIECE, 5)]);
        let player = harness.player;

        let short = try_use(&mut harness, ORE_PIECE, 2);
        let over = try_use(&mut harness, ORE_PIECE, 4);
        try_use(&mut harness, ORE_PIECE, 3).unwrap();

        assert_eq!(short.unwrap_err(), Retcode::ITEM_COMBINE_COUNT_NOT_ENOUGH);
        assert_eq!(over.unwrap_err(), Retcode::ITEM_COMBINE_COUNT_NOT_ENOUGH);
        assert_eq!(count(&harness.world, player, ORE_PIECE), 2);
        assert_eq!(count(&harness.world, player, FINE_ORE), 1);
    }

    #[test]
    fn a_combine_whose_item_the_bag_cannot_hold_keeps_its_pieces() {
        let mut harness = holding(&[(SINGLE_PIECE, 3), (SINGLE, 1)]);

        let refused = try_use(&mut harness, SINGLE_PIECE, 3);

        assert_eq!(refused.unwrap_err(), Retcode::ITEM_EXCEED_LIMIT);
        assert_eq!(count(&harness.world, harness.player, SINGLE_PIECE), 3);
    }
}
