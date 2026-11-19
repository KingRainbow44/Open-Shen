//! `GadgetInteractReq`: world-gadget's plan, player-core's cost and bag check, then the act.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{ActionReason, Cost, check_cost, check_loose, grant, pay};
use open_shen_proto::game::{
    ActionReasonType, GadgetInteractReq, GadgetInteractRsp, InteractType, Retcode,
};
use open_shen_resources::drop;
use open_shen_types::{EntityId, ItemCount};
use open_shen_world_gadget::interact::{self, InteractOp, InteractPlan, InteractReward};

const REASON: ActionReasonType = ActionReasonType::GADGET_INTERACT;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(gadget_interact);
}

fn gadget_interact(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GadgetInteractReq,
) -> GadgetInteractRsp {
    let id = EntityId::from_raw(req.gadget_entity_id);
    let planned = interact::plan(world, ctx.player, id, InteractOp::from_proto(req.op_type));
    interact::record_distance(world, ctx.player, id);
    let (retcode, interact_type) = match planned {
        Ok(plan) => {
            let interact_type = plan.kind.code();
            let retcode = act(world, ctx.player, plan).err().unwrap_or(Retcode::SUCC);
            (retcode, interact_type)
        }
        Err(retcode) => (retcode, InteractType::NONE),
    };
    GadgetInteractRsp {
        gadget_entity_id: req.gadget_entity_id,
        interact_type,
        gadget_id: req.gadget_id,
        retcode: retcode.0,
        op_type: req.op_type,
        ..GadgetInteractRsp::default()
    }
}

/// A full bag answers before `apply`, so a chest stays closed until there is room (human, 048).
fn act(world: &mut World, player: Entity, plan: InteractPlan) -> Result<(), Retcode> {
    let token = match &plan.cost {
        Some(cost) => Some(check_cost(
            world,
            player,
            &Cost(cost.items.clone()),
            REASON,
        )?),
        None => None,
    };
    let items = reward_items(world, player, &plan.reward);
    check_loose(world, player, &items, ActionReason::new(REASON))?;
    if let Some(token) = token {
        pay(world, token);
    }
    interact::apply(world, plan);
    if !items.is_empty() {
        grant(world, player, &items, ActionReason::new(REASON));
    }
    Ok(())
}

/// A drop is rolled at the interacting player's level; the roll only advances `WorldRng`.
fn reward_items(world: &mut World, player: Entity, reward: &InteractReward) -> Vec<ItemCount> {
    let (drop, count) = match reward {
        InteractReward::None => return Vec::new(),
        InteractReward::Items { items, .. } => return items.clone(),
        InteractReward::Drop { drop, count, .. } => (*drop, *count),
    };
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let mut rng = world.resource_mut::<WorldRng>();
    drop::roll(&data, drop, count, level, &mut |bound| rng.below(bound))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{
        CountRange, DropEntry, DropRow, DropTables, ItemTables, MaterialRow, ResourcePack, Table,
        WeaponTables,
    };
    use open_shen_types::{DropId, ItemId, ItemType};
    use open_shen_world_gadget::interact::ItemLimit;

    use super::*;

    const ORE: ItemId = ItemId(104_011);
    const LEVEL_30_CHEST: DropId = DropId(9_000_000);

    fn world_at(level: u32) -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let ore = MaterialRow {
            id: ORE,
            item_type: ItemType::Material,
            stack_limit: 99_999,
            use_on_gain: false,
        };
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![ore]).unwrap(),
            ..ItemTables::default()
        });
        pack.set_weapon(WeaponTables::default());
        let chest = DropRow {
            id: LEVEL_30_CHEST,
            random_type: 1,
            min_level: 30,
            entries: vec![DropEntry {
                id: ORE.0,
                count: CountRange::Fixed(2),
                weight: 10_000,
            }],
            ..DropRow::default()
        };
        pack.set_drop(DropTables {
            drops: Table::from_rows("drops", vec![chest]).unwrap(),
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(WorldRng::from_seed(7));
        let player = world.spawn(PlayerLevel(level)).id();
        (world, player)
    }

    fn drop_reward(count: u32) -> InteractReward {
        InteractReward::Drop {
            drop: LEVEL_30_CHEST,
            count,
            owner_items: ItemLimit::Chest,
        }
    }

    #[test]
    fn a_drop_reward_rolls_its_count_at_the_interacting_players_level() {
        let (mut world, player) = world_at(30);
        let rolled = reward_items(&mut world, player, &drop_reward(3));
        assert_eq!(
            rolled,
            [ItemCount {
                item: ORE,
                count: 6
            }]
        );

        let (mut world, player) = world_at(29);
        assert!(reward_items(&mut world, player, &drop_reward(1)).is_empty());
    }

    #[test]
    fn an_item_reward_is_granted_as_planned_and_none_grants_nothing() {
        let (mut world, player) = world_at(1);
        let items = vec![ItemCount {
            item: ORE,
            count: 1,
        }];
        let reward = InteractReward::Items {
            items: items.clone(),
            limit: ItemLimit::Gather,
        };
        assert_eq!(reward_items(&mut world, player, &reward), items);
        assert!(reward_items(&mut world, player, &InteractReward::None).is_empty());
    }
}
