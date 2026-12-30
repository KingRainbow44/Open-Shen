//! `GadgetInteractReq`: world-gadget's plan, player-core's cost and bag check, then the act.

use std::slice;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state;
use open_shen_player_core::basic::resin::{self, OPEN_STATE_RESIN};
use open_shen_player_core::dungeon_records::{
    WeeklyBossCost, WeeklyBossRules, boss_chest_takes, count_boss_chest_take,
    count_dungeon_boss_chest_take, count_weekly_discount, discount_info, dungeon_boss_chest_full,
    is_weekly_boss_chest, weekly_boss_cost,
};
use open_shen_player_core::item::{
    ActionReason, Cost, CostToken, GrantReport, auto_pick_drop_info, check_and_record_output_count,
    check_and_record_reward, check_cost, check_grant, check_loose, classify, flush_item_notifies,
    grant, grant_with_stack_limit, pay, roll_drop,
};
use open_shen_player_core::scene_progress::chain_buff;
use open_shen_proto::game::{
    ActionReasonType, DropHintNotify, GadgetInteractReq, GadgetInteractRsp, InteractType,
    ResinCostType, Retcode, SceneEntityInfo, scene_entity_info, scene_gadget_info,
};
use open_shen_resources::{ResourcePack, drop, reward};
use open_shen_types::{
    DropId, DungeonId, EntityId, ItemCount, ItemId, ItemLimitType, RewardId, Uid, Vec3,
};
use open_shen_world_combat::{BuffId, add_team_buff};
use open_shen_world_dungeon::settle::statue;
use open_shen_world_gadget::Interactable;
use open_shen_world_gadget::chest::Chest;
use open_shen_world_gadget::chest::blossom;
use open_shen_world_gadget::chest::boss::{self, BossChestClaim};
use open_shen_world_gadget::interact::ui::UiInteract;
use open_shen_world_gadget::interact::{
    self, InteractKind, InteractOp, InteractPlan, InteractReward, ItemLimit, deshret_obelisk,
};
use open_shen_world_gadget::loot::reward::{self as general_reward, ClaimCost, GeneralRewardPlan};
use open_shen_world_gadget::loot::trifle::{
    self, DropConfig, DropOrigin, Landed, Landing, Trifle, bag_items, drop_origin, landing,
    split_drops,
};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::SceneRoot;
use tracing::{debug, warn};

const COST_REASON: ActionReasonType = ActionReasonType::GADGET_INTERACT;
const STATUE_REASON: ActionReasonType = ActionReasonType::DUNGEON_STATUE_DROP;
const STATUE_ITEM_LIMIT: ItemLimitType = ItemLimitType::NORMAL_DUNGEON;
const BLOSSOM_REASON: ActionReasonType = ActionReasonType::OPEN_BLOSSOM_CHEST;
const GENERAL_REWARD_REASON: ActionReasonType = ActionReasonType::TAKE_GENERAL_REWARD;
const BOSS_CHEST_REASON: ActionReasonType = ActionReasonType::OPEN_WORLD_BOSS_CHEST;
const ORIGINAL_RESIN: ItemId = ItemId(106);

/// LunaRite and Treasure Seelie coins, virtual items `classify` refuses.
const ACTIVITY_COINS: [ItemId; 2] = [ItemId(131), ItemId(145)];

pub(super) fn register(r: &mut Registrar) {
    r.on_request(gadget_interact);
    r.init_world(|world, _| {
        world
            .resource_mut::<InfoHooks>()
            .entity
            .push(boss_chest_discounts);
    });
}

fn gadget_interact(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GadgetInteractReq,
) -> GadgetInteractRsp {
    let id = EntityId::from_raw(req.gadget_entity_id);
    let op = InteractOp::from_proto(req.op_type);
    let (retcode, interact_type) = interact_with(world, ctx.player, &req, id, op);

    GadgetInteractRsp {
        gadget_entity_id: req.gadget_entity_id,
        interact_type,
        gadget_id: req.gadget_id,
        retcode: retcode.0,
        op_type: req.op_type,
        ..GadgetInteractRsp::default()
    }
}

/// Hands the interact to the first gadget kind that owns the entity, else to the generic plan.
fn interact_with(
    world: &mut World,
    player: Entity,
    req: &GadgetInteractReq,
    id: EntityId,
    op: InteractOp,
) -> (Retcode, InteractType) {
    if let Some(gadget) = statue_at(world, player, id) {
        let (cost_type, times) = (req.resin_cost_type, req.claim_times);
        return claim_in_reach(world, player, id, InteractType::OPEN_STATUE, |world| {
            claim_statue(world, player, gadget, op, cost_type, times)
        });
    }

    if let Some(gadget) = blossom_chest_at(world, player, id) {
        let (cost_type, times) = (req.resin_cost_type, req.claim_times);
        return claim_in_reach(world, player, id, InteractType::OPEN_CHEST, |world| {
            claim_blossom_chest(world, player, gadget, op, cost_type, times)
        });
    }

    if let Some(gadget) = boss_chest_at(world, player, id) {
        return claim_in_reach(world, player, id, InteractType::OPEN_CHEST, |world| {
            claim_boss_chest(world, player, gadget, op)
        });
    }

    #[cfg(feature = "world-play")]
    if let Some(gadget) = super::play::mp_battle::reward_gadget_at(world, player, id) {
        return claim_in_reach(world, player, id, InteractType::MP_PLAY_REWARD, |world| {
            let start_only = op == InteractOp::Start;
            super::play::mp_battle::take_reward(world, player, gadget, start_only)
        });
    }

    if let Some(gadget) = general_reward_at(world, player, id) {
        return claim_in_reach(world, player, id, InteractType::GENERAL_REWARD, |world| {
            take_general_reward(world, player, gadget, op, req.resin_cost_type)
        });
    }

    if let Some(gadget) = ui_interact_at(world, player, id) {
        return claim_in_reach(world, player, id, InteractType::UI_INTERACT, |world| {
            interact::ui::select(world, player, gadget, req.ui_interact_id)
        });
    }

    let planned = interact::plan(world, player, id, op);
    interact::record_distance(world, player, id);
    match planned {
        Ok(plan) => {
            let interact_type = plan.kind.code();
            let retcode = act(world, player, plan).err().unwrap_or(Retcode::SUCC);
            (retcode, interact_type)
        }
        Err(retcode) => (retcode, InteractType::NONE),
    }
}

/// A gadget out of sight or reach answers `NONE` before its claim runs.
fn claim_in_reach<T>(
    world: &mut World,
    player: Entity,
    id: EntityId,
    interact_type: InteractType,
    claim: impl FnOnce(&mut World) -> Result<T, Retcode>,
) -> (Retcode, InteractType) {
    interact::record_distance(world, player, id);
    match interact::reachable(world, player, id) {
        Ok(_) => (claim(world).err().unwrap_or(Retcode::SUCC), interact_type),
        Err(retcode) => (retcode, InteractType::NONE),
    }
}

fn check_enabled(world: &World, gadget: Entity) -> Result<(), Retcode> {
    let enabled = world
        .get::<Interactable>(gadget)
        .is_some_and(|interact| interact.is_enabled());
    if !enabled {
        return Err(Retcode::GADGET_NOT_INTERACTIVE);
    }

    Ok(())
}

/// Claims a blossom chest's reward, the roll going straight to the bag.
fn claim_blossom_chest(
    world: &mut World,
    player: Entity,
    gadget: Entity,
    op: InteractOp,
    cost_type: ResinCostType,
    times: u32,
) -> Result<(), Retcode> {
    check_enabled(world, gadget)?;
    blossom::check(world, player, gadget)?;
    if !is_open(world, player, OPEN_STATE_RESIN) {
        open_state::set(world, player, OPEN_STATE_RESIN, 1);
    }

    let plan = blossom::plan(world, player, gadget, cost_type, times)?;
    let payment = blossom_payment(world, player, plan.cost)?;
    let rolls = match cost_type {
        ResinCostType::OP_ACTIVITY => {
            op_activity_rolls(world, player, BonusOf::Blossom(plan.refresh_id))?
        }
        _ => Rolls::plain(plan.drop_count),
    };
    if op == InteractOp::Start {
        return Ok(());
    }

    let roll = InteractReward::Drop {
        drop: plan.drop,
        count: rolls.count,
        owner_items: ItemLimit::Blossom(plan.item_limit),
    };
    let items = reward_items(world, player, &roll)?;
    if items.is_empty() {
        return Err(Retcode::FAIL);
    }
    let reason = ActionReason::limited(BLOSSOM_REASON, roll.item_limit());
    check_loose(world, player, &items, reason)?;

    if let Some(payment) = payment {
        pay_claim(world, player, payment);
    }
    grant(world, player, &items, reason);
    flush_item_notifies(world, player);
    spend_op_bonus(world, player, rolls);
    spend_reunion_privilege(world, player, cost_type);
    blossom::apply(world, &plan);

    Ok(())
}

fn blossom_payment(
    world: &World,
    player: Entity,
    cost: Option<ClaimCost>,
) -> Result<Option<ClaimPayment>, Retcode> {
    let payment = match cost {
        // Condensed resin answers `RESIN_NOT_ENOUGH` too, where `check_cost` names the material.
        Some(ClaimCost::Items(cost)) => Some(ClaimPayment {
            token: check_cost(world, player, &Cost(vec![cost]), BLOSSOM_REASON)
                .map_err(|_| Retcode::RESIN_NOT_ENOUGH)?,
            purchase: false,
        }),
        Some(cost) => Some(check_claim_cost(world, player, cost, BLOSSOM_REASON)?),
        None => None,
    };

    Ok(payment)
}

/// A blossom chest in the player's scene.
fn blossom_chest_at(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, id).filter(|gadget| blossom::is_blossom_chest(world, *gadget))
}

/// Claims a boss chest with original resin only, the roll going straight to the bag.
fn claim_boss_chest(
    world: &mut World,
    player: Entity,
    gadget: Entity,
    op: InteractOp,
) -> Result<(), Retcode> {
    check_enabled(world, gadget)?;
    let claim = boss::check(world, player, gadget)?;

    take_boss_chest(world, player, &claim, op)
}

/// The claim after world-gadget's `check`: the take count and cost, then the roll and the take.
fn take_boss_chest(
    world: &mut World,
    player: Entity,
    claim: &BossChestClaim,
    op: InteractOp,
) -> Result<(), Retcode> {
    let cost = boss_chest_cost(world, player, claim)?;
    if !is_open(world, player, OPEN_STATE_RESIN) {
        open_state::set(world, player, OPEN_STATE_RESIN, 1);
    }

    let token = match cost.resin {
        0 => None,
        resin => {
            let line = ItemCount { item: ORIGINAL_RESIN, count: resin };
            let token = check_cost(world, player, &Cost(vec![line]), BOSS_CHEST_REASON)
                .map_err(|_| Retcode::RESIN_NOT_ENOUGH)?;
            Some(token)
        }
    };
    if op == InteractOp::Start {
        return Ok(());
    }

    let (drop, count) = claim.drop.ok_or(Retcode::FAIL)?;
    let roll = InteractReward::Drop {
        drop,
        count,
        owner_items: ItemLimit::Chest(claim.item_limit),
    };
    let items = reward_items(world, player, &roll)?;
    if items.is_empty() {
        return Err(Retcode::FAIL);
    }
    let reason = ActionReason::limited(BOSS_CHEST_REASON, roll.item_limit());
    check_loose(world, player, &items, reason)?;

    count_boss_take(world, player, claim);
    if let Some(token) = token {
        pay(world, token);
    }
    grant(world, player, &items, reason);
    if cost.discounted {
        count_weekly_discount(world, player);
    }
    flush_item_notifies(world, player);
    boss::apply(world, claim);

    Ok(())
}

