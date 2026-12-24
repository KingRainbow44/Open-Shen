//! Artifact upgrade.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, ReliquaryUpgradeReq, ReliquaryUpgradeRsp, Retcode};
use open_shen_resources::{ItemUseOp, MaterialRow, ReliquaryPowerupRow, ResourcePack};
use open_shen_types::{FightProp, Guid, ItemCount, ItemId};

use super::{ChosenRolls, add_rolls, affix_depot, pick};
use crate::basic::open_state::OpenStateId;
use crate::event::{PlayerEventKind, emit_player};
use crate::item::Reliquary;
use crate::item::equipment::{chosen_props, relic_summary};
use crate::item::notify::queue_change;
use crate::item::pay::{Cost, CostToken, check_cost, check_equipment_cost, owned_equipment, pay};
use crate::item::weapon::{
    FoodWeapon, const_f32, food_exp, mora_exp, total_exp, upgrade_exp, upgrade_mora, wastes_a_food,
};

#[derive(Debug, PartialEq, Eq)]
pub struct RelicExp {
    pub level: u32,
    pub exp: u32,
    /// How many `addPropLevels` entries the levels crossed, one sub stat roll each.
    pub append_rolls: u32,
}

/// Built only by `check_upgrade`.
#[derive(Debug)]
pub struct UpgradePlan {
    relic: Entity,
    exp: u32,
    cost: CostToken,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Upgraded {
    pub old_level: u32,
    pub cur_level: u32,
    pub power_up_rate: u32,
    pub old_append_props: Vec<u32>,
    pub cur_append_props: Vec<u32>,
}

/// Stops at `max_level`, where the exp is zeroed.
pub fn apply_exp(
    required: &dyn Fn(u32) -> Option<u32>,
    add_prop_levels: &[u32],
    level: u32,
    exp: u32,
    max_level: u32,
    gain: u32,
) -> RelicExp {
    let mut applied = RelicExp {
        level,
        exp: exp.saturating_add(gain),
        append_rolls: 0,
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
        if add_prop_levels.contains(&applied.level) {
            applied.append_rolls += 1;
        }
    }

    if applied.level >= max_level {
        applied.exp = 0;
    }

    applied
}

/// A weighted multiple, 1 when no row carries a weight.
pub fn roll_power_up(rows: &[ReliquaryPowerupRow], below: &mut dyn FnMut(u32) -> u32) -> u32 {
    let rows: Vec<_> = rows.iter().collect();
    pick(&rows, |row| row.weight, below).map_or(1, |row| row.powerup_multiple)
}

const MORA: ItemId = ItemId(202);
const OPEN_STATE_RELIQUARY_UPGRADE: OpenStateId = OpenStateId(11);
const LEVELUP_COST: &str = "CONST_VALUE_RELIQUARY_LEVELUP_COST";
const FOOD_DISCOUNT: &str = "CONST_VALUE_FOOD_RELIQUARY_EXP_DISCOUNT_PARAM";

/// The exp of one artifact exp material: its only use, `ITEM_USE_ADD_RELIQUARY_EXP`.
pub(super) fn material_exp(row: &MaterialRow) -> Option<u32> {
    let [item_use] = row.item_use.as_slice() else {
        return None;
    };

    if item_use.use_op != ItemUseOp::AddReliquaryExp {
        return None;
    }

    item_use.use_param.first()?.parse().ok()
}

/// The `exp` of each level row at the artifact's rarity.
fn level_exp(pack: &ResourcePack, rank_level: u32) -> impl Fn(u32) -> Option<u32> + '_ {
    move |level| {
        let row = pack.item().reliquary_levels.get((rank_level, level))?;
        Some(row.exp)
    }
}

fn owned_relic(world: &World, player: Entity, guid: Guid) -> Option<(Entity, Reliquary)> {
    let entity = owned_equipment(world, player, guid)?;
    Some((entity, world.get::<Reliquary>(entity)?.clone()))
}

/// The food loop: the target, a stranger's or a repeated artifact is `FAIL`.
fn food_relics(
    world: &World,
    player: Entity,
    target: Guid,
    foods: &[Guid],
    data: &ResourcePack,
) -> Result<Vec<FoodWeapon>, Retcode> {
    let mut seen = BTreeSet::new();
    let mut food_relics = Vec::with_capacity(foods.len());
    for &guid in foods {
        if guid == target {
            return Err(Retcode::FAIL);
        }

        let (_, food) = owned_relic(world, player, guid).ok_or(Retcode::FAIL)?;
        if !seen.insert(guid) {
            return Err(Retcode::FAIL);
        }

        let food_row = data
            .item()
            .reliquaries
            .get(food.item_id)
            .ok_or(Retcode::FAIL)?;
        let required = level_exp(data, food_row.rank_level);
        food_relics.push(FoodWeapon {
            base_exp: food_row.base_conv_exp,
            total_exp: total_exp(&required, food.level, food.exp),
        });
    }

    Ok(food_relics)
}

