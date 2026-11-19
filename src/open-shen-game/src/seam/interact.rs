//! `GadgetInteractReq`: world-gadget's plan, player-core's cost and bag check, then the act.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{
    ActionReason, Cost, check_cost, check_grant, check_loose, classify, flush_item_notifies, grant,
    pay,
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
    // Official chest, gather and env animal comps add the items before the die event.
    if !items.is_empty() {
        grant(world, player, &items, reason);
    }
    flush_item_notifies(world, player);
    interact::apply(world, plan);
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
    if matches!(
        kind,
        InteractKind::Gather | InteractKind::EnvAnimal | InteractKind::GadgetEnvAnimal
    ) {
        check_grant(world, player, items, reason)
    } else {
        check_loose(world, player, items, reason)
    }
}

/// Official reward reasons (`ChestComp`, `GatherComp`, both env animal comps), not the cost's.
const fn reward_reason(kind: InteractKind) -> ActionReasonType {
    match kind {
        InteractKind::OpenChest => ActionReasonType::OPEN_CHEST,
        InteractKind::Gather => ActionReasonType::GATHER,
        InteractKind::None => ActionReasonType::GADGET_INTERACT,
        InteractKind::EnvAnimal => ActionReasonType::MONSTER_ENV_ANIMAL,
        InteractKind::GadgetEnvAnimal => ActionReasonType::GADGET_ENV_ANIMAL,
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

    use open_shen_ecs::prelude::{Outbox, SignalQueue, spawn_player};
    use open_shen_player_core::item::BagLimits;
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::GadgetBornType;
    use open_shen_resources::{
        CountRange, DropEntry, DropRow, DropTables, FurnitureRow, ItemTables, MaterialRow,
        ReliquaryMainPropRow, ReliquaryRow, ResourcePack, Table, WeaponTables,
    };
    use open_shen_types::{DropId, FightProp, GadgetId, ItemId, ItemType, Uid};
    use open_shen_world_gadget::gather::Gather;
    use open_shen_world_gadget::interact::{InteractEffect, ItemLimit};
    use open_shen_world_gadget::{Gadget, GadgetType};
    use open_shen_world_scene::entity::Transform;

    use super::*;

    const ORE: ItemId = ItemId(104_011);
    const RELIC: ItemId = ItemId(71_514);
    /// Its main props carry no weight, so it cannot be rolled.
    const UNROLLABLE_RELIC: ItemId = ItemId(71_524);
    const CHAIR: ItemId = ItemId(371_101);
    const ONE_PER_STACK: ItemId = ItemId(101_201);
    const LEVEL_30_CHEST: DropId = DropId(9_000_000);
    const RARELY_A_RELIC: DropId = DropId(9_000_001);
    const RARELY_A_CHAIR: DropId = DropId(9_000_002);
    const RARELY_AN_UNROLLABLE_RELIC: DropId = DropId(9_000_003);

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
        let relic = |id, main_prop_depot_id| ReliquaryRow {
            id,
            main_prop_depot_id,
            ..ReliquaryRow::default()
        };
        let relics = vec![relic(RELIC, 9000), relic(UNROLLABLE_RELIC, 9001)];
        let main_prop = |id, prop_depot_id, weight| ReliquaryMainPropRow {
            id,
            prop_depot_id,
            prop_type: FightProp::Hp,
            weight,
        };
        let main_props = vec![main_prop(90001, 9000, 1), main_prop(90011, 9001, 0)];
        let chair = FurnitureRow {
            id: CHAIR,
            ..FurnitureRow::default()
        };
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![ore, one_per_stack]).unwrap(),
            reliquaries: Table::from_rows("reliquaries", relics).unwrap(),
            furniture: Table::from_rows("furniture", vec![chair]).unwrap(),
            reliquary_main_props: Table::from_rows("main props", main_props).unwrap(),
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
        let rarely_an_unrollable_relic = DropRow {
            id: RARELY_AN_UNROLLABLE_RELIC,
            entries: vec![
                DropEntry {
                    id: ORE.0,
                    count: CountRange::Fixed(1),
                    weight: 9_999,
                },
                DropEntry {
                    id: UNROLLABLE_RELIC.0,
                    count: CountRange::Fixed(1),
                    weight: 1,
                },
            ],
            random_type: 0,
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
            drops: Table::from_rows(
                "drops",
                vec![
                    chest,
                    rarely_a_relic,
                    rarely_a_chair,
                    rarely_an_unrollable_relic,
                ],
            )
            .unwrap(),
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

    fn rare_drop(drop: DropId) -> InteractReward {
        InteractReward::Drop {
            drop,
            count: 1,
            owner_items: ItemLimit::Chest,
        }
    }

    #[test]
    fn a_drop_that_can_reach_an_item_this_server_cannot_grant_refuses_whatever_the_draw() {
        let reward = rare_drop(RARELY_AN_UNROLLABLE_RELIC);
        for seed in 0..32 {
            let (mut world, player) = world_at(1);
            world.insert_resource(WorldRng::from_seed(seed));
            assert_eq!(
                reward_items(&mut world, player, &reward),
                Err(Retcode::GADGET_INTERACT_COND_NOT_MEET),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn a_drop_that_can_reach_an_artifact_or_furniture_rolls() {
        for drop in [RARELY_A_RELIC, RARELY_A_CHAIR] {
            let (mut world, player) = world_at(1);
            let rolled = reward_items(&mut world, player, &rare_drop(drop)).unwrap();
            assert!(!rolled.is_empty(), "drop {drop}");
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
            (
                InteractKind::GadgetEnvAnimal,
                Err(Retcode::ITEM_EXCEED_LIMIT),
            ),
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
        assert_eq!(
            reward_reason(InteractKind::GadgetEnvAnimal),
            ActionReasonType::GADGET_ENV_ANIMAL
        );
    }

    #[test]
    fn a_gathers_item_notifies_go_out_before_the_points_drop_hint() {
        let (mut world, _) = world_at(1);
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        let uid = Uid(100_000_001);
        let player = spawn_player(&mut world, uid).unwrap();
        let gather = Gather {
            point_type: 1,
            item: ORE,
            forbid_guest: false,
            born: GadgetBornType::NONE,
        };
        let gadget = Gadget {
            gadget_id: GadgetId(70_590_004),
            kind: GadgetType::GatherObject,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };
        let point = world.spawn((gather, gadget, Transform::default())).id();
        let plan = InteractPlan {
            uid,
            gadget: point,
            gadget_id: GadgetId(70_590_004),
            kind: InteractKind::Gather,
            op: InteractOp::Finish,
            cost: None,
            reward: InteractReward::Items {
                items: vec![ItemCount {
                    item: ORE,
                    count: 1,
                }],
                limit: ItemLimit::Gather,
            },
            effect: InteractEffect::Gather,
        };

        assert_eq!(act(&mut world, player, plan), Ok(()));

        let sent: Vec<_> = world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet.kind())
            .collect();
        let expected = [
            MessageKind::StoreItemChangeNotify,
            MessageKind::ItemAddHintNotify,
            MessageKind::DropHintNotify,
        ];
        assert_eq!(sent, expected);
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
