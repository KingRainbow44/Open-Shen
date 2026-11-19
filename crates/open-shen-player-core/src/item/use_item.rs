//! Item use, official `checkUseItem` and `useItem`, for the ops that need no server buff.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode};
use open_shen_resources::{ItemUse, ItemUseOp, ItemUseTarget, MaterialRow, ResourcePack, drop};
use open_shen_types::{DropId, Guid, ItemCount, ItemId, ItemType};
use tracing::warn;

use super::cooldown::{in_cooldown, start};
use super::pay::{Cost, CostToken, check_cost, owned_equipment, pay};
use super::{ActionReason, ItemStacks, check_grant, check_loose, classify, grant, stack_limit};
use crate::event::{PlayerEventKind, emit_player};

/// World effects the seam applies; amounts are already multiplied as official multiplies them.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemEffect {
    /// `ITEM_USE_ADD_ELEM_ENERGY` on the scene team: `same` for the element's avatars.
    ElemEnergy { element: u32, same: f32, other: f32 },
    /// `ITEM_USE_ADD_ALL_ENERGY` on the scene team.
    AllEnergy { value: f32 },
    /// `ITEM_USE_ADD_CUR_STAMINA`, in stamina points, not times the count.
    Stamina { points: f32 },
    /// `ITEM_USE_ADD_CUR_HP` on the scene team's living avatars.
    CurHp { hp: f32 },
}

/// Ops a feature outside this module runs on `ItemUsed`; any other unbuilt op refuses the item.
#[derive(Resource, Default)]
pub struct UseOpClaims(Vec<ItemUseOp>);

pub fn claim_use_op(world: &mut World, op: ItemUseOp) {
    let mut claims = world.get_resource_or_init::<UseOpClaims>();
    if !claims.0.contains(&op) {
        claims.0.push(op);
    }
}

/// Built only by `check_use`.
#[derive(Debug)]
pub struct UsePlan {
    item: ItemId,
    count: u32,
    cost: CostToken,
}

impl UsePlan {
    pub fn item(&self) -> ItemId {
        self.item
    }
}

const REASON: ActionReasonType = ActionReasonType::PLAYER_USE_ITEM;

/// Not built: dishes that fill satiation (042), single avatar targets, unclaimed ops.
const BUILT_OPS: [ItemUseOp; 6] = [
    ItemUseOp::AddItem,
    ItemUseOp::OpenRandomChest,
    ItemUseOp::AddElemEnergy,
    ItemUseOp::AddAllEnergy,
    ItemUseOp::AddCurStamina,
    ItemUseOp::AddCurHp,
];

/// Official `checkUseItem`; `&mut` for the bag checks' exceed notify.
pub fn check_use(
    world: &mut World,
    player: Entity,
    guid: Guid,
    count: u32,
) -> Result<UsePlan, Retcode> {
    if count == 0 {
        return Err(Retcode::FAIL);
    }
    let Some(item) = world
        .get::<ItemStacks>(player)
        .and_then(|stacks| stacks.item_by_guid(guid))
    else {
        return Err(match owned_equipment(world, player, guid) {
            Some(_) => Retcode::ITEM_NOT_USABLE,
            None => Retcode::ITEM_NOT_EXIST,
        });
    };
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
    if row.use_level > crate::basic::level(world, player) {
        return Err(Retcode::ITEM_NEED_PLAYER_LEVEL);
    }
    if in_cooldown(world, player, row.cd_group) {
        return Err(Retcode::ITEM_IN_COOLDOWN);
    }

    let cost = Cost(vec![ItemCount { item, count }]);
    let cost =
        check_cost(world, player, &cost, REASON).map_err(|_| Retcode::ITEM_INVALID_USE_COUNT)?;
    if !is_built(world, row) {
        return Err(Retcode::ITEM_NOT_USABLE);
    }
    for item_use in &row.item_use {
        check_op(world, player, &data, item_use, count)?;
    }

    Ok(UsePlan { item, count, cost })
}

