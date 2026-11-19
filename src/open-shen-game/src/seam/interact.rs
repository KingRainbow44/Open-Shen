//! `GadgetInteractReq`: world-gadget's plan, player-core's cost and bag check, then the act.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{
    ActionReason, Cost, check_cost, check_grant, check_loose, classify, grant, pay,
};
use open_shen_proto::game::{
    ActionReasonType, GadgetInteractReq, GadgetInteractRsp, InteractType, Retcode,
};
use open_shen_resources::drop;
use open_shen_types::{EntityId, ItemCount};
use open_shen_world_gadget::interact::{
    self, InteractKind, InteractOp, InteractPlan, InteractReward,
};
use tracing::warn;

const COST_REASON: ActionReasonType = ActionReasonType::GADGET_INTERACT;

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

/// A full bag answers before `apply`, so a chest stays closed until there is room.
fn act(world: &mut World, player: Entity, plan: InteractPlan) -> Result<(), Retcode> {
    let token = match &plan.cost {
        Some(cost) => Some(check_cost(
            world,
            player,
            &Cost(cost.items.clone()),
            COST_REASON,
        )?),
        None => None,
    };
    let items = reward_items(world, player, &plan.reward)?;
    let reason = ActionReason::new(reward_reason(plan.kind));
    check_reward(world, player, plan.kind, &items, reason)?;
    if let Some(token) = token {
        pay(world, token);
    }
    interact::apply(world, plan);
    if !items.is_empty() {
        grant(world, player, &items, reason);
    }
    Ok(())
}

/// Official `GatherComp` and env animals check strictly; chests take the loose check (human).
fn check_reward(
    world: &mut World,
    player: Entity,
    kind: InteractKind,
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    if matches!(kind, InteractKind::Gather | InteractKind::EnvAnimal) {
        check_grant(world, player, items, reason)
    } else {
        check_loose(world, player, items, reason)
    }
}

/// Official reward reasons (`ChestComp`, `GatherComp`, `MonsterEnvAnimalComp`), not the cost's.
const fn reward_reason(kind: InteractKind) -> ActionReasonType {
    match kind {
        InteractKind::OpenChest => ActionReasonType::OPEN_CHEST,
        InteractKind::Gather => ActionReasonType::GATHER,
        InteractKind::None => ActionReasonType::GADGET_INTERACT,
        InteractKind::EnvAnimal => ActionReasonType::MONSTER_ENV_ANIMAL,
    }
}

