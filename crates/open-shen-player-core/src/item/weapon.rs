//! Weapon upgrade and promotion, official `PlayerItemComp` weapon paths.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, CalcWeaponUpgradeReturnItemsReq, CalcWeaponUpgradeReturnItemsRsp, ItemParam,
    Retcode, WeaponPromoteReq, WeaponPromoteRsp, WeaponUpgradeReq, WeaponUpgradeRsp,
};
use open_shen_resources::{
    ConstValues, ItemUseOp, MaterialRow, ProudSkillRow, ResourcePack, WeaponPromoteRow,
};
use open_shen_types::{Guid, ItemCount, ItemId, ItemLimitType, WeaponType};

use super::equipment::summary;
use super::notify::queue_change;
use super::pay::{Cost, CostToken, check_cost, check_equipment_cost, owned_equipment, pay};
use super::{ActionReason, EquipLock, Weapon, check_grant, count, grant, stack_limit};
use crate::basic::open_state::OpenStateId;
use crate::event::{PlayerEventKind, emit_player};

/// A weapon or artifact fed to another; `base_exp` is `weaponBaseExp` or `baseConvExp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoodWeapon {
    pub base_exp: u32,
    /// Every level's exp below its level, plus its current exp.
    pub total_exp: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ExpApplied {
    pub level: u32,
    pub exp: u32,
}

/// Built only by `check_upgrade`.
#[derive(Debug)]
pub struct UpgradePlan {
    weapon: Entity,
    exp: u32,
    cost: CostToken,
    returns: Vec<ItemCount>,
    /// False when the bag can't take every returned ore; official then grants what fits.
    returns_fit: bool,
}

/// Built only by `check_promote`.
#[derive(Debug)]
pub struct PromotePlan {
    weapon: Entity,
    cost: CostToken,
}

/// Official `getWeaponUpgradeExp`: `ceil(base + total * discount)` per food weapon.
pub fn food_exp(food: FoodWeapon, discount: f32) -> u32 {
    let exp = food.base_exp as f32 + food.total_exp as f32 * discount;
    // Official takes one float epsilon off before `ceil`.
    (exp - f32::EPSILON).ceil() as u32
}

/// Food weapons and `(exp, count)` ores, summed as official sums them, in `f32`.
pub fn upgrade_exp(foods: &[FoodWeapon], ores: &[(u32, u32)], discount: f32) -> u32 {
    (feed_exp(foods, ores, discount, 1.0) + f32::EPSILON) as u32
}

/// `upgrade_exp` unrounded, each food's and ore's exp first multiplied by a sale's `ratio`.
pub fn feed_exp(foods: &[FoodWeapon], ores: &[(u32, u32)], discount: f32, ratio: f32) -> f32 {
    let mut total = 0.0_f32;
    for food in foods {
        total += food_exp(*food, discount) as f32 * ratio;
    }
    for &(exp, count) in ores {
        total += count as f32 * (exp as f32 * ratio);
    }

    total
}

/// The exp past `remain`, back in unsold exp, which the returned ores are counted in.
pub fn leftover_exp(total: f32, remain: u32, ratio: f32) -> u32 {
    ((total - remain as f32).max(0.0) / ratio) as u32
}

/// The exp Mora is charged on: each food weapon's `base_exp` only, plus every ore's exp.
pub fn mora_exp(foods: &[FoodWeapon], ores: &[(u32, u32)]) -> u32 {
    let mut total = 0.0_f32;
    for food in foods {
        total += food.base_exp as f32;
    }
    for &(exp, count) in ores {
        total += count as f32 * exp as f32;
    }

    total as u32
}

/// True when the feed reaches the cap even without its largest single item.
pub fn wastes_a_food(total_exp: u32, max_total_exp: u32, gain: u32, largest_food: u32) -> bool {
    largest_food != 0
        && max_total_exp.saturating_add(largest_food) <= total_exp.saturating_add(gain)
}

/// `max(1, floor(mora_exp * rate))`, the rate by star rarity.
pub fn upgrade_mora(mora_exp: u32, rate: f32) -> u32 {
    ((rate * mora_exp as f32) as u32).max(1)
}

/// Official `Weapon::addExp`: stops at `max_level`, where the exp is zeroed.
pub fn apply_exp(
    required: &dyn Fn(u32) -> Option<u32>,
    level: u32,
    exp: u32,
    max_level: u32,
    gain: u32,
) -> ExpApplied {
    let mut applied = ExpApplied {
        level,
        exp: exp.saturating_add(gain),
    };
    while applied.level < max_level {
        let Some(need) = required(applied.level) else {
            break;
        };
        if applied.exp < need || required(applied.level + 1).is_none() {
            break;
        }

        applied.exp -= need;
        applied.level += 1;
    }
    if applied.level >= max_level {
        applied.exp = 0;
    }

    applied
}

/// Every level's exp below `level`, plus `exp`.
pub fn total_exp(required: &dyn Fn(u32) -> Option<u32>, level: u32, exp: u32) -> u32 {
    (1..level)
        .filter_map(required)
        .fold(exp, |total, need| total.saturating_add(need))
}

/// Largest ore first; exp below the smallest ore is lost.
pub fn return_ores(leftover: u32, ores: &[(ItemId, u32)]) -> Vec<ItemCount> {
    let mut ores = ores.to_vec();
    ores.sort_by_key(|(_, exp)| std::cmp::Reverse(*exp));
    let mut left = leftover;
    let mut returned = Vec::new();
    for (item, exp) in ores {
        if exp == 0 || left < exp {
            continue;
        }
        returned.push(ItemCount {
            item,
            count: left / exp,
        });
        left %= exp;
    }

    returned
}