fn is_built(world: &World, row: &MaterialRow) -> bool {
    let claims = world.get_resource::<UseOpClaims>();
    let runs = |op: ItemUseOp| {
        BUILT_OPS.contains(&op) || claims.is_some_and(|claims| claims.0.contains(&op))
    };
    let target = matches!(row.use_target, ItemUseTarget::None | ItemUseTarget::CurTeam);
    row.satiation_params.is_empty()
        && target
        && row.item_use.iter().all(|item_use| runs(item_use.use_op))
}

/// Official `checkItemUseConfig` and the chest's `checkFrontLooseGrantDropItems`.
fn check_op(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    item_use: &ItemUse,
    count: u32,
) -> Result<(), Retcode> {
    match item_use.use_op {
        ItemUseOp::AddItem => {
            let line = added_item(item_use, count).ok_or(Retcode::FAIL)?;
            let reason = ActionReason {
                is_show_check_add_item_exceed_limit_notify: false,
                ..ActionReasonType::NONE.into()
            };
            match check_grant(world, player, &[line], reason) {
                Err(Retcode::RESIN_EXCEED_LIMIT) => Err(Retcode::RESIN_GAIN_FAILED),
                checked => checked,
            }
        }
        ItemUseOp::OpenRandomChest => {
            let drop = chest_drop(item_use).ok_or(Retcode::FAIL)?;
            data.drops().drops.get(drop).ok_or(Retcode::FAIL)?;
            let mut reachable = Vec::new();
            for item in drop::reachable_items(data, drop) {
                // Unlike official, an item the bag can't hold refuses rather than vanishing.
                classify(data, item).ok_or(Retcode::FAIL)?;
                reachable.push(ItemCount { item, count: 1 });
            }
            check_loose(world, player, &reachable, REASON.into())
        }
        _ => Ok(()),
    }
}

/// Official `useItem`: pays, runs the player-side ops, emits `ItemUsed`, starts the cooldown.
pub fn consume(world: &mut World, plan: UsePlan) -> Vec<ItemEffect> {
    let UsePlan { item, count, cost } = plan;
    let player = cost.player();
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return Vec::new();
    };
    pay(world, cost);

    let mut effects = Vec::new();
    for item_use in &row.item_use {
        match item_use.use_op {
            ItemUseOp::AddItem => {
                if let Some(line) = added_item(item_use, count) {
                    grant(world, player, &[line], REASON.into());
                }
            }
            ItemUseOp::OpenRandomChest => open_chest(world, player, &data, item_use, count),
            ItemUseOp::AddElemEnergy => effects.extend(elem_energy(item_use, count)),
            ItemUseOp::AddAllEnergy => {
                let value = param_f32(item_use, 0).map(|value| value * count as f32);
                effects.extend(value.map(|value| ItemEffect::AllEnergy { value }));
            }
            ItemUseOp::AddCurStamina => {
                let points = param_f32(item_use, 0);
                effects.extend(points.map(|points| ItemEffect::Stamina { points }));
            }
            ItemUseOp::AddCurHp => {
                let hp = param_f32(item_use, 0).map(|hp| hp * count as f32);
                effects.extend(hp.map(|hp| ItemEffect::CurHp { hp }));
            }
            _ => {}
        }
    }
    emit_player(world, player, PlayerEventKind::ItemUsed { item, count });
    start(world, player, row.cd_group, row.cd_time_s);

    effects
}

fn open_chest(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    item_use: &ItemUse,
    count: u32,
) {
    let Some(drop) = chest_drop(item_use) else {
        return;
    };
    let level = crate::basic::level(world, player);
    let mut rng = world.resource_mut::<WorldRng>();
    match drop::roll(data, drop, count, level, &mut |bound| rng.below(bound)) {
        Ok(items) => {
            grant(world, player, &items, REASON.into());
        }
        Err(error) => warn!("{error}; the used chest gives nothing"),
    }
}

