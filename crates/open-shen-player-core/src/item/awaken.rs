//! Weapon refinement, official `onWeaponAwakenReq`, `checkWeaponAwaken` and `weaponAwaken`.

use std::iter::repeat_n;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode, WeaponAwakenReq, WeaponAwakenRsp};
use open_shen_resources::{ResourcePack, WeaponRow};
use open_shen_types::{Guid, ItemCount, ItemId};

use super::pay::{Cost, CostToken, check_cost, check_equipment_cost, owned_equipment, pay};
use super::weapon::changed;
use super::{EquipLock, Weapon};
use crate::basic::open_state::OpenStateId;
use crate::event::{PlayerEventKind, emit_player};

const MORA: ItemId = ItemId(202);
const OPEN_STATE_WEAPON_AWAKEN: OpenStateId = OpenStateId(6);

#[derive(Debug, PartialEq, Eq)]
pub struct Refined {
    pub refinement: u32,
    pub mora: u32,
}

/// Built only by `check_awaken`.
#[derive(Debug)]
pub struct AwakenPlan {
    weapon: Entity,
    refinement: u32,
    cost: CostToken,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Awakened {
    /// The weapon's non-zero skill affixes, each at `old` before and `new` after.
    pub affixes: Vec<u32>,
    pub old: u32,
    pub new: u32,
}

/// Official per-step rule: each step pays `costs[refinement]` and adds its delta up to `max`.
pub fn refine(
    refinement: u32,
    max: u32,
    deltas: impl IntoIterator<Item = u32>,
    costs: &[u32],
) -> Result<Refined, Retcode> {
    let mut refined = Refined {
        refinement,
        mora: 0,
    };
    let mut stepped = false;
    for delta in deltas {
        if refined.refinement >= max {
            return Err(Retcode::AWAKEN_LEVEL_MAX);
        }
        let cost = costs
            .get(refined.refinement as usize)
            .copied()
            .filter(|cost| *cost > 0)
            .ok_or(Retcode::FAIL)?;

        refined.mora = refined.mora.saturating_add(cost);
        refined.refinement = refined.refinement.saturating_add(delta).min(max);
        stepped = true;
    }

    if !stepped {
        return Err(Retcode::FAIL);
    }
    Ok(refined)
}

/// Official `checkWeaponAwaken`, after the handler's own checks; `copies` are fed in list order.
pub fn check_awaken(
    world: &World,
    player: Entity,
    target: Guid,
    copies: &[Guid],
    materials: u32,
) -> Result<AwakenPlan, Retcode> {
    let (entity, weapon) = owned_weapon(world, player, target).ok_or(Retcode::ITEM_NOT_EXIST)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .weapon()
        .weapons
        .get(weapon.item_id)
        .ok_or(Retcode::FAIL)?;
    let copy_deltas = copy_deltas(world, player, row, copies, materials)?;
    let max = max_refinement(&data, row);
    if weapon.refinement >= max {
        return Err(Retcode::AWAKEN_LEVEL_MAX);
    }

    if !crate::basic::is_open(world, player, OPEN_STATE_WEAPON_AWAKEN) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    if copies.contains(&target) {
        return Err(Retcode::FAIL);
    }
    let deltas = copy_deltas
        .into_iter()
        .chain(repeat_n(1, materials as usize));
    let refined = refine(weapon.refinement, max, deltas, &row.awaken_costs)?;

    let reason = ActionReasonType::WEAPON_AWAKEN;
    let mora = Cost(vec![ItemCount {
        item: MORA,
        count: refined.mora,
    }]);
    // Official answers a short Mora with this fixed retcode, not the currency's own.
    let mora =
        check_cost(world, player, &mora, reason).map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
    let same_id = copies.iter().all(|guid| {
        owned_weapon(world, player, *guid).is_some_and(|(_, copy)| copy.item_id == weapon.item_id)
    });
    if !same_id {
        return Err(Retcode::FAIL);
    }
    let copies = check_equipment_cost(world, player, copies, reason).map_err(|_| Retcode::FAIL)?;
    let mut material = Cost(Vec::new());
    if materials > 0 {
        material.0.push(ItemCount {
            item: row.awaken_material,
            count: materials,
        });
    }
    let material = check_cost(world, player, &material, reason)?;

    Ok(AwakenPlan {
        weapon: entity,
        refinement: refined.refinement,
        cost: mora.and(copies).and(material),
    })
}

fn owned_weapon(world: &World, player: Entity, guid: Guid) -> Option<(Entity, Weapon)> {
    let entity = owned_equipment(world, player, guid)?;
    Some((entity, *world.get::<Weapon>(entity)?))
}

/// The handler's fodder checks: a material weapon takes only its material, any other only copies.
fn copy_deltas(
    world: &World,
    player: Entity,
    row: &WeaponRow,
    copies: &[Guid],
    materials: u32,
) -> Result<Vec<u32>, Retcode> {
    let by_material = row.awaken_material.0 != 0;
    let fed = if by_material {
        materials
    } else {
        copies.len() as u32
    };
    let wrong = if by_material {
        copies.len() as u32
    } else {
        materials
    };
    if fed == 0 || wrong != 0 {
        return Err(Retcode::FAIL);
    }

    let mut deltas = Vec::with_capacity(copies.len());
    for &guid in copies {
        let (entity, copy) = owned_weapon(world, player, guid).ok_or(Retcode::FAIL)?;
        let data = &world.resource::<GameData>().0;
        let feedable = data
            .weapon()
            .weapons
            .get(copy.item_id)
            .is_some_and(|row| row.enhance_rule == 0);
        if !feedable {
            return Err(Retcode::FAIL);
        }
        if world.get::<EquipLock>(entity) == Some(&EquipLock::Locked) {
            return Err(Retcode::EQUIP_IS_LOCKED);
        }
        deltas.push(copy.refinement.saturating_add(1));
    }

    Ok(deltas)
}

/// Official `findEquipAffixMaxLevel` over the non-zero skill affixes; 0 when there are none.
fn max_refinement(pack: &ResourcePack, row: &WeaponRow) -> u32 {
    let mut max = 0;
    for affix in row.skill_affix.iter().filter(|affix| **affix != 0) {
        for level in pack
            .item()
            .equip_affixes
            .iter()
            .filter(|level| level.id == *affix)
        {
            max = max.max(level.level);
        }
    }

    max
}

/// Pays, raises the refinement and refreshes the weapon and its wearer.
pub fn awaken(world: &mut World, plan: AwakenPlan) -> Awakened {
    let AwakenPlan {
        weapon: entity,
        refinement,
        cost,
    } = plan;
    let Some(before) = world.get::<Weapon>(entity).copied() else {
        return Awakened::default();
    };
    let player = cost.player();
    pay(world, cost);

    let after = Weapon {
        refinement,
        ..before
    };
    changed(world, player, entity, after);

    let data = world.resource::<GameData>().0.clone();
    let affixes = data
        .weapon()
        .weapons
        .get(before.item_id)
        .map(|row| {
            row.skill_affix
                .iter()
                .copied()
                .filter(|affix| *affix != 0)
                .collect()
        })
        .unwrap_or_default();
    if let Some(guid) = world.get::<ObjectGuid>(entity).map(|guid| guid.0) {
        let kind = PlayerEventKind::WeaponRefined { guid, refinement };
        emit_player(world, player, kind);
    }

    Awakened {
        affixes,
        old: before.refinement,
        new: refinement,
    }
}

/// The 7.2 shape: copies in `item_guid_list`, the awaken material's count beside them.
pub fn on_weapon_awaken(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WeaponAwakenReq,
) -> WeaponAwakenRsp {
    let copies: Vec<_> = req.item_guid_list.iter().copied().map(Guid).collect();
    let target = Guid(req.target_weapon_guid);
    let mut rsp = WeaponAwakenRsp::default();
    let Some((entity, _)) = owned_weapon(world, ctx.player, target) else {
        rsp.retcode = Retcode::ITEM_NOT_EXIST.0;
        return rsp;
    };

    rsp.target_weapon_guid = target.0;
    rsp.avatar_guid = world
        .get::<EquippedBy>(entity)
        .and_then(|by| world.get::<ObjectGuid>(by.0))
        .map_or(0, |guid| guid.0.0);

    let materials = req.awaken_material_count;
    let plan = match check_awaken(world, ctx.player, target, &copies, materials) {
        Ok(plan) => plan,
        Err(retcode) => {
            rsp.retcode = retcode.0;
            return rsp;
        }
    };

    let awakened = awaken(world, plan);
    rsp.old_affix_level_map = affix_map(&awakened.affixes, awakened.old);
    rsp.cur_affix_level_map = affix_map(&awakened.affixes, awakened.new);
    rsp.target_weapon_awaken_level = awakened.new;
    rsp
}

fn affix_map<M: FromIterator<(u32, u32)>>(affixes: &[u32], refinement: u32) -> M {
    affixes.iter().map(|affix| (*affix, refinement)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{
        AQUILA_FAVONIA, AWAKEN_MATERIAL, DULL_BLADE, Harness, OTHER_AVATAR, UNFEEDABLE_SWORD,
    };
    use crate::event::PlayerEventKind;
    use crate::item::{EquipInit, EquipSummary, count, grant, grant_equipment};

    const COSTS: [u32; 4] = [2000, 4000, 8000, 16000];

    fn with_weapon(item: ItemId, items: &[(ItemId, u32)]) -> (Harness, Entity, Guid) {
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
        let guid = copy(&mut harness, item, 0);
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        (harness, entity, guid)
    }

    /// An unlocked weapon at `refinement`.
    fn copy(harness: &mut Harness, item: ItemId, refinement: u32) -> Guid {
        let player = harness.player;
        let init = EquipInit::Weapon {
            level: 1,
            promote_level: 0,
            refinement,
        };
        let report = grant_equipment(&mut harness.world, player, item, init);
        let guid = report.obtained[0].guid.unwrap();
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness.world.entity_mut(entity).insert(EquipLock::Unlocked);
        harness.settle();
        harness.sent();
        guid
    }

    fn refinement(harness: &Harness, entity: Entity) -> u32 {
        harness.world.get::<Weapon>(entity).unwrap().refinement
    }

    fn exists(harness: &Harness, guid: Guid) -> bool {
        harness.world.resource::<GuidIndex>().get(guid).is_some()
    }

    fn refused(harness: &Harness, target: Guid, copies: &[Guid], materials: u32) -> Retcode {
        check_awaken(&harness.world, harness.player, target, copies, materials).unwrap_err()
    }

    #[test]
    fn refining_with_a_rank_two_fodder_adds_two_ranks() {
        let refined = refine(0, 4, [2], &COSTS).unwrap();
        assert_eq!(
            refined,
            Refined {
                refinement: 2,
                mora: 2000
            }
        );
    }

    #[test]
    fn refinement_never_passes_rank_five() {
        let refined = refine(3, 4, [5], &COSTS).unwrap();
        assert_eq!(refined.refinement, 4);
        assert_eq!(refined.mora, 16000);
    }

    #[test]
    fn each_step_pays_the_cost_of_the_rank_it_starts_at() {
        let refined = refine(0, 4, [1, 2], &COSTS).unwrap();
        assert_eq!(
            refined,
            Refined {
                refinement: 3,
                mora: 6000
            }
        );
    }

    #[test]
    fn a_step_at_the_max_refuses_the_whole_request() {
        assert_eq!(refine(3, 4, [1, 1], &COSTS), Err(Retcode::AWAKEN_LEVEL_MAX));
        let endless = std::iter::repeat_n(1, u32::MAX as usize);
        assert_eq!(
            refine(0, 4, endless, &COSTS),
            Err(Retcode::AWAKEN_LEVEL_MAX)
        );
    }

    #[test]
    fn a_missing_awaken_cost_is_fail() {
        assert_eq!(refine(0, 4, [1], &[]), Err(Retcode::FAIL));
        assert_eq!(refine(0, 4, [1], &[0]), Err(Retcode::FAIL));
        assert_eq!(refine(0, 4, [], &COSTS), Err(Retcode::FAIL));
    }

    #[test]
    fn a_copy_refines_the_target_and_leaves_the_bag() {
        let (mut harness, entity, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 1);
        let player = harness.player;

        let plan = check_awaken(&harness.world, player, guid, &[fodder], 0).unwrap();
        let awakened = awaken(&mut harness.world, plan);

        assert_eq!(
            awakened,
            Awakened {
                affixes: vec![111_501],
                old: 0,
                new: 2,
            }
        );
        assert_eq!(refinement(&harness, entity), 2);
        let summary = harness.world.get::<EquipSummary>(entity).unwrap();
        assert_eq!(summary.affixes, [(111_501, 2)]);
        assert!(!exists(&harness, fodder));
        assert_eq!(count(&harness.world, player, MORA), 1000);
        harness.settle();
        let refined = PlayerEventKind::WeaponRefined {
            guid,
            refinement: 2,
        };
        assert!(harness.events().contains(&refined));
    }

    #[test]
    fn two_copies_refine_twice_and_pay_both_steps() {
        let (mut harness, entity, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 7000)]);
        let first = copy(&mut harness, AQUILA_FAVONIA, 0);
        let second = copy(&mut harness, AQUILA_FAVONIA, 1);
        let player = harness.player;

        let plan = check_awaken(&harness.world, player, guid, &[first, second], 0).unwrap();
        awaken(&mut harness.world, plan);

        assert_eq!(refinement(&harness, entity), 3);
        assert_eq!(count(&harness.world, player, MORA), 1000);
        assert!(!exists(&harness, first) && !exists(&harness, second));
    }