/// Each material's exp and count, refused when an item gives no exp or its count is 0.
fn material_lines(data: &ResourcePack, items: &[ItemCount]) -> Result<Vec<(u32, u32)>, Retcode> {
    let mut materials = Vec::with_capacity(items.len());
    for item in items {
        let exp = data.item().materials.get(item.item).and_then(material_exp);
        let Some(exp) = exp.filter(|_| item.count > 0) else {
            return Err(Retcode::FAIL);
        };
        materials.push((exp, item.count));
    }

    Ok(materials)
}

/// The exp of the single biggest food or material fed in.
fn largest_feed(foods: &[FoodWeapon], materials: &[(u32, u32)], discount: f32) -> u32 {
    foods
        .iter()
        .map(|food| food_exp(*food, discount))
        .chain(materials.iter().map(|(exp, _)| *exp))
        .max()
        .unwrap_or(0)
}

pub fn check_upgrade(
    world: &World,
    player: Entity,
    target: Guid,
    foods: &[Guid],
    items: &[ItemCount],
) -> Result<UpgradePlan, Retcode> {
    let (entity, relic) = owned_relic(world, player, target).ok_or(Retcode::FAIL)?;
    if !crate::basic::is_open(world, player, OPEN_STATE_RELIQUARY_UPGRADE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .item()
        .reliquaries
        .get(relic.item_id)
        .ok_or(Retcode::FAIL)?;
    if relic.level >= row.max_level || (foods.is_empty() && items.is_empty()) {
        return Err(Retcode::FAIL);
    }

    let reason = ActionReasonType::RELIC_UPGRADE;
    let food_relics = food_relics(world, player, target, foods, &data)?;
    let food_cost = check_equipment_cost(world, player, foods, reason)?;
    let materials = material_lines(&data, items)?;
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
    let gain = upgrade_exp(&food_relics, &materials, discount);
    let largest = largest_feed(&food_relics, &materials, discount);
    let held = total_exp(&required, relic.level, relic.exp);
    let cap = total_exp(&required, row.max_level, 0);
    if wastes_a_food(held, cap, gain, largest) {
        return Err(Retcode::FAIL);
    }

    let mora = upgrade_mora(mora_exp(&food_relics, &materials), rate);
    let mora_cost = Cost(vec![ItemCount { item: MORA, count: mora }]);
    let mora_cost = check_cost(world, player, &mora_cost, reason)?;

    Ok(UpgradePlan {
        relic: entity,
        exp: gain.min(cap.saturating_sub(held)),
        cost: food_cost.and(items_cost).and(mora_cost),
    })
}

/// Pays, adds the exp and rolls a sub stat for each `addPropLevels` entry crossed.
pub fn upgrade(world: &mut World, plan: UpgradePlan) -> Upgraded {
    let UpgradePlan { relic: entity, exp, cost } = plan;
    let Some(before) = world.get::<Reliquary>(entity).cloned() else {
        return Upgraded::default();
    };

    let chosen = chosen_props(world, entity);
    let player = cost.player();
    pay(world, cost);

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().reliquaries.get(before.item_id) else {
        return Upgraded::default();
    };

    let mut rng = world.resource_mut::<WorldRng>();
    let mut below = |bound| rng.below(bound);
    let power_up_rate = roll_power_up(&data.item().reliquary_powerups, &mut below);
    let gain = exp.saturating_mul(power_up_rate);
    let required = level_exp(&data, row.rank_level);
    let applied = apply_exp(
        &required,
        &row.add_prop_levels,
        before.level,
        before.exp,
        row.max_level,
        gain,
    );
    let main_prop = data
        .item()
        .reliquary_main_props
        .get(before.main_prop)
        .map_or(FightProp::Unknown, |main| main.prop_type);
    let depot = affix_depot(&data, row.append_prop_depot_id);
    let mut append_props = before.append_props.clone();
    let later_rolls = row.add_prop_levels.iter();
    let left = later_rolls.filter(|level| **level > before.level).count() as u32;
    let guaranteed = data
        .item()
        .reliquary_offer_rules
        .as_ref()
        .map_or(0, |rules| rules.guaranteed_rolls);
    // An exotic depot with nothing left to roll still levels.
    add_rolls(
        &depot,
        main_prop,
        &mut append_props,
        applied.append_rolls,
        ChosenRolls { chosen: &chosen, guaranteed, left },
        &mut below,
    );

    let after = Reliquary {
        level: applied.level,
        exp: applied.exp,
        append_props,
        ..before.clone()
    };

    store_relic(world, player, entity, &after);
    if let Some(guid) = world.get::<ObjectGuid>(entity).map(|guid| guid.0) {
        let kind = PlayerEventKind::RelicUpgraded {
            guid,
            old_level: before.level,
            new_level: after.level,
        };
        emit_player(world, player, kind);
    }

    Upgraded {
        old_level: before.level,
        cur_level: after.level,
        power_up_rate,
        old_append_props: before.append_props,
        cur_append_props: after.append_props,
    }
}

pub(super) fn store_relic(world: &mut World, player: Entity, entity: Entity, after: &Reliquary) {
    let summary = relic_summary(after);
    world.entity_mut(entity).insert((after.clone(), summary));
    queue_change(world, player, entity);
    if let Some(avatar) = world.get::<EquippedBy>(entity).map(|by| by.0) {
        crate::avatar::props::rebuild_equip(world, avatar);
        crate::avatar::write_scene_info(world, avatar);
    }
}

pub fn on_reliquary_upgrade(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryUpgradeReq,
) -> ReliquaryUpgradeRsp {
    let foods: Vec<Guid> = req
        .food_reliquary_guid_list
        .iter()
        .copied()
        .map(Guid)
        .collect();
    let items: Vec<ItemCount> = req
        .item_param_list
        .iter()
        .map(|param| ItemCount { item: ItemId(param.item_id), count: param.count })
        .collect();
    let target = Guid(req.target_reliquary_guid);
    let mut rsp = ReliquaryUpgradeRsp {
        target_reliquary_guid: req.target_reliquary_guid,
        ..Default::default()
    };

    match check_upgrade(world, ctx.player, target, &foods, &items) {
        Ok(plan) => {
            let upgraded = upgrade(world, plan);
            rsp.old_level = upgraded.old_level;
            rsp.cur_level = upgraded.cur_level;
            rsp.power_up_rate = upgraded.power_up_rate;
            rsp.old_append_prop_list = upgraded.old_append_props;
            rsp.cur_append_prop_list = upgraded.cur_append_props;
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{Harness, RELIC, RELIC_EXP_5_STAR_7_2, UNCTION};
    use crate::item::{EquipInit, Reliquary, count, grant, grant_equipment};
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::StoreItemChangeNotify;

    const MORA: ItemId = ItemId(202);
    const ADD_PROP_LEVELS: [u32; 5] = [5, 9, 13, 17, 21];

    fn required(level: u32) -> Option<u32> {
        match level {
            1..=20 => Some(RELIC_EXP_5_STAR_7_2[level as usize - 1]),
            21 => Some(0),
            _ => None,
        }
    }

    fn line(item: ItemId, count: u32) -> ItemCount {
        ItemCount { item, count }
    }

    fn relic(harness: &mut Harness) -> (Entity, Guid) {
        let player = harness.player;
        let report = grant_equipment(&mut harness.world, player, RELIC, EquipInit::NEW_RELIQUARY);
        let guid = report.obtained[0].guid.unwrap();
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness.settle();
        harness.sent();

        (entity, guid)
    }

    fn funded(items: &[(ItemId, u32)]) -> Harness {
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
        harness.settle();
        harness.sent();

        harness
    }

    #[test]
    fn sixteen_thousand_three_hundred_exp_takes_a_five_star_artifact_from_0_to_4() {
        let applied = apply_exp(&required, &ADD_PROP_LEVELS, 1, 0, 21, 16300);
        let expected = RelicExp { level: 5, exp: 0, append_rolls: 1 };
        assert_eq!(applied, expected);
    }

    #[test]
    fn exp_stops_at_the_max_level_and_every_crossed_level_rolls() {
        let applied = apply_exp(&required, &ADD_PROP_LEVELS, 1, 0, 21, 400_000);
        let expected = RelicExp { level: 21, exp: 0, append_rolls: 5 };
        assert_eq!(applied, expected);
    }

    #[test]
    fn unction_levels_an_artifact_and_rolls_a_sub_stat_at_plus_4() {
        let mut harness = funded(&[(UNCTION, 7), (MORA, 20000)]);
        let player = harness.player;
        let (entity, guid) = relic(&mut harness);
        let mut before = harness.world.get::<Reliquary>(entity).unwrap().clone();
        before.main_prop = 90002;
        before.append_props = vec![901021];
        harness.world.entity_mut(entity).insert(before.clone());
        let plan = check_upgrade(&harness.world, player, guid, &[], &[line(UNCTION, 7)]);
        let upgraded = upgrade(&mut harness.world, plan.unwrap());
        harness.settle();

        assert_eq!((upgraded.old_level, upgraded.cur_level), (1, 5));
        assert_eq!(upgraded.power_up_rate, 1);
        assert_eq!(upgraded.old_append_props, before.append_props);
        assert_eq!(
            upgraded.cur_append_props.len(),
            before.append_props.len() + 1
        );
        let after = harness.world.get::<Reliquary>(entity).unwrap();
        assert_eq!((after.level, after.exp), (5, 1200));
        assert_eq!(after.append_props, upgraded.cur_append_props);
        assert_eq!(count(&harness.world, player, UNCTION), 0);
        assert_eq!(count(&harness.world, player, MORA), 20000 - 17500);
        assert_eq!(harness.world.get::<EquipSummary>(entity).unwrap().level, 5);
        let sent = harness.sent();
        let change = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::StoreItemChangeNotify)
            .unwrap();
        let change = StoreItemChangeNotify::try_from(change.clone()).unwrap();
        assert!(change.item_list.iter().any(|item| item.guid == guid.0));
    }

    #[test]
    fn a_food_artifact_gives_its_base_exp_and_four_fifths_of_its_own() {
        let mut harness = funded(&[(MORA, 10000)]);
        let player = harness.player;
        let (entity, guid) = relic(&mut harness);
        let (food, food_guid) = relic(&mut harness);
        let mut fed = harness.world.get::<Reliquary>(food).unwrap().clone();
        fed.exp = 1000;
        harness.world.entity_mut(food).insert(fed);

        let plan = check_upgrade(&harness.world, player, guid, &[food_guid], &[]).unwrap();
        upgrade(&mut harness.world, plan);
        assert!(harness.world.get_entity(food).is_err());
        let after = harness.world.get::<Reliquary>(entity).unwrap();
        assert_eq!((after.level, after.exp), (2, 3780 + 800 - 3000));
        assert_eq!(count(&harness.world, player, MORA), 10000 - 3780);
    }

    #[test]
    fn an_empty_feed_the_target_itself_or_a_short_material_is_refused() {
        let mut harness = funded(&[(MORA, 10000), (UNCTION, 1)]);
        let player = harness.player;
        let (_, guid) = relic(&mut harness);
        let empty = check_upgrade(&harness.world, player, guid, &[], &[]);
        assert_eq!(empty.unwrap_err(), Retcode::FAIL);
        let itself = check_upgrade(&harness.world, player, guid, &[guid], &[]);
        assert_eq!(itself.unwrap_err(), Retcode::FAIL);
        let short = check_upgrade(&harness.world, player, guid, &[], &[line(UNCTION, 2)]);
        assert_eq!(short.unwrap_err(), Retcode::ITEM_COUNT_NOT_ENOUGH);
        let not_exp = check_upgrade(&harness.world, player, guid, &[], &[line(MORA, 1)]);
        assert_eq!(not_exp.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn a_feed_reaching_the_max_without_its_largest_item_is_refused() {
        let mut harness = funded(&[(MORA, 400_000), (UNCTION, 200)]);
        let player = harness.player;
        let (_, guid) = relic(&mut harness);
        let wasteful = check_upgrade(&harness.world, player, guid, &[], &[line(UNCTION, 200)]);
        assert_eq!(wasteful.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn a_repeated_or_a_stranger_s_food_artifact_is_fail() {
        let mut harness = funded(&[(MORA, 10000)]);
        let player = harness.player;
        let (_, guid) = relic(&mut harness);
        let (_, food) = relic(&mut harness);
        let twice = check_upgrade(&harness.world, player, guid, &[food, food], &[]);
        assert_eq!(twice.unwrap_err(), Retcode::FAIL);
        let nobody = Guid(food.0 + 1000);
        let stranger = check_upgrade(&harness.world, player, guid, &[nobody], &[]);
        assert_eq!(stranger.unwrap_err(), Retcode::FAIL);
    }

    fn powerup(powerup_multiple: u32, weight: u32) -> ReliquaryPowerupRow {
        ReliquaryPowerupRow { powerup_multiple, weight }
    }

    #[test]
    fn the_power_up_walks_the_weights_and_is_1_without_any() {
        let rows = [powerup(1, 90), powerup(2, 9), powerup(5, 1)];
        let roll = |draw| {
            roll_power_up(&rows, &mut |bound| {
                assert_eq!(bound, 100);
                draw
            })
        };

        assert_eq!(
            [roll(0), roll(89), roll(90), roll(98), roll(99)],
            [1, 1, 2, 2, 5]
        );
        let unweighted = [powerup(1, 0), powerup(2, 0), powerup(5, 0)];
        assert_eq!(roll_power_up(&unweighted, &mut |_| unreachable!()), 1);
        assert_eq!(roll_power_up(&[], &mut |_| unreachable!()), 1);
    }
}