fn count_boss_take(world: &mut World, player: Entity, claim: &BossChestClaim) {
    match claim.dungeon {
        Some(dungeon) => count_dungeon_boss_chest_take(world, player, dungeon),
        None => count_boss_chest_take(
            world,
            player,
            claim.scene_id,
            claim.group_id,
            claim.config_id,
        ),
    }
}

/// Refuses a chest whose week of takes is full, then applies the weekly boss discount.
fn boss_chest_cost(
    world: &World,
    player: Entity,
    claim: &BossChestClaim,
) -> Result<WeeklyBossCost, Retcode> {
    let (scene, group, config) = (claim.scene_id, claim.group_id, claim.config_id);
    let full = match claim.dungeon {
        Some(dungeon) => dungeon_boss_chest_full(world, player, dungeon),
        None => boss_chest_takes(world, player, scene, group, config) >= claim.take_num,
    };
    if full {
        return Err(Retcode::BOSS_CHEST_WEEK_NUM_LIMIT);
    }

    let rules = WeeklyBossRules::from_pack(&world.resource::<GameData>().0);
    if !is_weekly_boss_chest(&rules, claim.dungeon, scene, group) {
        return Ok(WeeklyBossCost { resin: claim.resin, discounted: false });
    }

    Ok(weekly_boss_cost(world, player, &rules, claim.resin))
}

/// A boss chest, in the player's scene.
fn boss_chest_at(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, id).filter(|gadget| boss::is_boss_chest(world, *gadget))
}

/// Fills `uid_discount_map` of a weekly boss chest for the qualified players in its scene.
fn boss_chest_discounts(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(scene_entity_info::Entity::Gadget(gadget)) = &mut info.entity else {
        return;
    };
    let Some(scene_gadget_info::Content::BossChest(chest_info)) = &mut gadget.content else {
        return;
    };
    let (Some(config), Some(from), Some(in_scene)) = (
        boss::config_of_gadget(world, entity),
        world.get::<FromGroup>(entity),
        world.get::<InScene>(entity),
    ) else {
        return;
    };

    let Some(scene_id) = world.get::<SceneRoot>(in_scene.scene).map(|root| root.id) else {
        return;
    };

    let rules = WeeklyBossRules::from_pack(&world.resource::<GameData>().0);
    let dungeon = boss::chest_dungeon(world, entity);
    if !is_weekly_boss_chest(&rules, dungeon, scene_id, from.group_id) {
        return;
    }

    let players = world.resource::<PlayerIndex>();
    for &uid in &chest_info.qualify_uid_list {
        let in_chest_scene = players.get(Uid(uid)).filter(|player| {
            world
                .get::<ScenePresence>(*player)
                .is_some_and(|presence| presence.scene == in_scene.scene)
        });
        if let Some(player) = in_chest_scene {
            let discount = discount_info(world, player, &rules, config.resin);
            chest_info.uid_discount_map.insert(uid, discount);
        }
    }
}

/// A gadget a script gave a general reward, in the player's scene.
fn general_reward_at(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, id)
        .filter(|gadget| general_reward::is_general_reward(world, *gadget))
}

/// A refused grant or drop charges nothing.
fn take_general_reward(
    world: &mut World,
    player: Entity,
    gadget: Entity,
    op: InteractOp,
    cost_type: ResinCostType,
) -> Result<(), Retcode> {
    check_enabled(world, gadget)?;
    let plan = general_reward::plan(world, player, gadget, cost_type)?;

    let token = match plan.cost {
        Some(cost) => Some(
            check_cost(world, player, &Cost(vec![cost]), GENERAL_REWARD_REASON)
                .map_err(|_| Retcode::RESIN_NOT_ENOUGH)?,
        ),
        None => None,
    };
    if op == InteractOp::Start {
        return Ok(());
    }

    pay_general_reward(world, player, &plan)?;
    if let Some(token) = token {
        pay(world, token);
    }
    flush_item_notifies(world, player);
    general_reward::apply(world, &plan);

    Ok(())
}

/// The reward id when there is no `drop_id`, else its rolls, then every `drop_map` drop.
fn pay_general_reward(
    world: &mut World,
    player: Entity,
    plan: &GeneralRewardPlan,
) -> Result<(), Retcode> {
    let reason = ActionReason::limited(GENERAL_REWARD_REASON, plan.item_limit);
    let drop = plan.drop.clone().unwrap_or_default();

    if drop.drop_id == 0 {
        grant_reward(world, player, plan.reward_id, reason)?;
    } else if drop.drop_num != 0 {
        let items = roll_reward_drop(world, player, plan, DropId(drop.drop_id), drop.drop_num)?;
        if plan.auto_pick && check_grant(world, player, &items, reason).is_ok() {
            grant(world, player, &items, reason);
        } else {
            drop_at(world, player, plan, &items, reason)?;
        }
    }

    for (&drop_id, &count) in drop.drop_map.iter().filter(|(_, count)| **count != 0) {
        let dropped = roll_reward_drop(world, player, plan, DropId(drop_id), count)
            .and_then(|items| drop_at(world, player, plan, &items, reason));
        if let Err(retcode) = dropped {
            warn!(
                "general reward {}: drop {drop_id} refused with {retcode:?}",
                plan.gadget
            );
        }
    }

    Ok(())
}

/// Checks, then grants the reward.
///
/// Id 0 means the gadget has neither a drop nor a reward.
fn grant_reward(
    world: &mut World,
    player: Entity,
    reward_id: RewardId,
    reason: ActionReason,
) -> Result<(), Retcode> {
    if reward_id == RewardId(0) {
        warn!("general reward with neither a drop nor a reward id pays nothing");
        return Ok(());
    }

    let data = world.resource::<GameData>().0.clone();
    let items = reward::items(&data, reward_id).map_err(|error| {
        warn!("{error}, the general reward take is refused");
        Retcode::FAIL
    })?;

    check_grant(world, player, &items, reason)?;
    if check_and_record_reward(world, player, reward_id, reason.item_limit) {
        grant(world, player, &items, reason);
    }

    Ok(())
}

fn roll_reward_drop(
    world: &mut World,
    player: Entity,
    plan: &GeneralRewardPlan,
    drop: DropId,
    count: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    let roll = InteractReward::Drop {
        drop,
        count,
        owner_items: ItemLimit::GeneralReward(plan.item_limit),
    };
    reward_items(world, player, &roll)
}

fn drop_at(
    world: &mut World,
    player: Entity,
    plan: &GeneralRewardPlan,
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    drop_at_gadget(world, player, (plan.gadget, plan.uid), items, reason)
}

/// Bag lines go in up to their stack room, the rest drop at the gadget.
pub(super) fn drop_at_gadget(
    world: &mut World,
    player: Entity,
    (gadget, uid): (Entity, Uid),
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let max_split_count = world.resource::<DropConfig>().max_split_count;
    let drops = split_drops(&data, items, max_split_count);
    check_loose(world, player, &bag_checked(&data, &drops), reason)?;

    for line in bag_items(&drops) {
        grant_with_stack_limit(world, player, slice::from_ref(&line), reason);
    }

    let origin = drop_origin(world, gadget, uid, reason.reason_type);
    if let Some(origin) = origin {
        let origin = DropOrigin { item_limit: reason.item_limit, ..origin };
        trifle::spawn_world_drops(world, &origin, &drops);
    }

    Ok(())
}

/// A dungeon's reward statue in the player's scene, which world-dungeon claims.
fn ui_interact_at(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, id).filter(|gadget| world.get::<UiInteract>(*gadget).is_some())
}

fn statue_at(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, id).filter(|gadget| statue::is_statue(world, *gadget))
}

/// Claims a statue's reward, the roll going straight to the bag, and a Start only checks.
fn claim_statue(
    world: &mut World,
    player: Entity,
    gadget: Entity,
    op: InteractOp,
    cost_type: ResinCostType,
    times: u32,
) -> Result<(), Retcode> {
    check_enabled(world, gadget)?;
    let plan = statue::plan(world, player, gadget, cost_type, times)?;
    let payment = check_claim_cost(world, player, plan.cost, STATUE_REASON)?;
    let rolls = statue_rolls(world, player, &plan, cost_type)?;
    if op == InteractOp::Start {
        return Ok(());
    }

    let items = statue_items(world, player, &plan, rolls)?;
    let reason = ActionReason::limited(STATUE_REASON, STATUE_ITEM_LIMIT);
    check_loose(world, player, &items, reason)?;

    pay_claim(world, player, payment);
    let report = grant(world, player, &items, reason);
    flush_item_notifies(world, player);
    spend_op_bonus(world, player, rolls);
    spend_reunion_privilege(world, player, cost_type);
    show_obtained(world, player, &report);
    statue::apply(world, &plan);

    Ok(())
}

/// The statue's drop rolls, which an op activity bonus can raise.
fn statue_rolls(
    world: &mut World,
    player: Entity,
    plan: &statue::StatuePlan,
    cost_type: ResinCostType,
) -> Result<Rolls, Retcode> {
    match cost_type {
        ResinCostType::OP_ACTIVITY => {
            op_activity_rolls(world, player, BonusOf::Statue(plan.dungeon_id))
        }
        _ => Ok(Rolls::plain(plan.drop_count)),
    }
}

/// Rolls the statue's drop, and refuses a roll that comes up empty.
fn statue_items(
    world: &mut World,
    player: Entity,
    plan: &statue::StatuePlan,
    rolls: Rolls,
) -> Result<Vec<ItemCount>, Retcode> {
    let roll = InteractReward::Drop {
        drop: plan.drop,
        count: rolls.count,
        owner_items: ItemLimit::None,
    };
    let items = reward_items(world, player, &roll)?;
    if items.is_empty() {
        return Err(Retcode::FAIL);
    }

    Ok(items)
}

/// Tells the claimer which items the claim put in the bag.
fn show_obtained(world: &mut World, player: Entity, report: &GrantReport) {
    let shown = auto_pick_drop_info(world, player, &report.obtained);
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), shown);
    }
}

/// A claim's drop rolls, and the op activity schedule whose bonus it spends.
#[derive(Clone, Copy)]
struct Rolls {
    count: u32,
    op_schedule: Option<u32>,
}

impl Rolls {
    fn plain(count: u32) -> Self {
        Self { count, op_schedule: None }
    }
}

/// What an op activity bonus claim takes its double drop for.
#[derive(Clone, Copy)]
enum BonusOf {
    Statue(DungeonId),
    Blossom(u32),
}