    #[test]
    fn a_locked_copy_is_equip_is_locked() {
        let (mut harness, _, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        let entity = harness.world.resource::<GuidIndex>().get(fodder).unwrap();
        harness.world.entity_mut(entity).insert(EquipLock::Locked);

        assert_eq!(
            refused(&harness, guid, &[fodder], 0),
            Retcode::EQUIP_IS_LOCKED
        );
    }

    #[test]
    fn a_worn_or_other_weapon_copy_is_fail() {
        let (mut harness, _, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        let blade = copy(&mut harness, DULL_BLADE, 0);
        assert_eq!(refused(&harness, guid, &[blade], 0), Retcode::FAIL);

        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        let entity = harness.world.resource::<GuidIndex>().get(fodder).unwrap();
        let wearer = wearer(&mut harness);
        harness.world.entity_mut(entity).insert(EquippedBy(wearer));
        assert_eq!(refused(&harness, guid, &[fodder], 0), Retcode::FAIL);
        assert_eq!(refused(&harness, guid, &[], 0), Retcode::FAIL);
    }

    #[test]
    fn the_target_as_its_own_copy_is_fail() {
        let (harness, _, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        assert_eq!(refused(&harness, guid, &[guid], 0), Retcode::FAIL);
    }

    #[test]
    fn a_material_weapon_refines_with_its_material_count() {
        let items = [(MORA, 10000), (AWAKEN_MATERIAL, 3)];
        let (mut harness, entity, guid) = with_weapon(UNFEEDABLE_SWORD, &items);
        let player = harness.player;

        let plan = check_awaken(&harness.world, player, guid, &[], 2).unwrap();
        awaken(&mut harness.world, plan);

        assert_eq!(refinement(&harness, entity), 2);
        assert_eq!(count(&harness.world, player, AWAKEN_MATERIAL), 1);
        assert_eq!(count(&harness.world, player, MORA), 7000);

        let mora = [ItemCount {
            item: MORA,
            count: 5000,
        }];
        grant(
            &mut harness.world,
            player,
            &mora,
            ActionReasonType::GM.into(),
        );
        let short = refused(&harness, guid, &[], 2);
        assert_eq!(short, Retcode::ITEM_COUNT_NOT_ENOUGH);
        assert_eq!(refinement(&harness, entity), 2);
        assert_eq!(count(&harness.world, player, MORA), 12000);
    }

    #[test]
    fn a_copy_for_a_material_weapon_is_fail() {
        let items = [(MORA, 3000), (AWAKEN_MATERIAL, 3)];
        let (mut harness, _, guid) = with_weapon(UNFEEDABLE_SWORD, &items);
        let fodder = copy(&mut harness, UNFEEDABLE_SWORD, 0);
        assert_eq!(refused(&harness, guid, &[fodder], 0), Retcode::FAIL);
        assert_eq!(refused(&harness, guid, &[fodder], 1), Retcode::FAIL);
        assert_eq!(refused(&harness, guid, &[], 0), Retcode::FAIL);

        let (mut harness, _, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        assert_eq!(refused(&harness, guid, &[fodder], 1), Retcode::FAIL);
    }

    #[test]
    fn a_weapon_at_rank_five_is_awaken_level_max() {
        let (mut harness, _, _) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        let top = copy(&mut harness, AQUILA_FAVONIA, 4);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        assert_eq!(
            refused(&harness, top, &[fodder], 0),
            Retcode::AWAKEN_LEVEL_MAX
        );

        let blade = copy(&mut harness, DULL_BLADE, 0);
        let other = copy(&mut harness, DULL_BLADE, 0);
        assert_eq!(
            refused(&harness, blade, &[other], 0),
            Retcode::AWAKEN_LEVEL_MAX
        );
    }

    #[test]
    fn short_mora_is_item_count_not_enough() {
        let (mut harness, _, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 1999)]);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        assert_eq!(
            refused(&harness, guid, &[fodder], 0),
            Retcode::ITEM_COUNT_NOT_ENOUGH
        );
    }

    fn wearer(harness: &mut Harness) -> Entity {
        let player = harness.player;
        crate::avatar::obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            ActionReasonType::ADD_AVATAR,
            crate::avatar::AddNotify::Skip,
        );
        crate::avatar::by_id(&harness.world, player, OTHER_AVATAR).unwrap()
    }

    #[test]
    fn the_awaken_handler_answers_the_affix_maps_and_the_wearer() {
        let (mut harness, entity, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        let avatar = wearer(&mut harness);
        harness.world.entity_mut(entity).insert(EquippedBy(avatar));
        let avatar_guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let ctx = harness.ctx();
        let req = WeaponAwakenReq {
            target_weapon_guid: guid.0,
            item_guid_list: vec![fodder.0],
            ..WeaponAwakenReq::default()
        };

        let rsp = on_weapon_awaken(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.target_weapon_guid, guid.0);
        assert_eq!(rsp.avatar_guid, avatar_guid.0);
        let old: Vec<_> = rsp.old_affix_level_map.into_iter().collect();
        assert_eq!(old, [(111_501, 0)]);
        let cur: Vec<_> = rsp.cur_affix_level_map.into_iter().collect();
        assert_eq!(cur, [(111_501, 1)]);
        assert_eq!(rsp.target_weapon_awaken_level, 1);

        let refused = on_weapon_awaken(&mut harness.world, &ctx, WeaponAwakenReq::default());
        assert_eq!(refused.retcode, Retcode::ITEM_NOT_EXIST.0);
    }

    #[test]
    fn refining_a_worn_weapon_grants_the_new_refinement_s_affix_params() {
        let (mut harness, _, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 3000)]);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        let avatar = wearer(&mut harness);
        let player = harness.player;
        let avatar_guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let plan = crate::equip::check_wear(&harness.world, player, avatar_guid, guid).unwrap();
        crate::equip::wear(&mut harness.world, plan);

        let plan = check_awaken(&harness.world, player, guid, &[fodder], 0).unwrap();
        awaken(&mut harness.world, plan);

        let talents = harness.world.get::<GrantedTalents>(avatar).unwrap();
        let params: Vec<&[f32]> = talents
            .iter()
            .filter(|(source, _)| *source == AbilitySource::EquipAffix)
            .map(|(_, talent)| talent.params.as_slice())
            .collect();
        assert_eq!(params, [&[0.25, 1.15, 2.3, 15.0][..]]);
    }

    #[test]
    fn an_awaken_refusal_echoes_the_guids_only_once_the_target_is_owned() {
        let (mut harness, entity, guid) = with_weapon(AQUILA_FAVONIA, &[(MORA, 1999)]);
        let fodder = copy(&mut harness, AQUILA_FAVONIA, 0);
        let avatar = wearer(&mut harness);
        harness.world.entity_mut(entity).insert(EquippedBy(avatar));
        let avatar_guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let ctx = harness.ctx();
        let req = |target: Guid| WeaponAwakenReq {
            target_weapon_guid: target.0,
            item_guid_list: vec![fodder.0],
            ..WeaponAwakenReq::default()
        };

        let short = on_weapon_awaken(&mut harness.world, &ctx, req(guid));
        let missing = on_weapon_awaken(&mut harness.world, &ctx, req(Guid(guid.0 + 1000)));

        assert_eq!(short.retcode, Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!(short.target_weapon_guid, guid.0);
        assert_eq!(short.avatar_guid, avatar_guid.0);
        assert_eq!(missing.retcode, Retcode::ITEM_NOT_EXIST.0);
        assert_eq!(missing.target_weapon_guid, 0);
        assert_eq!(missing.avatar_guid, 0);
    }
}