/// `["106", "60"]`: the item and how many per use.
fn added_item(item_use: &ItemUse, count: u32) -> Option<ItemCount> {
    let item = ItemId(item_use.use_param.first()?.parse().ok()?);
    let each: u32 = item_use.use_param.get(1)?.parse().ok()?;
    Some(ItemCount {
        item,
        count: each.saturating_mul(count),
    })
}

fn chest_drop(item_use: &ItemUse) -> Option<DropId> {
    Some(DropId(item_use.use_param.first()?.parse().ok()?))
}

/// `["1", "50", ""]`: the element, then its own avatars' energy and the others'; blank is 0.
fn elem_energy(item_use: &ItemUse, count: u32) -> Option<ItemEffect> {
    let element = item_use.use_param.first()?.parse().ok()?;
    let times = count as f32;
    Some(ItemEffect::ElemEnergy {
        element,
        same: param_f32(item_use, 1).unwrap_or(0.0) * times,
        other: param_f32(item_use, 2).unwrap_or(0.0) * times,
    })
}

fn param_f32(item_use: &ItemUse, slot: usize) -> Option<f32> {
    item_use.use_param.get(slot)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ItemCdGroupTimeNotify;

    use super::*;
    use crate::basic::testing::{
        BUFF_DISH, CLAIMABLE, DULL_BLADE, ENERGY_DISH, FRAGILE_RESIN, HP_ITEM, Harness, LOOT_CHEST,
        ORE, STAMINA_DISH,
    };
    use crate::item::{EquipInit, count, grant, grant_equipment};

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
        let player = harness.player;
        let guid = guid_of(harness, item);
        let plan = check_use(&mut harness.world, player, guid, count)?;
        Ok(consume(&mut harness.world, plan))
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
        let energy = ItemEffect::ElemEnergy {
            element: 1,
            same: 50.0,
            other: 0.0,
        };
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
        let nothing = check_use(&mut harness.world, player, Guid(42), 1);
        assert_eq!(nothing.unwrap_err(), Retcode::ITEM_NOT_EXIST);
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

        let refused = check_use(&mut harness.world, player, guid, 1);
        assert_eq!(refused.unwrap_err(), Retcode::ITEM_NOT_USABLE);
    }

    #[test]
    fn a_team_hp_item_heals_its_param_times_the_count() {
        let mut harness = holding(&[(HP_ITEM, 2)]);
        let effects = try_use(&mut harness, HP_ITEM, 2).unwrap();
        assert_eq!(effects, [ItemEffect::CurHp { hp: 600.0 }]);
        assert_eq!(count(&harness.world, harness.player, HP_ITEM), 0);
    }

    #[test]
    fn a_buff_dish_is_refused_and_kept_until_server_buffs_exist() {
        let mut harness = holding(&[(BUFF_DISH, 1)]);
        let refused = try_use(&mut harness, BUFF_DISH, 1);
        assert_eq!(refused.unwrap_err(), Retcode::ITEM_NOT_USABLE);
        assert_eq!(count(&harness.world, harness.player, BUFF_DISH), 1);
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
        let used = PlayerEventKind::ItemUsed {
            item: CLAIMABLE,
            count: 1,
        };
        assert!(harness.events().contains(&used));
    }

    #[test]
    fn fragile_resin_adds_its_resin_times_the_count_unless_resin_is_full() {
        let mut harness = holding(&[(FRAGILE_RESIN, 3)]);
        try_use(&mut harness, FRAGILE_RESIN, 2).unwrap();
        assert_eq!(count(&harness.world, harness.player, ItemId(106)), 120);

        let player = harness.player;
        let resin = ItemCount {
            item: ItemId(106),
            count: 2000 - 120,
        };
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
    fn a_chest_material_rolls_its_drop_once_per_use() {
        let mut harness = holding(&[(LOOT_CHEST, 3)]);
        try_use(&mut harness, LOOT_CHEST, 3).unwrap();
        assert_eq!(count(&harness.world, harness.player, ORE), 6);
        assert_eq!(count(&harness.world, harness.player, LOOT_CHEST), 0);
    }
}