/// The roll count an op activity bonus gives, or one roll once past the double limit.
#[cfg(feature = "feature-activity")]
fn op_activity_rolls(world: &mut World, player: Entity, of: BonusOf) -> Result<Rolls, Retcode> {
    use open_shen_feature_activity::{OpBonusSource, over_double_limit, pick_op_bonus};

    let source = match of {
        BonusOf::Statue(dungeon_id) => OpBonusSource::Dungeon(dungeon_id),
        BonusOf::Blossom(refresh_id) => OpBonusSource::Blossom(refresh_id),
    };
    let bonus = pick_op_bonus(world, player, source).map_err(|code| Retcode(code.0))?;
    if over_double_limit(world, player, bonus) {
        let schedule_id = bonus.schedule_id;
        debug!("op activity bonus of schedule {schedule_id} past the double limit, one roll");
        return Ok(Rolls::plain(1));
    }

    Ok(Rolls {
        count: bonus.drop_count,
        op_schedule: Some(bonus.schedule_id),
    })
}

/// Without feature-activity no op activity opens.
///
/// A source no bonus covers still fails.
#[cfg(not(feature = "feature-activity"))]
fn op_activity_rolls(world: &mut World, _: Entity, of: BonusOf) -> Result<Rolls, Retcode> {
    let data = &world.resource::<GameData>().0;
    let covered = data
        .activity()
        .op_activity_bonuses
        .iter()
        .any(|row| match of {
            BonusOf::Statue(dungeon_id) => row.dungeons().contains(&dungeon_id),
            BonusOf::Blossom(refresh_id) => row.blossom_refreshes().contains(&refresh_id),
        });
    if !covered {
        return Err(Retcode::FAIL);
    }

    Err(Retcode::OP_ACTIVITY_NOT_OPEN)
}

#[cfg(feature = "feature-activity")]
fn interact_echo_shell(
    world: &mut World,
    player: Entity,
    plan: InteractPlan,
) -> Result<(), Retcode> {
    super::activity::echo_shell::interact(world, player, plan)
}

/// Without feature-activity no echo shell activity opens, so it answers `ACTIVITY_CLOSE`.
#[cfg(not(feature = "feature-activity"))]
fn interact_echo_shell(_: &mut World, _: Entity, _: InteractPlan) -> Result<(), Retcode> {
    Err(Retcode::ACTIVITY_CLOSE)
}

/// Counts the bonus use right after the claim's grant.
#[cfg(feature = "feature-activity")]
fn spend_op_bonus(world: &mut World, player: Entity, rolls: Rolls) {
    use open_shen_feature_activity::{OpBonus, use_op_bonus};
    if let Some(schedule_id) = rolls.op_schedule {
        let bonus = OpBonus { schedule_id, drop_count: rolls.count };
        use_op_bonus(world, player, bonus);
    }
}

#[cfg(not(feature = "feature-activity"))]
fn spend_op_bonus(_: &mut World, _: Entity, rolls: Rolls) {
    debug_assert!(rolls.op_schedule.is_none());
}

/// Counts the privilege use right after the claim's grant.
#[cfg(feature = "feature-reunion")]
fn spend_reunion_privilege(world: &mut World, player: Entity, cost_type: ResinCostType) {
    if cost_type != ResinCostType::REUNION_PRIVILEGE {
        return;
    }

    if !open_shen_feature_reunion::use_privilege(world, player) {
        warn!("reunion privilege claimed by {player} with no reunion running");
    }
}

/// Without feature-reunion no privilege read is installed, so no privilege claim gets here.
#[cfg(not(feature = "feature-reunion"))]
fn spend_reunion_privilege(_: &mut World, _: Entity, cost_type: ResinCostType) {
    debug_assert_ne!(cost_type, ResinCostType::REUNION_PRIVILEGE);
}

/// A checked claim cost.
///
/// A primogem claim also spends today's resin purchase.
pub(super) struct ClaimPayment {
    token: CostToken,
    purchase: bool,
}

/// Primogems cost today's resin purchase price, refused once the day's purchases are spent.
pub(super) fn check_claim_cost(
    world: &World,
    player: Entity,
    cost: ClaimCost,
    reason: ActionReasonType,
) -> Result<ClaimPayment, Retcode> {
    let (line, purchase) = match cost {
        ClaimCost::Items(line) => (line, false),
        ClaimCost::Primogems => (resin::purchase_price(world, player)?, true),
    };
    let token = check_cost(world, player, &Cost(vec![line]), reason)?;

    Ok(ClaimPayment { token, purchase })
}

pub(super) fn pay_claim(world: &mut World, player: Entity, payment: ClaimPayment) {
    pay(world, payment.token);
    if payment.purchase {
        resin::count_purchase(world, player);
    }
}

/// A full bag answers before `apply`, so a chest stays closed until there is room.
fn act(world: &mut World, player: Entity, plan: InteractPlan) -> Result<(), Retcode> {
    if plan.kind == InteractKind::EchoShell {
        return interact_echo_shell(world, player, plan);
    }

    if plan.kind == InteractKind::DeshretObelisk && plan.op == InteractOp::Finish {
        return deshret_obelisk::reveal(world, plan);
    }

    let token = match &plan.cost {
        Some(cost) => Some(check_cost(
            world,
            player,
            &Cost(cost.items.clone()),
            COST_REASON,
        )?),
        None => None,
    };
    if plan.op == InteractOp::Start {
        return Ok(());
    }

    let data = world.resource::<GameData>().0.clone();
    let roll = roll_act(world, player, &plan, &data)?;
    pay_act(world, player, &plan, token);
    deliver_act(world, player, plan, roll);

    Ok(())
}

/// What an act's reward rolled into, and the reason its items arrive under.
struct ActRoll {
    items: Vec<ItemCount>,
    drops: Vec<Landed>,
    kept: Vec<Landed>,
    reason: ActionReason,
    reason_type: ActionReasonType,
}

/// Rolls the reward and checks the bag takes it, before anything is paid.
fn roll_act(
    world: &mut World,
    player: Entity,
    plan: &InteractPlan,
    data: &ResourcePack,
) -> Result<ActRoll, Retcode> {
    let items = reward_items(world, player, &plan.reward)?;
    let picked = world.get::<Trifle>(plan.gadget).copied();
    let reason_type = picked.map_or(reward_reason(plan.kind), |trifle| trifle.reason);
    let reason = ActionReason::limited(reason_type, plan.reward.item_limit());

    let drops = land(data, plan.kind, &items, world.resource::<DropConfig>());
    let kept = kept(data, plan.kind, &drops);
    check_reward(world, player, plan.kind, &bag_checked(data, &kept), reason)?;

    // Gather and env animals also count the output under the limit type itself.
    let self_counted = [
        InteractKind::Gather,
        InteractKind::EnvAnimal,
        InteractKind::GadgetEnvAnimal,
    ];
    if self_counted.contains(&plan.kind)
        && !check_and_record_output_count(world, player, reason.item_limit)
    {
        return Err(Retcode::FAIL);
    }

    Ok(ActRoll { items, drops, kept, reason, reason_type })
}

/// Pays the cost and applies the chain buff.
fn pay_act(world: &mut World, player: Entity, plan: &InteractPlan, token: Option<CostToken>) {
    if let Some(token) = token {
        pay(world, token);
    }

    if let Some(chain_id) = plan.chain_buff {
        grant_chain_buff(world, player, chain_id);
    }
}

/// Grants the items, shows the drops and applies the interaction.
fn deliver_act(world: &mut World, player: Entity, plan: InteractPlan, roll: ActRoll) {
    let ActRoll { items, drops, kept, reason, reason_type } = roll;
    if plan.kind == InteractKind::OpenChest
        && auto_picked(world, player, plan.gadget, &items, reason)
    {
        grant(world, player, &items, reason);
        flush_item_notifies(world, player);
        interact::apply(world, plan);
        return;
    }

    // The items are added before the gadget dies.
    let bag = bag_items(&kept);
    if !bag.is_empty() {
        grant_bag(world, player, plan.kind, &bag, reason);
    }

    flush_item_notifies(world, player);

    show_drops(world, &plan, &drops, reason, reason_type);
    interact::apply(world, plan);
}

/// Sends the drop hints, then lands a chest's ground drops.
fn show_drops(
    world: &mut World,
    plan: &InteractPlan,
    drops: &[Landed],
    reason: ActionReason,
    reason_type: ActionReasonType,
) {
    let hint_at = world.get::<Transform>(plan.gadget).map(|at| at.pos);
    if let (Some(at), true) = (hint_at, hints(plan.kind)) {
        send_drop_hints(world, plan.uid, at, &bag_items(drops));
    }

    if plan.kind == InteractKind::OpenChest
        && let Some(origin) = drop_origin(world, plan.gadget, plan.uid, reason_type)
    {
        let origin = DropOrigin { item_limit: reason.item_limit, ..origin };
        trifle::spawn_world_drops(world, &origin, drops);
    }
}

/// The scene owner's level picks the buff, so a guest gets the host's, not its own.
fn grant_chain_buff(world: &mut World, player: Entity, chain_id: u32) {
    let owner_uid = world.resource::<WorldOwner>().uid;
    let Some(owner) = world.resource::<PlayerIndex>().get(owner_uid) else {
        debug!("chain {chain_id} buff skipped, owner {owner_uid} not in the world");
        return;
    };

    let Some(buff) = chain_buff(world, owner, chain_id) else {
        debug!("chain {chain_id} grants no buff at its owner's level");
        return;
    };

    if let Err(error) = add_team_buff(world, player, BuffId(buff), 0) {
        debug!("chain {chain_id} buff {buff} not added: {error}");
    }
}

/// A chest adds each bag line alone, cut at its stack limit.
fn grant_bag(
    world: &mut World,
    player: Entity,
    kind: InteractKind,
    bag: &[ItemCount],
    reason: ActionReason,
) {
    if kind != InteractKind::OpenChest {
        grant(world, player, bag, reason);
        return;
    }

    for line in bag {
        grant_with_stack_limit(world, player, slice::from_ref(line), reason);
    }
}

/// An auto pick chest skips the ground drop for the whole roll when the strict check passes.
fn auto_picked(
    world: &mut World,
    player: Entity,
    gadget: Entity,
    items: &[ItemCount],
    reason: ActionReason,
) -> bool {
    let auto_pick = world
        .get::<Chest>(gadget)
        .is_some_and(|chest| chest.auto_pick);
    auto_pick && check_grant(world, player, items, reason).is_ok()
}

/// Splits a chest roll into ground and bag drops, and sends any other reward to the bag.
fn land(
    data: &ResourcePack,
    kind: InteractKind,
    items: &[ItemCount],
    config: &DropConfig,
) -> Vec<Landed> {
    if kind == InteractKind::OpenChest {
        return split_drops(data, items, config.max_split_count);
    }
    let bag = |item: &ItemCount| Landed { item: *item, landing: Landing::Bag };

    items.iter().map(bag).collect()
}

/// A ground or shown line `classify` refuses skips the check: pickup refuses it, `grant` drops it.
pub(super) fn bag_checked(data: &ResourcePack, drops: &[Landed]) -> Vec<ItemCount> {
    drops
        .iter()
        .filter(|drop| drop.landing == Landing::Bag || classify(data, drop.item.item).is_some())
        .map(|drop| drop.item)
        .collect()
}

/// Less a picked `useOnGain` material whose op nothing applies yet, or it'd lie there forever.
fn kept(data: &ResourcePack, kind: InteractKind, drops: &[Landed]) -> Vec<Landed> {
    let mut kept = drops.to_vec();
    if kind == InteractKind::PickItem {
        kept.retain(|drop| !unapplied(data, drop.item.item));
    }

    kept
}