/// Rolled at the player's level; ungrantable loot refuses first, so a retry can't dodge it.
fn reward_items(
    world: &mut World,
    player: Entity,
    reward: &InteractReward,
) -> Result<Vec<ItemCount>, Retcode> {
    let (drop, count) = match reward {
        InteractReward::None => return Ok(Vec::new()),
        InteractReward::Items { items, .. } => return Ok(items.clone()),
        InteractReward::Drop { drop, count, .. } => (*drop, *count),
    };
    let data = world.resource::<GameData>().0.clone();
    let mut reachable = drop::reachable_items(&data, drop).into_iter();
    if reachable.any(|item| classify(&data, item).is_none()) {
        return Err(Retcode::GADGET_INTERACT_COND_NOT_MEET);
    }
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let mut rng = world.resource_mut::<WorldRng>();
    drop::roll(&data, drop, count, level, &mut |bound| rng.below(bound)).map_err(|error| {
        warn!("{error}, the interaction is refused");
        Retcode::FAIL
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::item::BagLimits;
    use open_shen_resources::{
        CountRange, DropEntry, DropRow, DropTables, FurnitureRow, ItemTables, MaterialRow,
        ReliquaryRow, ResourcePack, Table, WeaponTables,
    };
    use open_shen_types::{DropId, ItemId, ItemType};
    use open_shen_world_gadget::interact::ItemLimit;

    use super::*;

    const ORE: ItemId = ItemId(104_011);
    const RELIC: ItemId = ItemId(71_514);
    const CHAIR: ItemId = ItemId(371_101);
    const ONE_PER_STACK: ItemId = ItemId(101_201);
    const LEVEL_30_CHEST: DropId = DropId(9_000_000);
    const RARELY_A_RELIC: DropId = DropId(9_000_001);
    const RARELY_A_CHAIR: DropId = DropId(9_000_002);

    fn world_at(level: u32) -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let ore = MaterialRow {
            id: ORE,
            item_type: ItemType::Material,
            stack_limit: 99_999,
            use_on_gain: false,
        };
        let one_per_stack = MaterialRow {
            id: ONE_PER_STACK,
            item_type: ItemType::Material,
            stack_limit: 1,
            use_on_gain: false,
        };
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![ore, one_per_stack]).unwrap(),
            reliquaries: Table::from_rows("reliquaries", vec![ReliquaryRow { id: RELIC }]).unwrap(),
            furniture: Table::from_rows("furniture", vec![FurnitureRow { id: CHAIR }]).unwrap(),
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
        let rarely_a_relic = DropRow {
            id: RARELY_A_RELIC,
            random_type: 0,
            entries: vec![
                DropEntry {
                    id: ORE.0,
                    count: CountRange::Fixed(1),
                    weight: 9_999,
                },
                DropEntry {
                    id: RELIC.0,
                    count: CountRange::Fixed(1),
                    weight: 1,
                },
            ],
            ..DropRow::default()
        };
        let rarely_a_chair = DropRow {
            id: RARELY_A_CHAIR,
            random_type: 1,
            entries: vec![
                DropEntry {
                    id: ORE.0,
                    count: CountRange::Fixed(1),
                    weight: 10_000,
                },
                DropEntry {
                    id: CHAIR.0,
                    count: CountRange::Fixed(1),
                    weight: 1,
                },
            ],
            ..DropRow::default()
        };
        pack.set_drops(DropTables {
            drops: Table::from_rows("drops", vec![chest, rarely_a_relic, rarely_a_chair]).unwrap(),
            ..DropTables::default()
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(WorldRng::from_seed(7));
        world.insert_resource(BagLimits::default());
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
        let rolled = reward_items(&mut world, player, &drop_reward(3)).unwrap();
        assert_eq!(
            rolled,
            [ItemCount {
                item: ORE,
                count: 6
            }]
        );

        let (mut world, player) = world_at(29);
        let below_level = reward_items(&mut world, player, &drop_reward(1));
        assert_eq!(below_level, Ok(Vec::new()));
    }

    #[test]
    fn a_failed_roll_refuses_with_fail_instead_of_opening_empty() {
        let (mut world, player) = world_at(30);
        let missing = InteractReward::Drop {
            drop: DropId(404),
            count: 1,
            owner_items: ItemLimit::Chest,
        };
        assert_eq!(
            reward_items(&mut world, player, &missing),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_drop_that_can_reach_an_item_this_server_cannot_grant_refuses_whatever_the_draw() {
        for drop in [RARELY_A_RELIC, RARELY_A_CHAIR] {
            let reward = InteractReward::Drop {
                drop,
                count: 1,
                owner_items: ItemLimit::Chest,
            };
            for seed in 0..32 {
                let (mut world, player) = world_at(1);
                world.insert_resource(WorldRng::from_seed(seed));
                assert_eq!(
                    reward_items(&mut world, player, &reward),
                    Err(Retcode::GADGET_INTERACT_COND_NOT_MEET),
                    "drop {drop}, seed {seed}"
                );
            }
        }
    }

    #[test]
    fn gathering_or_catching_past_a_stack_limit_refuses_where_a_chest_takes_it() {
        let items = [ItemCount {
            item: ONE_PER_STACK,
            count: 2,
        }];
        let (mut world, player) = world_at(1);
        for (kind, checked) in [
            (InteractKind::Gather, Err(Retcode::ITEM_EXCEED_LIMIT)),
            (InteractKind::EnvAnimal, Err(Retcode::ITEM_EXCEED_LIMIT)),
            (InteractKind::OpenChest, Ok(())),
            (InteractKind::None, Ok(())),
        ] {
            let reason = ActionReason::new(reward_reason(kind));
            assert_eq!(
                check_reward(&mut world, player, kind, &items, reason),
                checked,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn chests_gathering_and_env_animals_grant_under_the_official_reasons() {
        assert_eq!(
            reward_reason(InteractKind::OpenChest),
            ActionReasonType::OPEN_CHEST
        );
        assert_eq!(
            reward_reason(InteractKind::Gather),
            ActionReasonType::GATHER
        );
        assert_eq!(
            reward_reason(InteractKind::None),
            ActionReasonType::GADGET_INTERACT
        );
        assert_eq!(
            reward_reason(InteractKind::EnvAnimal),
            ActionReasonType::MONSTER_ENV_ANIMAL
        );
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
        assert_eq!(reward_items(&mut world, player, &reward), Ok(items));
        let none = reward_items(&mut world, player, &InteractReward::None);
        assert_eq!(none, Ok(Vec::new()));
    }
}