/// Official `getActivitySaleWeaponUpgradeRatio`, installed by feature-activity; 1 without it.
#[derive(Resource, Clone, Copy)]
pub struct WeaponSaleRatio(pub fn(&World, Entity, ItemId) -> f32);

fn sale_ratio(world: &World, player: Entity, weapon: ItemId) -> f32 {
    let installed = world.get_resource::<WeaponSaleRatio>();
    installed.map_or(1.0, |ratio| (ratio.0)(world, player, weapon))
}

const MORA: ItemId = ItemId(202);
const OPEN_STATE_WEAPON_PROMOTE: OpenStateId = OpenStateId(5);
const OPEN_STATE_WEAPON_UPGRADE: OpenStateId = OpenStateId(10);
const LEVELUP_COST: &str = "CONST_VALUE_WEAPON_LEVELUP_COST";
const PROMOTE_REDUCE_MORA: &str = "PROUD_EFFECT_WEAPON_PROMOTE_REDUCE_SCOIN";
const FOOD_DISCOUNT: &str = "CONST_VALUE_FOOD_WEAPON_EXP_DISCOUNT_PARAM";
const RETURN_ORES: &str = "CONST_VALUE_UPGRADE_WEAPON_RETURN_MATERIAL_ID";
const RETURN_REASON: ActionReason = ActionReason::limited(
    ActionReasonType::UNGRADE_WEAPON_RETURN_MATERIAL,
    ItemLimitType::UPGRADE_WEAPON_RETURN_MATERIAL,
);

/// The `unlockMaxLevel` of the weapon's current promote row.
fn max_level(pack: &ResourcePack, weapon: &Weapon) -> Option<u32> {
    promote_row(pack, weapon.item_id, weapon.promote_level).map(|row| row.unlock_max_level)
}

fn promote_row(
    pack: &ResourcePack,
    item_id: ItemId,
    promote_level: u32,
) -> Option<&WeaponPromoteRow> {
    let promote_id = pack.weapon().weapons.get(item_id)?.weapon_promote_id;
    pack.weapon()
        .promotes
        .get(promote_id)
        .iter()
        .find(|row| row.promote_level == promote_level)
}

/// The weapon's `requiredExps` by level, at its star rarity.
fn level_exp(pack: &ResourcePack, rank_level: u32) -> impl Fn(u32) -> Option<u32> + '_ {
    move |level| {
        let row = pack.weapon().levels.get(level)?;
        row.required_exps
            .get(rank_level.checked_sub(1)? as usize)
            .copied()
    }
}

/// One `ITEM_USE_ADD_WEAPON_EXP` use; official also checks the type, which every 7.2 ore passes.
fn ore_exp(row: &MaterialRow) -> Option<u32> {
    let [item_use] = row.item_use.as_slice() else {
        return None;
    };
    if item_use.use_op != ItemUseOp::AddWeaponExp {
        return None;
    }
    item_use.use_param.first()?.parse().ok()
}

fn owned_weapon(world: &World, player: Entity, guid: Guid) -> Option<(Entity, Weapon)> {
    let entity = owned_equipment(world, player, guid)?;
    Some((entity, *world.get::<Weapon>(entity)?))
}