fn unapplied(data: &ResourcePack, item: ItemId) -> bool {
    let unapplied = classify(data, item).is_none() && used_on_gain(data, item);
    if unapplied {
        debug!("picked item {item} is used on gain, which nothing applies yet");
    }

    unapplied
}

/// Drop hints follow a chest's bag lines and a trifle's pickup, not gathering.
const fn hints(kind: InteractKind) -> bool {
    matches!(kind, InteractKind::OpenChest | InteractKind::PickItem)
}

fn send_drop_hints(world: &mut World, uid: Uid, at: Vec3, items: &[ItemCount]) {
    for line in items {
        let hint = DropHintNotify {
            position: Some(to_vector(at)),
            item_id_list: vec![line.item.0],
            ..DropHintNotify::default()
        };
        send(world, Recipient::Player(uid), hint);
    }
}

/// Checks gather, env animals and trifles strictly, and chests loosely.
fn check_reward(
    world: &mut World,
    player: Entity,
    kind: InteractKind,
    items: &[ItemCount],
    reason: ActionReason,
) -> Result<(), Retcode> {
    if matches!(
        kind,
        InteractKind::Gather
            | InteractKind::EnvAnimal
            | InteractKind::GadgetEnvAnimal
            | InteractKind::PickItem
    ) {
        check_grant(world, player, items, reason)
    } else {
        check_loose(world, player, items, reason)
    }
}

/// The reward's action reason by kind, not the cost's.
const fn reward_reason(kind: InteractKind) -> ActionReasonType {
    match kind {
        InteractKind::OpenChest => ActionReasonType::OPEN_CHEST,
        InteractKind::Gather => ActionReasonType::GATHER,
        InteractKind::Consume
        | InteractKind::DeshretObelisk
        | InteractKind::EchoShell
        | InteractKind::QuestGadget
        | InteractKind::View => ActionReasonType::GADGET_INTERACT,
        InteractKind::EnvAnimal => ActionReasonType::MONSTER_ENV_ANIMAL,
        InteractKind::GadgetEnvAnimal => ActionReasonType::GADGET_ENV_ANIMAL,
        InteractKind::PickItem => ActionReasonType::TRIFLE,
    }
}

/// Rolled at the player's level.
///
/// Loot nobody could pick refuses first, so a retry can't dodge it.
pub(super) fn reward_items(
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
    if reachable.any(|item| lost(&data, item)) {
        return Err(Retcode::GADGET_INTERACT_COND_NOT_MEET);
    }

    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let limit = reward.item_limit();

    roll_drop(world, player, drop, count, level, limit).map_err(|error| {
        warn!("{error}, the interaction is refused");
        Retcode::FAIL
    })
}

/// Only an absorbate or an activity coin `classify` refuses may lie on the ground for its pickup.
fn lost(data: &ResourcePack, item: ItemId) -> bool {
    if classify(data, item).is_some() {
        return false;
    }
    let dropped = used_on_gain(data, item) || ACTIVITY_COINS.contains(&item);

    !dropped || landing(data, item) == Landing::Bag
}