/// Official `checkWeaponUpgradeAndReturnItems`; `&mut` for the returned ores' bag check.
pub fn check_upgrade(
    world: &mut World,
    player: Entity,
    target: Guid,
    foods: &[Guid],
    items: &[ItemCount],
) -> Result<UpgradePlan, Retcode> {
    let (entity, weapon) = owned_weapon(world, player, target).ok_or(Retcode::ITEM_NOT_EXIST)?;
    if !crate::basic::is_open(world, player, OPEN_STATE_WEAPON_UPGRADE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .weapon()
        .weapons
        .get(weapon.item_id)
        .ok_or(Retcode::FAIL)?;
    let max = max_level(&data, &weapon).ok_or(Retcode::FAIL)?;
    if weapon.level >= max || (foods.is_empty() && items.is_empty()) {
        return Err(Retcode::FAIL);
    }

    let reason = ActionReasonType::WEAPON_UPGRADE;
    let food_weapons = food_weapons(world, player, target, foods, &data)?;
    let food_cost = check_equipment_cost(world, player, foods, reason)?;
    let mut ores = Vec::with_capacity(items.len());
    for item in items {
        let exp = data.item().materials.get(item.item).and_then(ore_exp);
        let Some(exp) = exp.filter(|_| item.count > 0) else {
            return Err(Retcode::FAIL);
        };
        ores.push((exp, item.count));
    }
    let items_cost = check_cost(world, player, &Cost(items.to_vec()), reason)?;

    let consts = &data.item().const_values;
    let discount = const_f32(consts, FOOD_DISCOUNT, 0).ok_or(Retcode::FAIL)?;
    let rate = const_f32(
        consts,
        LEVELUP_COST,
        row.rank_level.saturating_sub(1) as usize,
    )
    .ok_or(Retcode::FAIL)?;
    let required = level_exp(&data, row.rank_level);
    let ratio = sale_ratio(world, player, weapon.item_id);
    let total = feed_exp(&food_weapons, &ores, discount, ratio);
    let gain = (total + f32::EPSILON) as u32;
    let largest = food_weapons
        .iter()
        .map(|food| food_exp(*food, discount) as f32 * ratio)
        .chain(ores.iter().map(|(exp, _)| *exp as f32 * ratio))
        .map(|exp| exp as u32)
        .max()
        .unwrap_or(0);
    let held = total_exp(&required, weapon.level, weapon.exp);
    let cap = total_exp(&required, max, 0);
    if wastes_a_food(held, cap, gain, largest) {
        return Err(Retcode::FAIL);
    }

    let remain = cap.saturating_sub(held);
    let mora = upgrade_mora(mora_exp(&food_weapons, &ores), rate);
    let mora_cost = Cost(vec![ItemCount {
        item: MORA,
        count: mora,
    }]);
    let mora_cost = check_cost(world, player, &mora_cost, reason)?;
    let leftover = leftover_exp(total, remain, ratio);
    let returns = return_ores(leftover, &return_ore_exps(&data));
    let returns_fit = check_returns(world, player, &returns)?;

    Ok(UpgradePlan {
        weapon: entity,
        exp: gain.min(remain),
        cost: food_cost.and(items_cost).and(mora_cost),
        returns,
        returns_fit,
    })
}

/// Official `checkGrantWeaponUpgradeReturnItems`: a full bag is no refusal and shows nothing.
fn check_returns(
    world: &mut World,
    player: Entity,
    returns: &[ItemCount],
) -> Result<bool, Retcode> {
    let reason = ActionReason {
        is_show_check_add_item_exceed_limit_notify: false,
        ..RETURN_REASON
    };
    match check_grant(world, player, returns, reason) {
        Ok(()) => Ok(true),
        Err(Retcode::ITEM_EXCEED_LIMIT) => Ok(false),
        Err(retcode) => Err(retcode),
    }
}

/// Official's food loop: the target, a repeat, a stranger's or an unfeedable weapon is `FAIL`.
fn food_weapons(
    world: &World,
    player: Entity,
    target: Guid,
    foods: &[Guid],
    data: &ResourcePack,
) -> Result<Vec<FoodWeapon>, Retcode> {
    let mut seen = BTreeSet::new();
    let mut food_weapons = Vec::with_capacity(foods.len());
    for &guid in foods {
        if guid == target || !seen.insert(guid) {
            return Err(Retcode::FAIL);
        }
        let (entity, food) = owned_weapon(world, player, guid).ok_or(Retcode::FAIL)?;
        let row = data
            .weapon()
            .weapons
            .get(food.item_id)
            .ok_or(Retcode::FAIL)?;
        if row.enhance_rule != 0 {
            return Err(Retcode::FAIL);
        }
        if world.get::<EquipLock>(entity) == Some(&EquipLock::Locked) {
            return Err(Retcode::EQUIP_IS_LOCKED);
        }
        let required = level_exp(data, row.rank_level);
        food_weapons.push(FoodWeapon {
            base_exp: row.weapon_base_exp,
            total_exp: total_exp(&required, food.level, food.exp),
        });
    }

    Ok(food_weapons)
}

pub(super) fn const_f32(consts: &ConstValues, name: &str, slot: usize) -> Option<f32> {
    consts.get(name)?.get(slot)?.parse().ok()
}

/// The return ores with their exp, from the const value's ids and their material rows.
fn return_ore_exps(data: &ResourcePack) -> Vec<(ItemId, u32)> {
    let ids = data
        .item()
        .const_values
        .get(RETURN_ORES)
        .unwrap_or_default();
    ids.iter()
        .filter_map(|id| id.parse().ok().map(ItemId))
        .filter_map(|id| Some((id, ore_exp(data.item().materials.get(id)?)?)))
        .collect()
}

/// Pays, levels the weapon and grants the returned ores that fit; answers them with the levels.
pub fn upgrade(world: &mut World, plan: UpgradePlan) -> (u32, u32, Vec<ItemCount>) {
    let UpgradePlan {
        weapon: entity,
        exp,
        cost,
        returns,
        ..
    } = plan;
    let Some(before) = world.get::<Weapon>(entity).copied() else {
        return (0, 0, Vec::new());
    };
    let player = cost.player();
    pay(world, cost);

    let data = world.resource::<GameData>().0.clone();
    let rank_level = data
        .weapon()
        .weapons
        .get(before.item_id)
        .map_or(0, |row| row.rank_level);
    let max = max_level(&data, &before).unwrap_or(before.level);
    let applied = apply_exp(
        &level_exp(&data, rank_level),
        before.level,
        before.exp,
        max,
        exp,
    );
    let after = Weapon {
        level: applied.level,
        exp: applied.exp,
        ..before
    };
    changed(world, player, entity, after);

    let returns = clip_to_stack_room(world, player, &returns);
    if !returns.is_empty() {
        grant(world, player, &returns, RETURN_REASON);
    }
    if let Some(guid) = world.get::<ObjectGuid>(entity).map(|guid| guid.0) {
        let kind = PlayerEventKind::WeaponUpgraded {
            guid,
            old_level: before.level,
            new_level: after.level,
        };
        emit_player(world, player, kind);
    }

    (before.level, after.level, returns)
}

/// Official `addMaterialBatchWithStackLimit`: each line cut to its stack room, full ones dropped.
fn clip_to_stack_room(world: &World, player: Entity, items: &[ItemCount]) -> Vec<ItemCount> {
    let data = world.resource::<GameData>().0.clone();
    let mut clipped = Vec::with_capacity(items.len());
    for item in items {
        let room = stack_limit(&data, item.item).saturating_sub(count(world, player, item.item));
        if room > 0 {
            clipped.push(ItemCount {
                item: item.item,
                count: item.count.min(room),
            });
        }
    }

    clipped
}

/// Writes the weapon and its summary, queues its store change, refreshes its wearer.
pub(super) fn changed(world: &mut World, player: Entity, entity: Entity, weapon: Weapon) {
    let data = world.resource::<GameData>().0.clone();
    let mut target = world.entity_mut(entity);
    target.insert(weapon);
    if let Some(row) = data.weapon().weapons.get(weapon.item_id) {
        target.insert(summary(row, &weapon));
    }
    queue_change(world, player, entity);

    if let Some(avatar) = world.get::<EquippedBy>(entity).map(|by| by.0) {
        crate::avatar::props::rebuild_equip(world, avatar);
        crate::avatar::write_scene_info(world, avatar);
    }
}

/// Official `modifyWeaponPromoteCostScoinCostByTalent`'s cut: the best passive's ratio of `mora`.
pub fn reduced_promote_mora<'a>(
    mora: u32,
    weapon_type: WeaponType,
    skills: impl IntoIterator<Item = &'a ProudSkillRow>,
) -> u32 {
    let best = skills
        .into_iter()
        .filter_map(|row| promote_reduce_ratio(row, weapon_type))
        .reduce(f32::max);
    let Some(ratio) = best else {
        return mora;
    };
    let cut = (ratio.clamp(0.0, 1.0) * mora as f32) as u32;
    mora - cut.min(mora)
}