fn used_on_gain(data: &ResourcePack, item: ItemId) -> bool {
    data.item()
        .materials
        .get(item)
        .is_some_and(|row| row.use_on_gain)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{Outbox, SignalQueue, WallClock, spawn_player};
    use open_shen_player_core::basic::daily::DailyRules;
    use open_shen_player_core::basic::props::{PlayerProp, PlayerProps, prop};
    use open_shen_player_core::basic::resin::{ResinRecord, ResinRules};
    use open_shen_player_core::dungeon_records::{DungeonRecords, SceneBossChests};
    use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
    use open_shen_player_core::item::{BagLimits, TpsWeapon};
    use open_shen_proto::game::GadgetBornType;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::{
        ActivityScheduleRow, ActivityTables, AvatarTables, BlossomChestRow, BlossomRefreshType,
        ConstValueRow, ConstValues, CountRange, DropCountLimits, DropEntry, DropRow, DropTables,
        DungeonEntryRow, DungeonRow, DungeonSerialRow, DungeonTables, ExplorationTables,
        FurnitureRow, ItemTables, ItemUse, ItemUseOp, MaterialRow, OpActivityBonusRow,
        OpActivityRow, OpActivityTables, ReliquaryMainPropRow, ReliquaryRow, ResourcePack,
        RewardRow, Table, TpsWeaponRow, WeaponTables,
    };
    use open_shen_types::{
        ConfigId, DropId, DungeonId, FightProp, GadgetId, GroupId, ItemId, ItemType, SceneId, Uid,
        UnixMillis,
    };
    use open_shen_world_dungeon::{DungeonDef, DungeonScene};
    use open_shen_world_gadget::chest::ChestKind;
    use open_shen_world_gadget::chest::blossom::BlossomChest;
    use open_shen_world_gadget::chest::boss::BossChest;
    use open_shen_world_gadget::gather::Gather;
    use open_shen_world_gadget::interact::{InteractCost, InteractEffect};
    use open_shen_world_gadget::loot::reward::{GeneralReward, RewardDrop};
    use open_shen_world_gadget::{Gadget, GadgetType};
    use open_shen_world_gadget::{GadgetState, GadgetStateComp, StatueClaims};
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::kind::SceneKind;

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
    /// Used on gain by an op nothing applies, so `classify` refuses it and it drops on the ground.
    const MAGNET_POWER: ItemId = ItemId(2033);
    /// 2 energy for the whole team, used on gain.
    const PARTICLE: ItemId = ItemId(2024);
    /// `autoEnterBag`, so it skips the ground.
    const SIGIL: ItemId = ItemId(305);
    /// `autoEnterBag` and used on gain: the bag cannot take it, and it never lies on the ground.
    const UNKNOWN_BAG_ITEM: ItemId = ItemId(9_100);
    const RARELY_MAGNET_POWER: DropId = DropId(9_000_004);
    const RARELY_AN_UNKNOWN_BAG_ITEM: DropId = DropId(9_000_005);
    /// Virtual, so `classify` refuses it and it drops on the ground.
    const COIN: ItemId = ItemId(131);
    const RARELY_A_COIN: DropId = DropId(9_000_006);
    /// The light stone energy: `classify` takes it, so `grant` uses it on gain.
    const LIGHT_STONE_ENERGY: ItemId = ItemId(101_713);
    /// A gather extra `grant` uses on gain, adding its phlogiston.
    const PHLOGISTON: ItemId = ItemId(120_961);
    /// One ore, two rolls a day: twice its `everydayLimit` of 1.
    const DAILY_CHEST: DropId = DropId(9_000_007);
    /// The Electro rifle, a gun of the shooter.
    const GUN: ItemId = ItemId(224_002);
    const GUN_CHEST: DropId = DropId(9_000_008);
    /// A blossom chest row with no resin cost.
    const FREE_BLOSSOM_CHEST: u32 = 3;
    /// Costs 20 Original Resin, or the one condensed resin that replaces it.
    const RESIN_BLOSSOM_CHEST: u32 = 1;
    const RESIN: ItemId = ItemId(106);
    const CONDENSED_RESIN: ItemId = ItemId(220_007);
    const TRANSIENT_RESIN: ItemId = ItemId(107_012);
    const PRIMOGEM: ItemId = ItemId(201);
    /// Three ore.
    const TAKE_REWARD: RewardId = RewardId(9_000);

    fn world_at(level: u32) -> (World, Entity) {
        world_with_dungeons(level, DungeonTables::default())
    }

    fn world_with_dungeons(level: u32, dungeons: DungeonTables) -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(dungeons);
        let ore = MaterialRow {
            id: ORE,
            item_type: ItemType::Material,
            stack_limit: 99_999,
            use_on_gain: false,
            ..MaterialRow::default()
        };

        let one_per_stack = MaterialRow {
            id: ONE_PER_STACK,
            item_type: ItemType::Material,
            stack_limit: 1,
            use_on_gain: false,
            ..MaterialRow::default()
        };

        let magnet_power = MaterialRow {
            id: MAGNET_POWER,
            item_type: ItemType::Material,
            stack_limit: 1000,
            use_on_gain: true,
            ..MaterialRow::default()
        };

        let particle = MaterialRow {
            id: PARTICLE,
            item_type: ItemType::Material,
            stack_limit: 1000,
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddAllEnergy,
                use_param: vec!["2".into()],
            }],
            ..MaterialRow::default()
        };

        let sigil = MaterialRow {
            id: SIGIL,
            item_type: ItemType::Material,
            stack_limit: 9999,
            auto_enter_bag: Some(true),
            ..MaterialRow::default()
        };

        let unknown_bag_item = MaterialRow {
            id: UNKNOWN_BAG_ITEM,
            item_type: ItemType::Material,
            stack_limit: 1000,
            use_on_gain: true,
            auto_enter_bag: Some(true),
            ..MaterialRow::default()
        };

        let coin = MaterialRow {
            id: COIN,
            item_type: ItemType::Virtual,
            ..MaterialRow::default()
        };

        let light_stone_energy = MaterialRow {
            id: LIGHT_STONE_ENERGY,
            item_type: ItemType::Material,
            stack_limit: 9999,
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddRegionalPlayVar,
                use_param: vec!["LightStoneEnergy".into(), "1".into()],
            }],
            ..MaterialRow::default()
        };

        let phlogiston = MaterialRow {
            id: PHLOGISTON,
            item_type: ItemType::Material,
            stack_limit: 9999,
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddPhlogiston,
                use_param: vec!["1".into()],
            }],
            ..MaterialRow::default()
        };

        let condensed_resin = MaterialRow {
            id: CONDENSED_RESIN,
            item_type: ItemType::Material,
            stack_limit: 5,
            ..MaterialRow::default()
        };

        let transient_resin = MaterialRow {
            id: TRANSIENT_RESIN,
            item_type: ItemType::Material,
            stack_limit: 2000,
            ..MaterialRow::default()
        };

        let condense = ConstValueRow {
            name: "CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT".into(),
            value: ["220007", "20", "", "", "", ""].map(String::from).to_vec(),
        };

        let timing = ConstValueRow {
            name: "CONST_VALUE_TIMING_RESIN_PARAM".into(),
            value: ["107012", "20", "", "", "", ""].map(String::from).to_vec(),
        };

        let weekly_boss = ConstValueRow {
            name: "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM".into(),
            value: ["3", "0.5", "3:133002259", "", "", ""]
                .map(String::from)
                .to_vec(),
        };

        let resin_param = ConstValueRow {
            name: "CONST_VALUE_RESIN_PARAM".into(),
            value: ["2000", "200", "8", "60", "50,100,100,150,200,200", ""]
                .map(String::from)
                .to_vec(),
        };

        let output_control = ConstValueRow {
            name: "CONST_VALUE_OUTPUT_CONTROL_SWITCH".into(),
            value: ["1", "", "", "", "", ""].map(String::from).to_vec(),
        };

        let phlogiston_limit = ConstValueRow {
            name: "CONST_VALUE_PLAYER_PHLOGISTON_LIMIT".into(),
            value: ["100", "", "", "", "", ""].map(String::from).to_vec(),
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
        let chair = FurnitureRow { id: CHAIR, ..FurnitureRow::default() };
        pack.set_item(ItemTables {
            materials: Table::from_rows(
                "materials",
                vec![
                    ore,
                    one_per_stack,
                    magnet_power,
                    particle,
                    sigil,
                    unknown_bag_item,
                    coin,
                    light_stone_energy,
                    phlogiston,
                    condensed_resin,
                    transient_resin,
                ],
            )
            .unwrap(),
            const_values: ConstValues::from_rows(
                "consts",
                vec![
                    condense,
                    timing,
                    resin_param,
                    weekly_boss,
                    output_control,
                    phlogiston_limit,
                ],
            )
            .unwrap(),
            reliquaries: Table::from_rows("reliquaries", relics).unwrap(),
            furniture: Table::from_rows("furniture", vec![chair]).unwrap(),
            reliquary_main_props: Table::from_rows("main props", main_props).unwrap(),
            ..ItemTables::default()
        });
        let gun = TpsWeaponRow { id: GUN, ..TpsWeaponRow::default() };
        pack.set_weapon(WeaponTables {
            tps_weapons: Table::from_rows("shooter weapons", vec![gun]).unwrap(),
            ..WeaponTables::default()
        });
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

        let rarely = |id, item| DropRow {
            id,
            entries: vec![
                DropEntry {
                    id: ORE.0,
                    count: CountRange::Fixed(1),
                    weight: 9_999,
                },
                DropEntry { id: item, count: CountRange::Fixed(1), weight: 1 },
            ],
            random_type: 0,
            ..DropRow::default()
        };

        let daily_chest = DropRow {
            id: DAILY_CHEST,
            random_type: 1,
            entries: vec![DropEntry {
                id: ORE.0,
                count: CountRange::Fixed(1),
                weight: 10_000,
            }],
            count_limits: DropCountLimits { everyday: Some(1), ..DropCountLimits::default() },
            ..DropRow::default()
        };

        let gun_chest = DropRow {
            id: GUN_CHEST,
            random_type: 1,
            entries: vec![DropEntry {
                id: GUN.0,
                count: CountRange::Fixed(1),
                weight: 10_000,
            }],
            ..DropRow::default()
        };

        let take_reward = RewardRow {
            reward_id: TAKE_REWARD,
            reward_item_list: vec![line(ORE, 3)],
        };

        pack.set_drops(DropTables {
            drops: Table::from_rows(
                "drops",
                vec![
                    chest,
                    rarely_a_relic,
                    rarely_a_chair,
                    rarely_an_unrollable_relic,
                    rarely(RARELY_MAGNET_POWER, MAGNET_POWER.0),
                    rarely(RARELY_AN_UNKNOWN_BAG_ITEM, UNKNOWN_BAG_ITEM.0),
                    rarely(RARELY_A_COIN, COIN.0),
                    daily_chest,
                    gun_chest,
                ],
            )
            .unwrap(),
            rewards: Table::from_rows("rewards", vec![take_reward]).unwrap(),
            ..DropTables::default()
        });

        let free_chest = BlossomChestRow {
            id: FREE_BLOSSOM_CHEST,
            ..BlossomChestRow::default()
        };

        let resin_chest = BlossomChestRow {
            id: RESIN_BLOSSOM_CHEST,
            resin: 20,
            refresh_type: BlossomRefreshType::Scoin,
            ..BlossomChestRow::default()
        };

        let chests = vec![free_chest, resin_chest];
        pack.set_exploration(ExplorationTables {
            blossom_chests: Table::from_rows("blossom chests", chests).unwrap(),
            ..ExplorationTables::default()
        });
        pack.set_avatar(AvatarTables::default());
        pack.set_activity(statue_bonus_activity());
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(WorldRng::from_seed(7));
        world.insert_resource(BagLimits::default());
        let player = world.spawn(PlayerLevel(level)).id();

        (world, player)
    }

    /// Op activity 201, always open, doubles `STATUE_DUNGEON`'s statue three times a day.
    fn statue_bonus_activity() -> ActivityTables {
        let bonus = OpActivityBonusRow {
            bonus_id: 1005,
            source_type: "SOURCE_TYPE_DUNGEON".into(),
            source_param: STATUE_DUNGEON.0.to_string(),
            bonus_ratio: 2,
            open_level: 1,
        };

        let activity = OpActivityRow {
            op_activity_id: 201,
            bonus_value: 3,
            bonus_list: vec![1005],
        };

        let schedule = ActivityScheduleRow {
            schedule_id: 201_001,
            activity_id: 201,
            begin_time: UnixMillis(0),
            end_time: UnixMillis(u64::MAX),
        };

        let op = OpActivityTables {
            op_activities: Table::from_rows("op activities", vec![activity]).unwrap(),
            op_activity_schedules: Table::from_rows("op schedules", vec![schedule]).unwrap(),
            ..OpActivityTables::default()
        };

        ActivityTables {
            op,
            op_activity_bonuses: Table::from_rows("bonuses", vec![bonus]).unwrap(),
            ..ActivityTables::default()
        }
    }

    fn drop_reward(count: u32) -> InteractReward {
        InteractReward::Drop {
            drop: LEVEL_30_CHEST,
            count,
            owner_items: ItemLimit::None,
        }
    }

    #[test]
    fn a_drop_reward_rolls_its_count_at_the_interacting_players_level() {
        let (mut world, player) = world_at(30);
        let rolled = reward_items(&mut world, player, &drop_reward(3)).unwrap();
        assert_eq!(rolled, [ItemCount { item: ORE, count: 6 }]);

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
            owner_items: ItemLimit::None,
        };
        assert_eq!(
            reward_items(&mut world, player, &missing),
            Err(Retcode::FAIL)
        );
    }

    fn rare_drop(drop: DropId) -> InteractReward {
        InteractReward::Drop { drop, count: 1, owner_items: ItemLimit::None }
    }

    #[test]
    fn a_drop_that_can_reach_an_unknown_bag_item_or_an_unrollable_relic_refuses() {
        for drop in [RARELY_AN_UNKNOWN_BAG_ITEM, RARELY_AN_UNROLLABLE_RELIC] {
            for seed in 0..32 {
                let (mut world, player) = world_at(1);
                world.insert_resource(WorldRng::from_seed(seed));
                assert_eq!(
                    reward_items(&mut world, player, &rare_drop(drop)),
                    Err(Retcode::GADGET_INTERACT_COND_NOT_MEET),
                    "drop {drop}, seed {seed}"
                );
            }
        }
    }

    #[test]
    fn a_drop_that_can_reach_an_unapplied_absorbate_or_an_activity_coin_rolls() {
        for drop in [RARELY_MAGNET_POWER, RARELY_A_COIN] {
            let (mut world, player) = world_at(1);
            let rolled = reward_items(&mut world, player, &rare_drop(drop)).unwrap();
            assert!(!rolled.is_empty(), "drop {drop}");
        }
    }

    fn line(item: ItemId, count: u32) -> ItemCount {
        ItemCount { item, count }
    }

    fn landed(item: ItemId, count: u32, landing: Landing) -> Landed {
        Landed { item: line(item, count), landing }
    }

    #[test]
    fn a_chest_roll_lands_part_on_the_ground_while_other_rewards_go_to_the_bag() {
        let (world, _) = world_at(1);
        let data = world.resource::<GameData>().0.clone();
        let items = [line(SIGIL, 2), line(ORE, 3)];
        let config = DropConfig::default();

        let chest = land(&data, InteractKind::OpenChest, &items, &config);
        assert_eq!(
            chest,
            [
                landed(SIGIL, 2, Landing::Bag),
                landed(ORE, 3, Landing::Ground)
            ]
        );
        for kind in [
            InteractKind::Gather,
            InteractKind::EnvAnimal,
            InteractKind::PickItem,
            InteractKind::Consume,
        ] {
            let bag = land(&data, kind, &items, &config);
            let all_bag = [landed(SIGIL, 2, Landing::Bag), landed(ORE, 3, Landing::Bag)];
            assert_eq!(bag, all_bag, "{kind:?}");
        }
    }

    #[test]
    fn ground_lines_the_bag_cannot_take_skip_the_bag_check() {
        let (world, _) = world_at(1);
        let data = world.resource::<GameData>().0.clone();
        let drops = [
            landed(MAGNET_POWER, 1, Landing::Ground),
            landed(UNROLLABLE_RELIC, 1, Landing::Ground),
            landed(ORE, 1, Landing::Ground),
            landed(UNKNOWN_BAG_ITEM, 1, Landing::ShownInBag),
            landed(SIGIL, 1, Landing::Bag),
            landed(UNKNOWN_BAG_ITEM, 1, Landing::Bag),
        ];
        assert_eq!(
            bag_checked(&data, &drops),
            [line(ORE, 1), line(SIGIL, 1), line(UNKNOWN_BAG_ITEM, 1)]
        );
    }

    #[test]
    fn a_picked_energy_particle_is_checked_as_an_item_grant_uses() {
        let (mut world, player) = world_at(1);
        let data = world.resource::<GameData>().0.clone();
        let picked = [landed(PARTICLE, 1, Landing::Bag)];

        let kept = kept(&data, InteractKind::PickItem, &picked);
        let reason = ActionReason::new(ActionReasonType::TRIFLE);
        let checked = check_grant(&mut world, player, &bag_checked(&data, &kept), reason);

        assert_eq!(kept, picked);
        assert_eq!(checked, Ok(()));
    }

    #[test]
    fn a_picked_item_whose_op_nothing_applies_is_neither_checked_nor_granted() {
        let (world, _) = world_at(1);
        let data = world.resource::<GameData>().0.clone();
        let picked = [landed(MAGNET_POWER, 1, Landing::Bag)];
        let kept_magnet = kept(&data, InteractKind::PickItem, &picked);
        assert_eq!(kept_magnet, []);
        assert_eq!(bag_checked(&data, &kept_magnet), []);
        let ore = [landed(ORE, 1, Landing::Bag)];
        assert_eq!(kept(&data, InteractKind::PickItem, &ore), ore);
    }

    #[test]
    fn a_picked_regional_play_var_item_is_used_once_by_the_grant_and_never_stored() {
        let (mut world, _) = world_at(1);
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.insert_resource(DropConfig::default());
        let uid = Uid(100_000_001);
        let player = spawn_player(&mut world, uid).unwrap();
        let gadget = Gadget {
            gadget_id: GadgetId(70_610_018),
            kind: GadgetType::DropItem,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };

        let trifle = world.spawn(gadget).id();
        let plan = InteractPlan {
            uid,
            gadget: trifle,
            gadget_id: GadgetId(70_610_018),
            kind: InteractKind::PickItem,
            op: InteractOp::Finish,
            cost: None,
            reward: InteractReward::Items {
                items: vec![line(LIGHT_STONE_ENERGY, 3)],
                limit: ItemLimit::Trifle(ItemLimitType::NONE),
            },
            effect: InteractEffect::PickUp,
            chain_buff: None,
        };

        assert_eq!(act(&mut world, player, plan), Ok(()));

        let used = PlayerEventKind::ItemUsed { item: LIGHT_STONE_ENERGY, count: 3 };
        assert_eq!(items_used(&mut world), [used]);
        assert_eq!(held(&world, player, LIGHT_STONE_ENERGY), 0);
    }

    /// Settles the world, keeping each `ItemUsed` it delivers.
    fn items_used(world: &mut World) -> Vec<PlayerEventKind> {
        #[derive(Resource, Default)]
        struct Used(Vec<PlayerEventKind>);

        let mut registrar = Registrar::new();
        registrar.on_event::<PlayerEvent>(|world, event| {
            if matches!(event.kind, PlayerEventKind::ItemUsed { .. }) {
                world
                    .get_resource_or_init::<Used>()
                    .0
                    .push(event.kind.clone());
            }
        });

        let registry = registrar.finish().unwrap();
        let mut react = registry.build_react();
        settle(
            world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );

        world.remove_resource::<Used>().unwrap_or_default().0
    }

    #[test]
    fn a_chest_keeps_every_line_and_grants_its_bag_and_shown_lines() {
        let (world, _) = world_at(1);
        let data = world.resource::<GameData>().0.clone();
        let chest = [
            landed(SIGIL, 1, Landing::Bag),
            landed(ORE, 2, Landing::Ground),
            landed(MAGNET_POWER, 1, Landing::Ground),
            landed(UNKNOWN_BAG_ITEM, 1, Landing::ShownInBag),
        ];
        let kept = kept(&data, InteractKind::OpenChest, &chest);
        assert_eq!(kept, chest);
        assert_eq!(
            bag_items(&kept),
            [line(SIGIL, 1), line(UNKNOWN_BAG_ITEM, 1)]
        );
    }

    fn chest(world: &mut World, auto_pick: bool) -> Entity {
        let chest = Chest {
            drop: None,
            drop_tag: None,
            level: 1,
            kind: ChestKind::Common,
            auto_pick,
            item_limit: ItemLimitType::NONE,
            fallback: None,
        };
        world.spawn(chest).id()
    }

    #[test]
    fn an_auto_pick_chest_takes_the_whole_roll_when_the_bag_takes_it() {
        let (mut world, player) = world_at(1);
        let reason = ActionReason::new(ActionReasonType::OPEN_CHEST);
        let gadget = chest(&mut world, true);
        let fits = [line(ORE, 3), line(SIGIL, 1)];
        assert!(auto_picked(&mut world, player, gadget, &fits, reason));

        let plain = chest(&mut world, false);
        assert!(!auto_picked(&mut world, player, plain, &fits, reason));
    }

    #[test]
    fn an_auto_pick_chest_drops_its_roll_when_the_bag_refuses_any_of_it() {
        let (mut world, player) = world_at(1);
        let reason = ActionReason::new(ActionReasonType::OPEN_CHEST);
        let gadget = chest(&mut world, true);
        for refused in [line(ONE_PER_STACK, 2), line(MAGNET_POWER, 1)] {
            let roll = [line(ORE, 1), refused];
            assert!(
                !auto_picked(&mut world, player, gadget, &roll, reason),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn a_chest_cuts_each_bag_line_at_its_stack_limit_where_gathering_keeps_it_all() {
        let lines = [line(ONE_PER_STACK, 2), line(ONE_PER_STACK, 1)];
        for (kind, held) in [(InteractKind::OpenChest, 1), (InteractKind::Gather, 3)] {
            let (mut world, _) = world_at(1);
            world.init_resource::<Outbox>();
            world.init_resource::<SignalQueue>();
            let player = spawn_player(&mut world, Uid(100_000_001)).unwrap();
            let reason = ActionReason::new(reward_reason(kind));
            grant_bag(&mut world, player, kind, &lines, reason);
            let count = open_shen_player_core::item::count(&world, player, ONE_PER_STACK);
            assert_eq!(count, held, "{kind:?}");
        }
    }

    #[test]
    fn drop_hints_follow_chests_and_pickups_not_gathering() {
        assert!(hints(InteractKind::OpenChest));
        assert!(hints(InteractKind::PickItem));
        assert!(!hints(InteractKind::Gather));
        assert!(!hints(InteractKind::EnvAnimal));
        assert!(!hints(InteractKind::Consume));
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
        let items = [ItemCount { item: ONE_PER_STACK, count: 2 }];
        let (mut world, player) = world_at(1);
        for (kind, checked) in [
            (InteractKind::Gather, Err(Retcode::ITEM_EXCEED_LIMIT)),
            (InteractKind::EnvAnimal, Err(Retcode::ITEM_EXCEED_LIMIT)),
            (
                InteractKind::GadgetEnvAnimal,
                Err(Retcode::ITEM_EXCEED_LIMIT),
            ),
            (InteractKind::PickItem, Err(Retcode::ITEM_EXCEED_LIMIT)),
            (InteractKind::OpenChest, Ok(())),
            (InteractKind::Consume, Ok(())),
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
    fn chests_gathering_and_env_animals_grant_under_their_own_reasons() {
        assert_eq!(
            reward_reason(InteractKind::OpenChest),
            ActionReasonType::OPEN_CHEST
        );
        assert_eq!(
            reward_reason(InteractKind::Gather),
            ActionReasonType::GATHER
        );
        assert_eq!(
            reward_reason(InteractKind::Consume),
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
        assert_eq!(
            reward_reason(InteractKind::PickItem),
            ActionReasonType::TRIFLE
        );
    }

    #[test]
    fn a_gathers_item_notifies_go_out_before_the_points_drop_hint() {
        let (mut world, _) = world_at(1);
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.insert_resource(DropConfig::default());
        let uid = Uid(100_000_001);
        let player = spawn_player(&mut world, uid).unwrap();
        let gather = Gather {
            point_type: 1,
            item: ORE,
            extra: Vec::new(),
            forbid_guest: false,
            born: GadgetBornType::NONE,
            area_id: 0,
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
                items: vec![ItemCount { item: ORE, count: 1 }],
                limit: ItemLimit::Gather,
            },
            effect: InteractEffect::Gather,
            chain_buff: None,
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
    fn a_gather_uses_its_phlogiston_extra_on_gain_and_grants_its_item() {
        let (mut world, _) = world_at(1);
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.insert_resource(DropConfig::default());
        let uid = Uid(100_000_001);
        let player = spawn_player(&mut world, uid).unwrap();
        world.entity_mut(player).insert(PlayerProps::default());
        let gather = Gather {
            point_type: 2073,
            item: ORE,
            extra: vec![PHLOGISTON],
            forbid_guest: false,
            born: GadgetBornType::NONE,
            area_id: 0,
        };

        let gadget = Gadget {
            gadget_id: GadgetId(70_540_083),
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
            gadget_id: GadgetId(70_540_083),
            kind: InteractKind::Gather,
            op: InteractOp::Finish,
            cost: None,
            reward: InteractReward::Items {
                items: vec![line(PHLOGISTON, 1), line(ORE, 1)],
                limit: ItemLimit::Gather,
            },
            effect: InteractEffect::Gather,
            chain_buff: None,
        };

        assert_eq!(act(&mut world, player, plan), Ok(()));
        assert_eq!(held(&world, player, ORE), 1);
        assert_eq!(held(&world, player, PHLOGISTON), 0);
        assert_eq!(prop(&world, player, PlayerProp::CurPhlogiston), 1);
        let hints: Vec<_> = world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|outbound| DropHintNotify::try_from(outbound.packet).ok())
            .map(|hint| hint.item_id_list)
            .collect();
        assert_eq!(hints, [vec![PHLOGISTON.0, ORE.0]]);
    }

    /// A world whose chests open, and its player.
    fn chest_world(uid: Uid) -> (World, Entity) {
        let (mut world, _) = world_at(1);
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<DailyRules>();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.insert_resource(DropConfig::default());
        let player = spawn_player(&mut world, uid).unwrap();

        (world, player)
    }

    /// `uid` opens a closed chest that holds one roll of `drop`.
    fn chest_opening(
        world: &mut World,
        uid: Uid,
        drop: DropId,
        cost: Option<InteractCost>,
    ) -> InteractPlan {
        let gadget = Gadget {
            gadget_id: GadgetId(70_210_101),
            kind: GadgetType::Chest,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };

        let state = GadgetStateComp(GadgetState::DEFAULT);
        let chest = world.spawn((gadget, state, Interactable::Enabled)).id();

        InteractPlan {
            uid,
            gadget: chest,
            gadget_id: GadgetId(70_210_101),
            kind: InteractKind::OpenChest,
            op: InteractOp::Finish,
            cost,
            reward: InteractReward::Drop {
                drop,
                count: 1,
                owner_items: ItemLimit::Chest(ItemLimitType::NONE),
            },
            effect: InteractEffect::OpenChest,
            chain_buff: None,
        }
    }

    #[test]
    fn a_chest_with_a_gun_puts_it_in_the_bag_and_opens_again_for_a_player_who_holds_one() {
        let uid = Uid(100_000_001);
        let (mut world, player) = chest_world(uid);

        for _ in 0..2 {
            let plan = chest_opening(&mut world, uid, GUN_CHEST, None);
            let chest = plan.gadget;

            assert_eq!(act(&mut world, player, plan), Ok(()));

            let guns: Vec<ItemId> = world
                .query::<&TpsWeapon>()
                .iter(&world)
                .map(|gun| gun.item_id)
                .collect();
            assert_eq!(guns, [GUN]);
            let opened = GadgetStateComp(GadgetState::CHEST_OPENED);
            assert_eq!(world.get::<GadgetStateComp>(chest), Some(&opened));
        }
    }

    #[test]
    fn a_chest_whose_roll_its_drop_row_refuses_stays_closed_and_charges_nothing() {
        let uid = Uid(100_000_001);
        let (mut world, player) = chest_world(uid);
        let key = line(ONE_PER_STACK, 1);
        grant(
            &mut world,
            player,
            &[key],
            ActionReason::new(ActionReasonType::GM),
        );
        for _ in 0..2 {
            roll_drop(&mut world, player, DAILY_CHEST, 1, 1, ItemLimitType::NONE).unwrap();
        }

        let cost = InteractCost { items: vec![key] };
        let plan = chest_opening(&mut world, uid, DAILY_CHEST, Some(cost));
        let chest = plan.gadget;
        let state = GadgetStateComp(GadgetState::DEFAULT);

        assert_eq!(act(&mut world, player, plan), Err(Retcode::FAIL));
        assert_eq!(held(&world, player, ONE_PER_STACK), 1);
        assert_eq!(held(&world, player, ORE), 0);
        assert_eq!(
            world.get::<Interactable>(chest),
            Some(&Interactable::Enabled)
        );
        assert_eq!(world.get::<GadgetStateComp>(chest), Some(&state));
    }

    const STATUE_DUNGEON: DungeonId = DungeonId(6);
    /// Childe's domain: a trial entry's dungeon of serial 1003, one take a week.
    const WEEKLY_BOSS_DUNGEON: DungeonId = DungeonId(103);
    const STATUE_UID: Uid = Uid(100_000_001);

    /// In a dungeon run whose statue costs one `ONE_PER_STACK`, held, and drops two ore.
    fn statue_world() -> (World, Entity, Entity) {
        let row = DungeonRow {
            id: STATUE_DUNGEON,
            scene_id: SceneId(20_007),
            statue_cost_id: ONE_PER_STACK,
            statue_cost_count: 1,
            statue_drop: LEVEL_30_CHEST,
            ..DungeonRow::default()
        };

        let weekly_boss = DungeonRow {
            id: WEEKLY_BOSS_DUNGEON,
            scene_id: SceneId(20_034),
            dungeon_type: DungeonRow::BOSS.to_owned(),
            serial_id: 1003,
            ..DungeonRow::default()
        };

        let serial = DungeonSerialRow { id: 1003, max_take_num: 1, take_cost: 60 };
        let trial = DungeonEntryRow {
            id: 1,
            entry_type: DungeonEntryRow::TRIAL.to_owned(),
            cooldown_tips_dungeon_id: vec![WEEKLY_BOSS_DUNGEON],
            ..DungeonEntryRow::default()
        };

        let dungeons = DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![row, weekly_boss]).unwrap(),
            serials: Table::from_rows("serials", vec![serial]).unwrap(),
            entries: Table::from_rows("entries", vec![trial]).unwrap(),
            ..DungeonTables::default()
        };

        let (mut world, _) = world_with_dungeons(30, dungeons);
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        let player = spawn_player(&mut world, STATUE_UID).unwrap();
        world.entity_mut(player).insert(PlayerLevel(30));
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(ONE_PER_STACK, 1)], reason);

        let def = DungeonDef::resolve(world.resource::<GameData>(), STATUE_DUNGEON).unwrap();
        let scene = world.spawn(DungeonScene::new(def, STATUE_UID, None)).id();
        let presence = ScenePresence {
            scene,
            scene_id: SceneId(20_007),
            kind: SceneKind::Dungeon,
        };

        world.entity_mut(player).insert(presence);
        let gadget = Gadget {
            gadget_id: GadgetId(70_350_001),
            kind: GadgetType::RewardStatue,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };

        let active = GadgetStateComp(GadgetState::STATUE_ACTIVE);
        let statue = world.spawn((gadget, active, Interactable::Enabled)).id();

        (world, player, statue)
    }

    fn held(world: &World, player: Entity, item: ItemId) -> u32 {
        open_shen_player_core::item::count(world, player, item)
    }

    #[test]
    fn a_statue_claim_pays_its_cost_then_grants_the_roll_once() {
        let (mut world, player, statue) = statue_world();

        let claimed = claim_statue(
            &mut world,
            player,
            statue,
            InteractOp::Finish,
            ResinCostType::NORMAL,
            1,
        );
        let again = claim_statue(
            &mut world,
            player,
            statue,
            InteractOp::Finish,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(claimed, Ok(()));
        assert_eq!(held(&world, player, ONE_PER_STACK), 0);
        assert_eq!(held(&world, player, ORE), 2);
        let claims = world.get::<StatueClaims>(statue).unwrap();
        assert!(claims.0.contains(&STATUE_UID));
        assert_eq!(again, Err(Retcode::GADGET_STATUE_OPENED));
    }

    #[test]
    fn a_statue_claim_shows_its_roll_in_an_auto_pick_notify() {
        let (mut world, player, statue) = statue_world();
        world.resource_mut::<Outbox>().take();

        let claimed = claim_statue(
            &mut world,
            player,
            statue,
            InteractOp::Finish,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(claimed, Ok(()));
        let shown: Vec<_> = world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|outbound| match outbound.packet {
                Packet::GadgetAutoPickDropInfoNotify(notify) => Some(notify.item_list),
                _ => None,
            })
            .collect();
        let [items] = shown.as_slice() else {
            panic!("one auto pick notify expected: {shown:?}");
        };

        let ore: Vec<_> = items
            .iter()
            .map(|item| (item.item_id, item.guid != 0))
            .collect();
        assert_eq!(ore, [(ORE.0, true)]);
    }

    #[test]
    fn a_statue_claim_into_a_full_bag_charges_nothing() {
        let (mut world, player, statue) = statue_world();
        world.resource_mut::<BagLimits>().material_kinds.soft = 1;

        let refused = claim_statue(
            &mut world,
            player,
            statue,
            InteractOp::Finish,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(refused, Err(Retcode::ITEM_EXCEED_LIMIT));
        assert_eq!(held(&world, player, ONE_PER_STACK), 1);
        assert!(world.get::<StatueClaims>(statue).is_none());
    }

    #[test]
    fn a_statue_start_op_only_checks() {
        let (mut world, player, statue) = statue_world();

        let started = claim_statue(
            &mut world,
            player,
            statue,
            InteractOp::Start,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(started, Ok(()));
        assert_eq!(held(&world, player, ONE_PER_STACK), 1);
        assert!(world.get::<StatueClaims>(statue).is_none());
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn an_op_activity_statue_claim_rolls_twice_and_notifies_the_bonus_after_the_items() {
        let (mut world, player, statue) = statue_world();
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<DailyRules>();
        world.resource_mut::<Outbox>().take();

        let claimed = claim_statue(
            &mut world,
            player,
            statue,
            InteractOp::Finish,
            ResinCostType::OP_ACTIVITY,
            1,
        );

        assert_eq!(claimed, Ok(()));
        assert_eq!(held(&world, player, ORE), 4);
        let sent: Vec<&str> = world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|outbound| match outbound.packet {
                Packet::StoreItemChangeNotify(_) => Some("items"),
                Packet::OpActivityUpdateNotify(_) => Some("bonus"),
                _ => None,
            })
            .collect();
        assert_eq!(sent, ["items", "bonus"]);
    }

    #[cfg(not(feature = "feature-activity"))]
    #[test]
    fn without_feature_activity_a_covered_claim_is_not_open_and_an_uncovered_one_fails() {
        let (mut world, player, statue) = statue_world();
        let (mut blossom, blossom_player, chest) = blossom_world(RESIN_BLOSSOM_CHEST);
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut blossom, blossom_player, &[line(RESIN, 20)], reason);

        let covered = claim_statue(
            &mut world,
            player,
            statue,
            InteractOp::Finish,
            ResinCostType::OP_ACTIVITY,
            1,
        );
        let uncovered = claim_blossom_chest(
            &mut blossom,
            blossom_player,
            chest,
            InteractOp::Finish,
            ResinCostType::OP_ACTIVITY,
            1,
        );

        assert_eq!(covered, Err(Retcode::OP_ACTIVITY_NOT_OPEN));
        assert_eq!(uncovered, Err(Retcode::FAIL));
    }

    /// The statue world's player, owning the world, with a blossom chest of that row qualifying it.
    fn blossom_world(blossom_chest_id: u32) -> (World, Entity, Entity) {
        let (mut world, player, _) = statue_world();
        world.insert_resource(WorldOwner { uid: STATUE_UID, kind: WorldKind::Big });
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<ResinRules>();
        let gadget = Gadget {
            gadget_id: GadgetId(70_210_106),
            kind: GadgetType::Chest,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };

        let chest = BlossomChest {
            blossom_chest_id,
            drop: LEVEL_30_CHEST,
            qualify: [STATUE_UID].into(),
            remain: [STATUE_UID].into(),
            ..BlossomChest::default()
        };

        let state = GadgetStateComp(GadgetState::DEFAULT);
        let gadget = world
            .spawn((gadget, state, Interactable::Enabled, chest))
            .id();

        (world, player, gadget)
    }

    #[test]
    fn a_blossom_chest_claim_grants_the_roll_once_and_a_start_only_checks() {
        let (mut world, player, chest) = blossom_world(FREE_BLOSSOM_CHEST);
        let claim = |world: &mut World, op| {
            claim_blossom_chest(world, player, chest, op, ResinCostType::NORMAL, 1)
        };

        assert_eq!(claim(&mut world, InteractOp::Start), Ok(()));
        assert_eq!(held(&world, player, ORE), 0);
        assert_eq!(claim(&mut world, InteractOp::Finish), Ok(()));
        assert_eq!(held(&world, player, ORE), 2);
        let again = claim(&mut world, InteractOp::Finish);
        assert_eq!(again, Err(Retcode::BLOSSOM_CHEST_HAS_TAKEN));
        assert_eq!(held(&world, player, ORE), 2);
    }

    fn remain(world: &World, chest: Entity) -> bool {
        world
            .get::<BlossomChest>(chest)
            .is_some_and(|chest| chest.remain.contains(&STATUE_UID))
    }

    #[test]
    fn a_resin_blossom_chest_claim_pays_the_row_resin_then_grants_the_roll() {
        let (mut world, player, chest) = blossom_world(RESIN_BLOSSOM_CHEST);
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(RESIN, 30)], reason);

        let claimed = claim_blossom_chest(
            &mut world,
            player,
            chest,
            InteractOp::Finish,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(claimed, Ok(()));
        assert_eq!(held(&world, player, RESIN), 10);
        assert_eq!(held(&world, player, ORE), 2);
        assert!(!remain(&world, chest));
    }

    #[test]
    fn a_double_blossom_chest_claim_pays_twice_the_resin_and_grants_two_rolls() {
        let (mut world, player, chest) = blossom_world(RESIN_BLOSSOM_CHEST);
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(RESIN, 50)], reason);

        let claimed = claim_blossom_chest(
            &mut world,
            player,
            chest,
            InteractOp::Finish,
            ResinCostType::NORMAL,
            2,
        );

        assert_eq!(claimed, Ok(()));
        assert_eq!(held(&world, player, RESIN), 10);
        assert_eq!(held(&world, player, ORE), 4);
        assert!(!remain(&world, chest));
    }

    #[test]
    fn a_transient_resin_blossom_chest_claim_pays_one_transient_resin_for_three_rolls() {
        let (mut world, player, chest) = blossom_world(RESIN_BLOSSOM_CHEST);
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(TRANSIENT_RESIN, 1)], reason);

        let claimed = claim_blossom_chest(
            &mut world,
            player,
            chest,
            InteractOp::Finish,
            ResinCostType::TIMING,
            1,
        );

        assert_eq!(claimed, Ok(()));
        assert_eq!(held(&world, player, TRANSIENT_RESIN), 0);
        assert_eq!(held(&world, player, ORE), 6);
    }

    #[test]
    fn a_primogem_blossom_chest_claim_pays_and_counts_todays_resin_purchase() {
        let (mut world, player, chest) = blossom_world(RESIN_BLOSSOM_CHEST);
        world.entity_mut(player).insert(ResinRecord::default());
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(PRIMOGEM, 1_000)], reason);
        let claim = |world: &mut World| {
            claim_blossom_chest(
                world,
                player,
                chest,
                InteractOp::Finish,
                ResinCostType::HCOIN,
                1,
            )
        };

        assert_eq!(claim(&mut world), Ok(()));

        assert_eq!(held(&world, player, PRIMOGEM), 950);
        assert_eq!(held(&world, player, ORE), 6);
        let bought = world
            .get::<ResinRecord>(player)
            .map(|record| record.bought_today);
        assert_eq!(bought, Some(1));
    }

    #[test]
    fn a_primogem_claim_past_the_days_purchases_is_refused_and_charges_nothing() {
        let (mut world, player, chest) = blossom_world(RESIN_BLOSSOM_CHEST);
        let spent = ResinRecord { bought_today: 6, ..ResinRecord::default() };
        world.entity_mut(player).insert(spent);
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(PRIMOGEM, 1_000)], reason);

        let refused = claim_blossom_chest(
            &mut world,
            player,
            chest,
            InteractOp::Finish,
            ResinCostType::HCOIN,
            1,
        );

        assert_eq!(refused, Err(Retcode::RESIN_BOUGHT_COUNT_EXCEEDED));
        assert_eq!(held(&world, player, PRIMOGEM), 1_000);
        assert!(remain(&world, chest));
    }

    #[test]
    fn a_blossom_chest_claim_short_of_resin_or_condensed_resin_is_resin_not_enough() {
        let (mut world, player, chest) = blossom_world(RESIN_BLOSSOM_CHEST);
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(RESIN, 19)], reason);
        let claim = |world: &mut World, cost_type| {
            claim_blossom_chest(world, player, chest, InteractOp::Finish, cost_type, 1)
        };

        let short = claim(&mut world, ResinCostType::NORMAL);
        let condensed_short = claim(&mut world, ResinCostType::CONDENSE);

        assert_eq!(short, Err(Retcode::RESIN_NOT_ENOUGH));
        assert_eq!(condensed_short, Err(Retcode::RESIN_NOT_ENOUGH));
        assert_eq!(held(&world, player, RESIN), 19);
        assert_eq!(held(&world, player, ORE), 0);
        assert!(remain(&world, chest));
    }

    #[test]
    fn an_item_reward_is_granted_as_planned_and_none_grants_nothing() {
        let (mut world, player) = world_at(1);
        let items = vec![ItemCount { item: ORE, count: 1 }];
        let reward = InteractReward::Items { items: items.clone(), limit: ItemLimit::Gather };
        assert_eq!(reward_items(&mut world, player, &reward), Ok(items));
        let none = reward_items(&mut world, player, &InteractReward::None);
        assert_eq!(none, Ok(Vec::new()));
    }

    /// The statue world's player with a general reward that qualifies it and no scene.
    fn general_reward_world(reward: GeneralReward) -> (World, Entity, Entity) {
        let (mut world, player, _) = statue_world();
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<ResinRules>();
        world.init_resource::<DropConfig>();
        let gadget = Gadget {
            gadget_id: GadgetId(70_360_163),
            kind: GadgetType::GeneralRewardPoint,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };

        let state = GadgetStateComp(GadgetState::DEFAULT);
        let gadget = world
            .spawn((gadget, state, Interactable::Enabled, reward))
            .id();

        (world, player, gadget)
    }

    fn remaining(world: &World, gadget: Entity) -> bool {
        world
            .get::<GeneralReward>(gadget)
            .is_some_and(|reward| reward.remaining.contains(&STATUE_UID))
    }

    #[test]
    fn a_general_reward_take_grants_its_reward_once_and_a_start_only_checks() {
        let reward = GeneralReward::for_players(TAKE_REWARD, [STATUE_UID].into());
        let (mut world, player, gadget) = general_reward_world(reward);
        let take = |world: &mut World, op| {
            take_general_reward(world, player, gadget, op, ResinCostType::NORMAL)
        };

        assert_eq!(take(&mut world, InteractOp::Start), Ok(()));
        assert_eq!(held(&world, player, ORE), 0);
        assert_eq!(take(&mut world, InteractOp::Finish), Ok(()));
        assert_eq!(held(&world, player, ORE), 3);
        let again = take(&mut world, InteractOp::Finish);
        assert_eq!(again, Err(Retcode::GENERAL_REWARD_HAS_TAKEN));
        assert_eq!(held(&world, player, ORE), 3);
    }

    #[test]
    fn a_general_reward_take_pays_its_resin_and_refuses_when_short() {
        let reward = GeneralReward {
            resin: 20,
            ..GeneralReward::for_players(TAKE_REWARD, [STATUE_UID].into())
        };

        let (mut world, player, gadget) = general_reward_world(reward);
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(RESIN, 19)], reason);
        let take = |world: &mut World| {
            take_general_reward(
                world,
                player,
                gadget,
                InteractOp::Finish,
                ResinCostType::NORMAL,
            )
        };

        assert_eq!(take(&mut world), Err(Retcode::RESIN_NOT_ENOUGH));
        assert_eq!(held(&world, player, ORE), 0);
        assert!(remaining(&world, gadget));

        grant(&mut world, player, &[line(RESIN, 11)], reason);
        assert_eq!(take(&mut world), Ok(()));
        assert_eq!(held(&world, player, RESIN), 10);
        assert_eq!(held(&world, player, ORE), 3);
        assert!(!remaining(&world, gadget));
    }

    #[test]
    fn a_general_reward_drop_goes_to_the_bag_only_when_auto_picked() {
        let drop = RewardDrop {
            drop_id: LEVEL_30_CHEST.0,
            drop_num: 1,
            ..RewardDrop::default()
        };

        let reward = GeneralReward::for_drop(drop.clone(), [STATUE_UID].into());
        let (mut world, player, gadget) = general_reward_world(reward);
        let plan = |auto_pick| GeneralRewardPlan {
            gadget,
            uid: STATUE_UID,
            cost: None,
            reward_id: RewardId(0),
            drop: Some(drop.clone()),
            auto_pick,
            item_limit: ItemLimitType::NONE,
        };

        assert_eq!(pay_general_reward(&mut world, player, &plan(false)), Ok(()));
        assert_eq!(held(&world, player, ORE), 0);
        assert_eq!(pay_general_reward(&mut world, player, &plan(true)), Ok(()));
        assert_eq!(held(&world, player, ORE), 2);
    }

    /// A player of the statue world in scene 3, the week of `blossom_world`'s clock.
    fn boss_world() -> (World, Entity) {
        let (mut world, player, _) = statue_world();
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<DailyRules>();

        (world, player)
    }

    fn boss_claim(group_id: GroupId, take_num: u32) -> BossChestClaim {
        BossChestClaim {
            gadget: Entity::PLACEHOLDER,
            uid: STATUE_UID,
            scene_id: SceneId(3),
            group_id,
            config_id: ConfigId(259_005),
            resin: 60,
            take_num,
            drop: Some((LEVEL_30_CHEST, 1)),
            dungeon: None,
            item_limit: ItemLimitType::NONE,
        }
    }

    #[test]
    fn a_boss_chest_taken_its_take_num_times_this_week_is_refused() {
        let (mut world, player) = boss_world();
        let claim = boss_claim(GroupId(133_001_313), 1);
        let now = world.resource::<WallClock>().now();
        let mut records = DungeonRecords::default();
        let chests = SceneBossChests {
            last_take: now,
            takes: [((GroupId(133_001_313), ConfigId(259_005)), 1)].into(),
        };

        records.boss_chests.scenes.insert(SceneId(3), chests);
        world.entity_mut(player).insert(records);

        let refused = boss_chest_cost(&world, player, &claim);
        let more = boss_chest_cost(&world, player, &BossChestClaim { take_num: 2, ..claim });

        assert_eq!(refused, Err(Retcode::BOSS_CHEST_WEEK_NUM_LIMIT));
        let full = WeeklyBossCost { resin: 60, discounted: false };
        assert_eq!(more, Ok(full));
    }

    #[test]
    fn a_weekly_boss_chest_costs_half_for_the_weeks_first_three_claims() {
        let (mut world, player) = boss_world();
        let weekly = boss_claim(GroupId(133_002_259), 1);
        let other = boss_claim(GroupId(133_001_313), 1);

        let halved = boss_chest_cost(&world, player, &weekly).unwrap();
        let plain = boss_chest_cost(&world, player, &other).unwrap();
        for _ in 0..3 {
            count_weekly_discount(&mut world, player);
        }

        let spent = boss_chest_cost(&world, player, &weekly).unwrap();

        let cost = |resin, discounted| WeeklyBossCost { resin, discounted };
        assert_eq!(halved, cost(30, true));
        assert_eq!(plain, cost(60, false));
        assert_eq!(spent, cost(60, false));
    }

    /// `boss_world` with ResinRules and Childe's chest qualifying the player, and its claim.
    fn dungeon_boss_world() -> (World, Entity, BossChestClaim) {
        let (mut world, player) = boss_world();
        world.init_resource::<ResinRules>();
        let chest = BossChest {
            qualify: [STATUE_UID].into(),
            remain: [STATUE_UID].into(),
            dead_time: u32::MAX,
            dead_level: 30,
        };

        let gadget = world.spawn(chest).id();
        let claim = BossChestClaim {
            gadget,
            scene_id: SceneId(20_034),
            dungeon: Some(WEEKLY_BOSS_DUNGEON),
            ..boss_claim(GroupId(220_034_001), 1)
        };

        (world, player, claim)
    }

    #[test]
    fn a_dungeon_boss_chest_claim_pays_the_discount_grants_the_roll_and_fills_its_serial() {
        let (mut world, player, claim) = dungeon_boss_world();
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut world, player, &[line(RESIN, 60)], reason);

        let claimed = take_boss_chest(&mut world, player, &claim, InteractOp::Finish);

        assert_eq!(claimed, Ok(()));
        assert_eq!(held(&world, player, RESIN), 30);
        assert_eq!(held(&world, player, ORE), 2);
        assert!(dungeon_boss_chest_full(&world, player, WEEKLY_BOSS_DUNGEON));
        let records = world.get::<DungeonRecords>(player).unwrap();
        assert_eq!(records.weekly_boss.discounts_used, 1);
        assert!(records.boss_chests.scenes.is_empty());
        let chest = world.get::<BossChest>(claim.gadget).unwrap();
        assert!(chest.remain.is_empty());
    }

    #[test]
    fn an_open_world_boss_chest_takes_original_resin_only_with_condensed_resin_held() {
        let (mut world, player, claim) = dungeon_boss_world();
        let claim = BossChestClaim {
            scene_id: SceneId(3),
            group_id: GroupId(133_001_313),
            resin: 40,
            dungeon: None,
            ..claim
        };

        let reason = ActionReason::new(ActionReasonType::GM);
        let take = |world: &mut World| take_boss_chest(world, player, &claim, InteractOp::Finish);
        grant(
            &mut world,
            player,
            &[line(RESIN, 30), line(CONDENSED_RESIN, 1)],
            reason,
        );

        let short = take(&mut world);
        grant(&mut world, player, &[line(RESIN, 10)], reason);
        let claimed = take(&mut world);

        assert_eq!(short, Err(Retcode::RESIN_NOT_ENOUGH));
        assert_eq!(claimed, Ok(()));
        assert_eq!(held(&world, player, RESIN), 0);
        assert_eq!(held(&world, player, CONDENSED_RESIN), 1);
        assert_eq!(held(&world, player, ORE), 2);
    }

    #[test]
    fn a_dungeon_boss_chest_refuses_its_taken_serial_before_the_resin_and_charges_nothing() {
        let (mut world, player, claim) = dungeon_boss_world();
        let reason = ActionReason::new(ActionReasonType::GM);
        let take = |world: &mut World| take_boss_chest(world, player, &claim, InteractOp::Finish);
        grant(&mut world, player, &[line(RESIN, 60)], reason);
        let first = take(&mut world);
        let rest = Cost(vec![line(RESIN, 30)]);
        let token = check_cost(&world, player, &rest, ActionReasonType::GM).unwrap();
        pay(&mut world, token);

        let broke = take(&mut world);
        grant(&mut world, player, &[line(RESIN, 60)], reason);
        let held_resin = take(&mut world);

        assert_eq!(first, Ok(()));
        assert_eq!(broke, Err(Retcode::BOSS_CHEST_WEEK_NUM_LIMIT));
        assert_eq!(held_resin, Err(Retcode::BOSS_CHEST_WEEK_NUM_LIMIT));
        assert_eq!(held(&world, player, RESIN), 60);
        assert_eq!(held(&world, player, ORE), 2);
    }
}