/// The row's ratio when it is a promote Mora passive naming `weapon_type`; params `"1,13"`, `"0.5"`.
fn promote_reduce_ratio(row: &ProudSkillRow, weapon_type: WeaponType) -> Option<f32> {
    if row.life_effect_type != PROMOTE_REDUCE_MORA {
        return None;
    }
    let [types, ratio, ..] = &row.life_effect_params[..] else {
        return None;
    };
    let types: Vec<u32> = types
        .split(',')
        .map(|code| code.trim().parse().ok())
        .collect::<Option<_>>()?;
    let ratio = ratio.trim().parse().ok()?;

    types.contains(&weapon_type.code()).then_some(ratio)
}

/// The passives of every formal avatar the player owns, as official's life effect avatar map.
fn promote_mora(world: &World, player: Entity, weapon_type: WeaponType, mora: u32) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let skills: Vec<u32> = crate::avatar::avatars(world, player)
        .into_iter()
        .flat_map(|avatar| crate::avatar::inherent_proud(world, avatar))
        .collect();
    let rows = skills
        .iter()
        .filter_map(|skill| tables.proud_skills.get(*skill));

    reduced_promote_mora(mora, weapon_type, rows)
}

/// Official `checkWeaponPromote`.
pub fn check_promote(world: &World, player: Entity, target: Guid) -> Result<PromotePlan, Retcode> {
    let (entity, weapon) = owned_weapon(world, player, target).ok_or(Retcode::ITEM_NOT_EXIST)?;
    if !crate::basic::is_open(world, player, OPEN_STATE_WEAPON_PROMOTE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    let data = world.resource::<GameData>().0.clone();
    let current = promote_row(&data, weapon.item_id, weapon.promote_level).ok_or(Retcode::FAIL)?;
    if weapon.level < current.unlock_max_level {
        return Err(Retcode::FAIL);
    }
    let next = promote_row(&data, weapon.item_id, weapon.promote_level + 1).ok_or(Retcode::FAIL)?;
    if crate::basic::level(world, player) < next.required_player_level {
        return Err(Retcode::PLAYER_LEVEL_LESS_THAN);
    }

    let weapon_type = data
        .weapon()
        .weapons
        .get(weapon.item_id)
        .map_or(WeaponType::None, |row| row.weapon_type);
    let mora = promote_mora(world, player, weapon_type, next.coin_cost);
    let mut cost = Cost(next.cost_items.clone());
    if mora > 0 {
        cost.0.push(ItemCount {
            item: MORA,
            count: mora,
        });
    }
    let cost = check_cost(world, player, &cost, ActionReasonType::WEAPON_PROMOTE)?;

    Ok(PromotePlan {
        weapon: entity,
        cost,
    })
}

/// Pays and raises the promote level; answers the old and new promote level.
pub fn promote(world: &mut World, plan: PromotePlan) -> (u32, u32) {
    let PromotePlan {
        weapon: entity,
        cost,
    } = plan;
    let Some(before) = world.get::<Weapon>(entity).copied() else {
        return (0, 0);
    };
    let player = cost.player();
    pay(world, cost);

    let after = Weapon {
        promote_level: before.promote_level + 1,
        ..before
    };
    changed(world, player, entity, after);
    if let Some(guid) = world.get::<ObjectGuid>(entity).map(|guid| guid.0) {
        let kind = PlayerEventKind::WeaponPromoted {
            guid,
            promote_level: after.promote_level,
        };
        emit_player(world, player, kind);
    }

    (before.promote_level, after.promote_level)
}

fn item_params(items: &[ItemCount]) -> Vec<ItemParam> {
    items
        .iter()
        .map(|item| ItemParam {
            item_id: item.item.0,
            count: item.count,
            ..Default::default()
        })
        .collect()
}

fn item_counts(params: &[ItemParam]) -> Vec<ItemCount> {
    params
        .iter()
        .map(|param| ItemCount {
            item: ItemId(param.item_id),
            count: param.count,
        })
        .collect()
}

fn food_guids(guids: &[u64]) -> Vec<Guid> {
    guids.iter().copied().map(Guid).collect()
}

pub fn on_weapon_upgrade(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WeaponUpgradeReq,
) -> WeaponUpgradeRsp {
    let foods = food_guids(&req.food_weapon_guid_list);
    let items = item_counts(&req.item_param_list);
    let target = Guid(req.target_weapon_guid);
    let mut rsp = WeaponUpgradeRsp {
        target_weapon_guid: req.target_weapon_guid,
        ..Default::default()
    };
    match check_upgrade(world, ctx.player, target, &foods, &items) {
        Ok(plan) => {
            let (old_level, cur_level, returned) = upgrade(world, plan);
            rsp.old_level = old_level;
            rsp.cur_level = cur_level;
            rsp.item_param_list = item_params(&returned);
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

pub fn on_calc_return_items(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CalcWeaponUpgradeReturnItemsReq,
) -> CalcWeaponUpgradeReturnItemsRsp {
    let foods = food_guids(&req.food_weapon_guid_list);
    let items = item_counts(&req.item_param_list);
    let target = Guid(req.target_weapon_guid);
    let mut rsp = CalcWeaponUpgradeReturnItemsRsp {
        target_weapon_guid: req.target_weapon_guid,
        ..Default::default()
    };
    match check_upgrade(world, ctx.player, target, &foods, &items) {
        Ok(plan) => {
            rsp.item_param_list = item_params(&plan.returns);
            if !plan.returns_fit {
                rsp.retcode = Retcode::ITEM_EXCEED_LIMIT.0;
            }
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

pub fn on_weapon_promote(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WeaponPromoteReq,
) -> WeaponPromoteRsp {
    let mut rsp = WeaponPromoteRsp {
        target_weapon_guid: req.target_weapon_guid,
        ..Default::default()
    };
    match check_promote(world, ctx.player, Guid(req.target_weapon_guid)) {
        Ok(plan) => {
            let (old, cur) = promote(world, plan);
            rsp.old_promote_level = old;
            rsp.cur_promote_level = cur;
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{CheckAddItemExceedLimitNotify, StoreItemChangeNotify};

    use super::*;
    use crate::avatar::{AvatarDepots, ProudSkillId};
    use crate::basic::props::{PlayerProp, set_prop};
    use crate::basic::testing::{
        AQUILA_FAVONIA, DULL_BLADE, FINE_ORE, HALF_PROMOTE_MORA, Harness, MYSTIC_ORE, ORE,
        OTHER_AVATAR, PROMOTE_ORE, UNFEEDABLE_SWORD, WEAPON_EXP_5_STAR_7_2,
    };
    use crate::item::{EquipInit, EquipLock, Weapon, count, grant, grant_equipment};

    const MORA: ItemId = ItemId(202);
    const RETURN_ORES: [(ItemId, u32); 3] = [(MYSTIC_ORE, 10000), (FINE_ORE, 2000), (ORE, 400)];

    fn required(level: u32) -> Option<u32> {
        WEAPON_EXP_5_STAR_7_2.get(level as usize - 1).copied()
    }

    fn line(item: ItemId, count: u32) -> ItemCount {
        ItemCount { item, count }
    }

    fn with_weapon(items: &[(ItemId, u32)]) -> (Harness, Entity, Guid) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let items: Vec<_> = items
            .iter()
            .map(|(item, count)| line(*item, *count))
            .collect();
        grant(
            &mut harness.world,
            player,
            &items,
            ActionReasonType::GM.into(),
        );
        let report = grant_equipment(
            &mut harness.world,
            player,
            AQUILA_FAVONIA,
            EquipInit::NEW_WEAPON,
        );
        let guid = report.obtained[0].guid.unwrap();
        let weapon = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness.settle();
        harness.sent();
        (harness, weapon, guid)
    }

    fn food(harness: &mut Harness, item: ItemId) -> Guid {
        let player = harness.player;
        let report = grant_equipment(&mut harness.world, player, item, EquipInit::NEW_WEAPON);
        harness.settle();
        harness.sent();
        report.obtained[0].guid.unwrap()
    }

    fn weapon(harness: &Harness, entity: Entity) -> Weapon {
        *harness.world.get::<Weapon>(entity).unwrap()
    }

    #[test]
    fn one_mystic_ore_takes_a_five_star_weapon_from_level_1_to_7_with_50_exp() {
        let applied = apply_exp(&required, 1, 0, 20, 10000);
        assert_eq!(applied, ExpApplied { level: 7, exp: 50 });
    }

    #[test]
    fn three_mystic_ores_take_a_five_star_weapon_to_level_11_with_1675_exp() {
        let applied = apply_exp(&required, 1, 0, 20, 30000);
        assert_eq!(
            applied,
            ExpApplied {
                level: 11,
                exp: 1675
            }
        );
    }

    #[test]
    fn exp_stops_at_the_promote_cap_and_is_zeroed_there() {
        let applied = apply_exp(&required, 19, 100, 20, 20000);
        assert_eq!(applied, ExpApplied { level: 20, exp: 0 });
    }

    #[test]
    fn food_weapon_exp_is_base_plus_four_fifths_of_its_total_rounded_up() {
        let fed = FoodWeapon {
            base_exp: 600,
            total_exp: 1001,
        };
        assert_eq!(food_exp(fed, 0.8), 1401);
        let fresh = FoodWeapon {
            base_exp: 50,
            total_exp: 0,
        };
        assert_eq!(
            upgrade_exp(&[fed, fresh], &[(400, 3)], 0.8),
            1401 + 50 + 1200
        );
    }

    #[test]
    fn upgrade_mora_is_one_tenth_of_base_and_ore_exp_and_at_least_one() {
        let fed = FoodWeapon {
            base_exp: 600,
            total_exp: 5000,
        };
        assert_eq!(mora_exp(&[fed], &[(10000, 2)]), 20600);
        assert_eq!(upgrade_mora(20600, 0.1), 2060);
        assert_eq!(upgrade_mora(5, 0.1), 1);
    }

    #[test]
    fn a_feed_that_wastes_a_whole_food_is_refused() {
        let cap = total_exp(&required, 20, 0);
        assert!(wastes_a_food(0, cap, cap + 10000, 10000));
        assert!(!wastes_a_food(0, cap, cap + 9999, 10000));
        assert!(!wastes_a_food(0, cap, cap + 10000, 0));
    }

    #[test]
    fn leftover_exp_returns_the_largest_ores_first() {
        let returned = return_ores(12_799, &RETURN_ORES);
        assert_eq!(
            returned,
            [line(MYSTIC_ORE, 1), line(FINE_ORE, 1), line(ORE, 1)]
        );
        assert!(return_ores(399, &RETURN_ORES).is_empty());
    }

    #[test]
    fn upgrading_with_a_mystic_ore_shows_level_7_and_costs_1000_mora() {
        let (mut harness, entity, guid) = with_weapon(&[(MYSTIC_ORE, 1), (MORA, 1500)]);
        let player = harness.player;
        let plan = check_upgrade(
            &mut harness.world,
            player,
            guid,
            &[],
            &[line(MYSTIC_ORE, 1)],
        );
        let (old, new, returned) = upgrade(&mut harness.world, plan.unwrap());
        harness.settle();

        assert_eq!((old, new), (1, 7));
        assert!(returned.is_empty());
        assert_eq!(
            (weapon(&harness, entity).level, weapon(&harness, entity).exp),
            (7, 50)
        );
        assert_eq!(count(&harness.world, player, MORA), 500);
        assert_eq!(count(&harness.world, player, MYSTIC_ORE), 0);
        let summary = harness.world.get::<EquipSummary>(entity).unwrap();
        assert_eq!(summary.level, 7);
        let sent = harness.sent();
        let change = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::StoreItemChangeNotify)
            .unwrap();
        let change = StoreItemChangeNotify::try_from(change.clone()).unwrap();
        assert!(change.item_list.iter().any(|item| item.guid == guid.0));
    }

    #[test]
    fn a_sale_multiplies_each_food_and_ore_before_the_sum_and_keeps_the_fraction() {
        let fresh = FoodWeapon {
            base_exp: 50,
            total_exp: 0,
        };
        let tiny = FoodWeapon {
            base_exp: 1,
            total_exp: 0,
        };

        assert_eq!(feed_exp(&[fresh], &[(400, 3)], 0.8, 1.5), 75.0 + 1800.0);
        assert_eq!(feed_exp(&[tiny], &[], 0.8, 1.5), 1.5);
        assert_eq!(feed_exp(&[fresh], &[(400, 3)], 0.8, 1.0), 1250.0);
    }

    #[test]
    fn the_leftover_under_a_sale_is_counted_back_in_unsold_exp() {
        assert_eq!(leftover_exp(15_000.0, 3_000, 1.5), 8_000);
        assert_eq!(leftover_exp(2_000.0, 3_000, 1.5), 0);
        assert_eq!(leftover_exp(12_799.0, 0, 1.0), 12_799);
    }

    #[test]
    fn a_registered_sale_levels_the_weapon_further_at_the_same_mora() {
        let (mut harness, entity, guid) = with_weapon(&[(MYSTIC_ORE, 1), (MORA, 1500)]);
        let player = harness.player;
        let sale = WeaponSaleRatio(
            |_, _, weapon| {
                if weapon == AQUILA_FAVONIA { 1.5 } else { 1.0 }
            },
        );
        harness.world.insert_resource(sale);

        let ores = [line(MYSTIC_ORE, 1)];
        let plan = check_upgrade(&mut harness.world, player, guid, &[], &ores);
        upgrade(&mut harness.world, plan.unwrap());

        let expected = apply_exp(&required, 1, 0, 20, 15_000);
        let upgraded = weapon(&harness, entity);
        assert_eq!(
            (upgraded.level, upgraded.exp),
            (expected.level, expected.exp)
        );
        assert_eq!(count(&harness.world, player, MORA), 500);
    }

    #[test]
    fn exp_past_the_promote_cap_is_returned_as_ores_and_still_charged() {
        let (mut harness, entity, guid) = with_weapon(&[(MYSTIC_ORE, 13), (MORA, 15000)]);
        let player = harness.player;
        let cap = total_exp(&required, 20, 0);
        assert_eq!(cap, 121_550);
        let plan = check_upgrade(
            &mut harness.world,
            player,
            guid,
            &[],
            &[line(MYSTIC_ORE, 13)],
        );
        let (_, new, returned) = upgrade(&mut harness.world, plan.unwrap());

        assert_eq!(new, 20);
        assert_eq!(weapon(&harness, entity).exp, 0);
        assert_eq!(returned, [line(FINE_ORE, 4), line(ORE, 1)]);
        assert_eq!(count(&harness.world, player, MORA), 2000);
        assert_eq!(count(&harness.world, player, MYSTIC_ORE), 0);
        assert_eq!(count(&harness.world, player, FINE_ORE), 4);
        assert_eq!(count(&harness.world, player, ORE), 1);
    }

    #[test]
    fn a_feed_reaching_the_cap_without_its_largest_ore_is_refused() {
        let (mut harness, _, guid) = with_weapon(&[(MYSTIC_ORE, 14), (MORA, 20000)]);
        let ores = [line(MYSTIC_ORE, 14)];
        let player = harness.player;
        let refused = check_upgrade(&mut harness.world, player, guid, &[], &ores);
        assert_eq!(refused.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn a_food_weapon_is_eaten_and_the_target_itself_is_refused() {
        let (mut harness, entity, guid) = with_weapon(&[(MORA, 1000)]);
        let player = harness.player;
        let blade = food(&mut harness, DULL_BLADE);
        let itself = check_upgrade(&mut harness.world, player, guid, &[guid], &[]);
        assert_eq!(itself.unwrap_err(), Retcode::FAIL);
        let twice = check_upgrade(&mut harness.world, player, guid, &[blade, blade], &[]);
        assert_eq!(twice.unwrap_err(), Retcode::FAIL);

        let plan = check_upgrade(&mut harness.world, player, guid, &[blade], &[]).unwrap();
        upgrade(&mut harness.world, plan);
        assert!(harness.world.resource::<GuidIndex>().get(blade).is_none());
        let fed = weapon(&harness, entity);
        assert_eq!((fed.level, fed.exp), (2, 0));
        assert_eq!(count(&harness.world, player, MORA), 940);
    }

    #[test]
    fn a_locked_food_weapon_cannot_feed() {
        let (mut harness, _, guid) = with_weapon(&[(MORA, 1000)]);
        let blade = food(&mut harness, DULL_BLADE);
        let sword = food(&mut harness, UNFEEDABLE_SWORD);
        let blade_entity = harness.world.resource::<GuidIndex>().get(blade).unwrap();
        harness
            .world
            .entity_mut(blade_entity)
            .insert(EquipLock::Locked);
        let player = harness.player;

        let locked = check_upgrade(&mut harness.world, player, guid, &[blade], &[]);
        assert_eq!(locked.unwrap_err(), Retcode::EQUIP_IS_LOCKED);
        let first = check_upgrade(&mut harness.world, player, guid, &[blade, sword], &[]);
        assert_eq!(first.unwrap_err(), Retcode::EQUIP_IS_LOCKED);
        let second = check_upgrade(&mut harness.world, player, guid, &[sword, blade], &[]);
        assert_eq!(second.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn an_empty_feed_or_a_non_ore_material_is_refused() {
        let (mut harness, _, guid) = with_weapon(&[(MORA, 1000), (PROMOTE_ORE, 1)]);
        let player = harness.player;
        let empty = check_upgrade(&mut harness.world, player, guid, &[], &[]);
        assert_eq!(empty.unwrap_err(), Retcode::FAIL);
        let not_ore = check_upgrade(
            &mut harness.world,
            player,
            guid,
            &[],
            &[line(PROMOTE_ORE, 1)],
        );
        assert_eq!(not_ore.unwrap_err(), Retcode::FAIL);
        let short = check_upgrade(&mut harness.world, player, guid, &[], &[line(ORE, 1)]);
        assert_eq!(short.unwrap_err(), Retcode::ITEM_COUNT_NOT_ENOUGH);
    }

    #[test]
    fn promotion_needs_the_level_at_the_current_cap() {
        let (mut harness, entity, guid) = with_weapon(&[(PROMOTE_ORE, 5), (MORA, 10000)]);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);
        let low = check_promote(&harness.world, player, guid);
        assert_eq!(low.unwrap_err(), Retcode::FAIL);

        let mut at_cap = weapon(&harness, entity);
        at_cap.level = 20;
        harness.world.entity_mut(entity).insert(at_cap);
        let plan = check_promote(&harness.world, player, guid).unwrap();
        assert_eq!(promote(&mut harness.world, plan), (0, 1));
        assert_eq!(weapon(&harness, entity).promote_level, 1);
        assert_eq!(count(&harness.world, player, PROMOTE_ORE), 0);
        assert_eq!(count(&harness.world, player, MORA), 0);
        let summary = harness.world.get::<EquipSummary>(entity).unwrap();
        assert_eq!(summary.promote_level, 1);

        let mut at_top_cap = weapon(&harness, entity);
        at_top_cap.level = 40;
        harness.world.entity_mut(entity).insert(at_top_cap);
        let top = check_promote(&harness.world, player, guid);
        assert_eq!(top.unwrap_err(), Retcode::FAIL);
    }

    fn exceed_notifies(harness: &mut Harness) -> usize {
        harness
            .sent()
            .iter()
            .filter(|packet| packet.kind() == MessageKind::CheckAddItemExceedLimitNotify)
            .filter(|packet| CheckAddItemExceedLimitNotify::try_from((*packet).clone()).is_ok())
            .count()
    }

    #[test]
    fn a_full_ore_stack_still_upgrades_and_only_what_fits_returns() {
        let items = [(MYSTIC_ORE, 26), (FINE_ORE, 99_999), (MORA, 30000)];
        let (mut harness, entity, guid) = with_weapon(&items);
        let ctx = harness.ctx();
        let req = CalcWeaponUpgradeReturnItemsReq {
            target_weapon_guid: guid.0,
            item_param_list: item_params(&[line(MYSTIC_ORE, 13)]),
            ..Default::default()
        };
        let preview = on_calc_return_items(&mut harness.world, &ctx, req);
        assert_eq!(preview.retcode, Retcode::ITEM_EXCEED_LIMIT.0);
        assert_eq!(
            item_counts(&preview.item_param_list),
            [line(FINE_ORE, 4), line(ORE, 1)]
        );
        harness.settle();
        assert_eq!(exceed_notifies(&mut harness), 0);

        let req = WeaponUpgradeReq {
            target_weapon_guid: guid.0,
            item_param_list: item_params(&[line(MYSTIC_ORE, 13)]),
            ..Default::default()
        };
        let rsp = on_weapon_upgrade(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, 0);
        assert_eq!((rsp.old_level, rsp.cur_level), (1, 20));
        assert_eq!(item_counts(&rsp.item_param_list), [line(ORE, 1)]);
        assert_eq!(weapon(&harness, entity).level, 20);
        assert_eq!(count(&harness.world, harness.player, FINE_ORE), 99_999);
        assert_eq!(count(&harness.world, harness.player, ORE), 1);
        assert_eq!(exceed_notifies(&mut harness), 0);
    }

    #[test]
    fn a_stranger_s_target_is_item_not_exist_and_a_stranger_s_food_is_fail() {
        let (mut harness, _, guid) = with_weapon(&[(MORA, 1000)]);
        let player = harness.player;
        let nobody = Guid(guid.0 + 1000);
        let upgrade = check_upgrade(&mut harness.world, player, nobody, &[], &[line(ORE, 1)]);
        assert_eq!(upgrade.unwrap_err(), Retcode::ITEM_NOT_EXIST);
        let promote = check_promote(&harness.world, player, nobody);
        assert_eq!(promote.unwrap_err(), Retcode::ITEM_NOT_EXIST);
        let food = check_upgrade(&mut harness.world, player, guid, &[nobody], &[]);
        assert_eq!(food.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn a_weapon_with_an_enhance_rule_cannot_feed() {
        let (mut harness, _, guid) = with_weapon(&[(MORA, 1000)]);
        let sword = food(&mut harness, UNFEEDABLE_SWORD);
        let refused = check_upgrade(&mut harness.world, harness.player, guid, &[sword], &[]);
        assert_eq!(refused.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn promotion_needs_the_player_level_of_the_next_row() {
        let (mut harness, entity, guid) = with_weapon(&[(PROMOTE_ORE, 5), (MORA, 10000)]);
        let mut at_cap = weapon(&harness, entity);
        at_cap.level = 20;
        harness.world.entity_mut(entity).insert(at_cap);
        let refused = check_promote(&harness.world, harness.player, guid);
        assert_eq!(refused.unwrap_err(), Retcode::PLAYER_LEVEL_LESS_THAN);
    }

    #[test]
    fn check_promote_halves_a_sword_s_mora_for_a_passive_of_an_owned_avatar() {
        let (mut harness, entity, guid) = with_weapon(&[(PROMOTE_ORE, 5), (MORA, 10000)]);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);
        let mut at_cap = weapon(&harness, entity);
        at_cap.level = 20;
        harness.world.entity_mut(entity).insert(at_cap);

        crate::avatar::obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            ActionReasonType::ADD_AVATAR,
            crate::avatar::AddNotify::Skip,
        );
        let avatar = crate::avatar::by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let mut depots = harness.world.get_mut::<AvatarDepots>(avatar).unwrap();
        let current = depots.current;
        let state = depots.depots.get_mut(&current).unwrap();
        state.inherent_proud.insert(ProudSkillId(HALF_PROMOTE_MORA));

        let plan = check_promote(&harness.world, player, guid).unwrap();
        promote(&mut harness.world, plan);

        assert_eq!(count(&harness.world, player, MORA), 5000);
    }

    fn promote_reduce(params: [&str; 2]) -> ProudSkillRow {
        ProudSkillRow {
            life_effect_type: PROMOTE_REDUCE_MORA.to_owned(),
            life_effect_params: params.iter().map(|param| (*param).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_sword_and_polearm_passive_halves_a_sword_s_promote_mora_only() {
        let raiden = promote_reduce(["1,13", "0.5"]);
        let sword = reduced_promote_mora(20_000, WeaponType::SwordOneHand, [&raiden]);
        let bow = reduced_promote_mora(20_000, WeaponType::Bow, [&raiden]);
        assert_eq!((sword, bow), (10_000, 20_000));
    }

    #[test]
    fn the_best_passive_ratio_wins_and_other_effects_or_malformed_rows_cut_nothing() {
        let half = promote_reduce(["13", "0.5"]);
        let most = promote_reduce(["13", "0.75"]);
        let malformed = promote_reduce(["13", ""]);
        let other = ProudSkillRow {
            life_effect_type: "PROUD_EFFECT_FORGE_REDUCE_TIME".to_owned(),
            life_effect_params: vec!["13".to_owned(), "0.9".to_owned()],
            ..Default::default()
        };
        let best = reduced_promote_mora(1_001, WeaponType::Pole, [&half, &most]);
        let none = reduced_promote_mora(1_001, WeaponType::Pole, [&malformed, &other]);
        assert_eq!((best, none), (251, 1_001));
    }

    #[test]
    fn a_ratio_past_one_clamps_to_a_free_promotion() {
        let whole = promote_reduce(["12", "1.5"]);
        assert_eq!(reduced_promote_mora(5_000, WeaponType::Bow, [&whole]), 0);
    }
}
