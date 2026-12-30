//! Avatar exp, upgrades with exp books and promotion.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AvatarExtraLevelUpgradeReq, AvatarExtraLevelUpgradeRsp,
    AvatarPromoteGetRewardReq, AvatarPromoteGetRewardRsp, AvatarPromoteReq, AvatarPromoteRsp,
    ProudSkillChangeNotify, Retcode,
};
use open_shen_resources::{
    AvatarPromoteRow, AvatarTables, ConstValues, ItemUseOp, MaterialRow, MaterialType, QualityType,
    reward,
};
use open_shen_types::{AvatarId, Guid, ItemCount, ItemId, ItemLimitType, QuestId, RewardId};

use super::{AvatarCore, AvatarDepots, by_guid, info, props, skill};
use crate::basic::open_state::OpenStateId;
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{
    ActionReason, Cost, CostToken, check_and_record_reward, check_cost, check_grant, grant, pay,
};

pub(super) const MORA: ItemId = ItemId(202);
const OPEN_STATE_AVATAR_PROMOTE: OpenStateId = OpenStateId(3);
const UPGRADE_COST_RATIO: &str = "CONST_VALUE_AVATAR_UPGRADE_COST_RATIO";

#[derive(Debug, PartialEq, Eq)]
pub struct AvatarExpOutcome {
    pub old_level: u32,
    pub new_level: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ExpApplied {
    pub level: u32,
    pub exp: u32,
}

/// Promote levels whose reward was taken.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenPromoteRewards(pub BTreeSet<u32>);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GmLevelError {
    #[error("not a formal avatar")]
    NotFormal,
    #[error("level must be in 1..={0}")]
    OutOfRange(u32),
}

/// Built only by `check_upgrade`.
#[derive(Debug)]
pub struct UpgradePlan {
    avatar: Entity,
    exp: u32,
    cost: CostToken,
}

/// Built only by `check_promote`.
#[derive(Debug)]
pub struct PromotePlan {
    avatar: Entity,
    cost: CostToken,
}

/// Built only by `check_extra_level`.
#[derive(Debug)]
pub struct ExtraLevelPlan {
    avatar: Entity,
    to_level: u32,
    cost: CostToken,
}

/// Zeroed at the cap, held at the row's exp with no next row.
pub(crate) fn apply_exp(
    required: &dyn Fn(u32) -> Option<u32>,
    level: u32,
    exp: u32,
    max_level: u32,
    gain: u32,
) -> ExpApplied {
    let mut applied = ExpApplied { level, exp: exp.saturating_add(gain) };
    while applied.level < max_level {
        let Some(need) = required(applied.level) else {
            break;
        };

        if applied.exp < need {
            break;
        }

        if required(applied.level + 1).is_none() {
            applied.exp = need;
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

/// The exp of every level below `level`.
fn total_exp_to(tables: &AvatarTables, level: u32) -> u32 {
    (1..level)
        .filter_map(|below| tables.levels.get(below))
        .fold(0, |total, row| total.saturating_add(row.exp))
}

/// Exp up to `level`, never lowered.
pub(crate) fn raise_to_level(world: &mut World, avatar: Entity, level: u32) {
    let Some(core) = world.get::<AvatarCore>(avatar).copied() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let held = total_exp_to(data.avatar(), core.level).saturating_add(core.exp);
    let needed = total_exp_to(data.avatar(), level);
    if core.level < level && needed > held {
        add_exp(world, avatar, needed - held);
    }
}

/// The `unlockMaxLevel` of the avatar's current promote row.
pub fn max_level(tables: &AvatarTables, avatar_id: AvatarId, promote_level: u32) -> Option<u32> {
    promote_row(tables, avatar_id, promote_level).map(|row| row.unlock_max_level)
}

fn promote_row(
    tables: &AvatarTables,
    avatar_id: AvatarId,
    promote_level: u32,
) -> Option<&AvatarPromoteRow> {
    let promote_id = tables.avatars.get(avatar_id)?.avatar_promote_id;
    tables
        .promotes
        .get(promote_id)
        .iter()
        .find(|row| row.promote_level == promote_level)
}

/// `None` for other qualities.
fn upgrade_cost_ratio(consts: &ConstValues, quality: QualityType) -> Option<f32> {
    let slot = match quality {
        QualityType::OrangeSp => 0,
        QualityType::Orange => 1,
        QualityType::Purple => 2,
        _ => return None,
    };
    let ratio: f32 = consts.get(UPGRADE_COST_RATIO)?.get(slot)?.parse().ok()?;

    (ratio.abs() > f32::EPSILON).then_some(ratio)
}

/// The exp of one exp book: one `MATERIAL_EXP_FRUIT` use, `ITEM_USE_ADD_EXP`.
fn book_exp(row: &MaterialRow) -> Option<u32> {
    let [item_use] = row.item_use.as_slice() else {
        return None;
    };

    if row.material_type != MaterialType::ExpFruit || item_use.use_op != ItemUseOp::AddExp {
        return None;
    }

    item_use.use_param.first()?.parse().ok()
}

/// Walks the level table up to the promote cap and sends the changed props.
pub fn add_exp(world: &mut World, avatar: Entity, exp: u32) -> AvatarExpOutcome {
    let (Some(avatar_id), Some(before)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return AvatarExpOutcome { old_level: 0, new_level: 0 };
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let max = max_level(tables, avatar_id, before.promote_level).unwrap_or(before.level);
    let required = |level| tables.levels.get(level).map(|row| row.exp);
    let applied = apply_exp(&required, before.level, before.exp, max, exp);

    let after = AvatarCore { level: applied.level, exp: applied.exp, ..before };
    if after != before {
        world.entity_mut(avatar).insert(after);
    }

    if after.level != before.level {
        props::rebuild_base(world, avatar);
        info::write_scene_info(world, avatar);
    }

    info::send_changed_props(world, avatar, &before);

    if after.level != before.level {
        emit_level_up(world, avatar, before.level, after.level);
    }

    AvatarExpOutcome { old_level: before.level, new_level: after.level }
}

fn emit_level_up(world: &mut World, avatar: Entity, old_level: u32, new_level: u32) {
    let (Some((player, _)), Some(guid)) = (
        owner_of(world, avatar),
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
    ) else {
        return;
    };
    let kind = PlayerEventKind::AvatarLevelUp { guid, old_level, new_level };
    emit_player(world, player, kind);
}

pub fn check_upgrade(
    world: &World,
    player: Entity,
    guid: Guid,
    item: ItemId,
    count: u32,
) -> Result<UpgradePlan, Retcode> {
    if count == 0 {
        return Err(Retcode::ITEM_COUNT_IS_ZERO);
    }

    let avatar = by_guid(world, player, guid).ok_or(Retcode::FAIL)?;
    let (Some(avatar_id), Some(core)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return Err(Retcode::FAIL);
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let max = max_level(tables, avatar_id, core.promote_level).ok_or(Retcode::FAIL)?;
    if core.level >= max {
        return Err(Retcode::FAIL);
    }

    let book = data
        .item()
        .materials
        .get(item)
        .and_then(book_exp)
        .ok_or(Retcode::FAIL)?;
    let quality = tables
        .avatars
        .get(avatar_id)
        .ok_or(Retcode::FAIL)?
        .quality_type;
    let ratio = upgrade_cost_ratio(&data.item().const_values, quality).ok_or(Retcode::FAIL)?;
    let gain = book.checked_mul(count).ok_or(Retcode::FAIL)?;
    // Float to int saturates at the u32 max.
    let mora = ((gain as f32 * ratio) as u32).max(1);
    let cost = Cost(vec![
        ItemCount { item, count },
        ItemCount { item: MORA, count: mora },
    ]);
    let cost = check_cost(world, player, &cost, ActionReasonType::AVATAR_UPGRADE)?;

    let total = total_exp_to(tables, core.level).saturating_add(core.exp);
    let cap_exp = total_exp_to(tables, max);
    if book != 0 && cap_exp.saturating_add(book) <= total.saturating_add(gain) {
        return Err(Retcode::FAIL);
    }

    Ok(UpgradePlan { avatar, exp: gain, cost })
}

pub fn upgrade(world: &mut World, plan: UpgradePlan) -> AvatarExpOutcome {
    pay(world, plan.cost);
    add_exp(world, plan.avatar, plan.exp)
}

/// `check_upgrade` then `upgrade` per item.
///
/// The first refusal stops the rest, earlier ones stay.
pub fn upgrade_in_order(
    world: &mut World,
    player: Entity,
    guid: Guid,
    items: &[(ItemId, u32)],
) -> (Option<u32>, Retcode) {
    let mut new_level = None;
    for &(item, count) in items {
        match check_upgrade(world, player, guid, item, count) {
            Ok(plan) => new_level = Some(upgrade(world, plan).new_level),
            Err(retcode) => return (new_level, retcode),
        }
    }

    (new_level, Retcode::SUCC)
}

pub fn check_promote(world: &World, player: Entity, guid: Guid) -> Result<PromotePlan, Retcode> {
    if !crate::basic::is_open(world, player, OPEN_STATE_AVATAR_PROMOTE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let avatar = by_guid(world, player, guid).ok_or(Retcode::FAIL)?;
    let (Some(avatar_id), Some(core)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return Err(Retcode::FAIL);
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let promote_id = tables
        .avatars
        .get(avatar_id)
        .ok_or(Retcode::FAIL)?
        .avatar_promote_id;
    let top = tables
        .promotes
        .get(promote_id)
        .iter()
        .map(|row| row.promote_level)
        .max()
        .unwrap_or(0);
    if core.promote_level >= top {
        return Err(Retcode::AVATAR_ON_MAX_BREAK_LEVEL);
    }

    let current = promote_row(tables, avatar_id, core.promote_level).ok_or(Retcode::FAIL)?;
    if core.level < current.unlock_max_level {
        return Err(Retcode::AVATAR_LEVEL_LESS_THAN);
    }

    let next = promote_row(tables, avatar_id, core.promote_level + 1).ok_or(Retcode::FAIL)?;
    if crate::basic::level(world, player) < next.required_player_level {
        return Err(Retcode::PLAYER_LEVEL_LESS_THAN);
    }

    let mut cost = Cost(next.cost_items.clone());
    if next.scoin_cost > 0 {
        cost.0
            .push(ItemCount { item: MORA, count: next.scoin_cost });
    }

    let reason = ActionReasonType::AVATAR_PROMOTE;
    let cost =
        check_cost(world, player, &cost, reason).map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;

    Ok(PromotePlan { avatar, cost })
}

/// Raises the cap, opens the inherent proud skills now reached and rebuilds the base props.
pub fn promote(world: &mut World, plan: PromotePlan) {
    let PromotePlan { avatar, cost } = plan;
    let Some(before) = world.get::<AvatarCore>(avatar).copied() else {
        return;
    };

    pay(world, cost);
    set_promote_level(world, avatar, before, before.promote_level + 1);
}

fn set_promote_level(world: &mut World, avatar: Entity, before: AvatarCore, promote_level: u32) {
    let proud_before = inherent_proud(world, avatar);
    let extra_before = skill::extra_index_of(world, avatar);

    let after = AvatarCore { promote_level, ..before };
    world.entity_mut(avatar).insert(after);
    let data = world.resource::<GameData>().0.clone();
    super::open_depots(world, avatar, data.avatar());
    props::rebuild_base(world, avatar);
    props::rebuild_talent(world, avatar);
    info::write_scene_info(world, avatar);

    info::send_changed_props(world, avatar, &before);
    if inherent_proud(world, avatar) != proud_before {
        send_proud_skill_change(world, avatar);
    }

    skill::notify_extra_levels(world, avatar, &extra_before);
    emit_promoted(world, avatar, promote_level);
}

/// Opens the special proud skills that waited on `quest`, now finished.
///
/// True when an avatar gained one.
pub fn open_special_prouds(world: &mut World, player: Entity, quest: QuestId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let mut opened = false;
    for avatar in super::avatars(world, player) {
        let depot = world
            .get::<AvatarDepots>(avatar)
            .and_then(|depots| data.avatar().skill_depots.get(depots.current));
        if !depot.is_some_and(|row| row.waits_on(quest)) {
            continue;
        }

        let proud_before = inherent_proud(world, avatar);
        let extra_before = skill::extra_index_of(world, avatar);
        super::open_depots(world, avatar, data.avatar());
        if inherent_proud(world, avatar) == proud_before {
            continue;
        }

        props::rebuild_talent(world, avatar);
        info::write_scene_info(world, avatar);
        send_proud_skill_change(world, avatar);
        skill::notify_extra_levels(world, avatar, &extra_before);
        opened = true;
    }

    opened
}

/// The special ones included.
pub(crate) fn inherent_proud(world: &World, avatar: Entity) -> Vec<u32> {
    world
        .get::<AvatarDepots>(avatar)
        .and_then(AvatarDepots::current_state)
        .into_iter()
        .flat_map(|depot| &depot.inherent_proud)
        .map(|proud| proud.0)
        .collect()
}

fn send_proud_skill_change(world: &mut World, avatar: Entity) {
    let (Some((_, uid)), Some(guid), Some(depot)) = (
        owner_of(world, avatar),
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
        world
            .get::<AvatarDepots>(avatar)
            .map(|depots| depots.current),
    ) else {
        return;
    };
    // The message has no special list: the client sorts these by each row's type.
    let notify = ProudSkillChangeNotify {
        proud_skill_list: inherent_proud(world, avatar),
        skill_depot_id: depot.0,
        avatar_guid: guid.0,
        entity_id: info::entity_id(world, avatar),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn emit_promoted(world: &mut World, avatar: Entity, promote_level: u32) {
    let (Some((player, _)), Some(guid)) = (
        owner_of(world, avatar),
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
    ) else {
        return;
    };
    let kind = PlayerEventKind::AvatarPromoted { guid, promote_level };
    emit_player(world, player, kind);
}

pub(crate) fn on_avatar_promote(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarPromoteReq,
) -> AvatarPromoteRsp {
    let retcode = match check_promote(world, ctx.player, Guid(req.guid)) {
        Ok(plan) => {
            promote(world, plan);
            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };
    AvatarPromoteRsp {
        retcode: retcode.0,
        guid: req.guid,
        ..Default::default()
    }
}

/// The 7.2 client's own check: the top promote row, at its cap, and a step from this level.
pub fn check_extra_level(
    world: &World,
    player: Entity,
    guid: Guid,
) -> Result<ExtraLevelPlan, Retcode> {
    let avatar = by_guid(world, player, guid).ok_or(Retcode::FAIL)?;
    let (Some(avatar_id), Some(core)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return Err(Retcode::FAIL);
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let current = promote_row(tables, avatar_id, core.promote_level).ok_or(Retcode::FAIL)?;
    let at_top = promote_row(tables, avatar_id, core.promote_level + 1).is_none();
    if !at_top || core.level < current.unlock_max_level {
        return Err(Retcode::FAIL);
    }

    let step = tables.extra_levels.get(core.level).ok_or(Retcode::FAIL)?;
    let cost = Cost(step.cost_items.clone());
    let reason = ActionReasonType::AVATAR_EXTRA_LEVEL_UPGRADE;
    let cost = check_cost(world, player, &cost, reason)?;

    Ok(ExtraLevelPlan { avatar, to_level: step.to_level, cost })
}

/// Pays and sets the step's level with no exp.
///
/// Props, scene info and event as `add_exp`'s.
pub fn extra_level(world: &mut World, plan: ExtraLevelPlan) -> AvatarExpOutcome {
    let ExtraLevelPlan { avatar, to_level, cost } = plan;
    let Some(before) = world.get::<AvatarCore>(avatar).copied() else {
        return AvatarExpOutcome { old_level: 0, new_level: 0 };
    };

    pay(world, cost);

    set_level(world, avatar, before, to_level)
}

fn set_level(
    world: &mut World,
    avatar: Entity,
    before: AvatarCore,
    level: u32,
) -> AvatarExpOutcome {
    let after = AvatarCore { level, exp: 0, ..before };
    world.entity_mut(avatar).insert(after);
    props::rebuild_base(world, avatar);
    info::write_scene_info(world, avatar);
    info::send_changed_props(world, avatar, &before);
    emit_level_up(world, avatar, before.level, level);

    AvatarExpOutcome { old_level: before.level, new_level: level }
}

/// GM `BREAK` then `LEVEL`: promote raised a step at a time to the row `level` needs.
pub fn set_level_by_gm(
    world: &mut World,
    avatar: Entity,
    level: u32,
) -> Result<AvatarExpOutcome, GmLevelError> {
    let (Some(avatar_id), Some(mut core)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return Err(GmLevelError::NotFormal);
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let rows = tables
        .avatars
        .get(avatar_id)
        .map(|row| tables.promotes.get(row.avatar_promote_id))
        .unwrap_or_default();
    let top = rows
        .iter()
        .map(|row| row.unlock_max_level)
        .max()
        .unwrap_or(0);
    let needed = rows
        .iter()
        .filter(|row| row.unlock_max_level >= level)
        .map(|row| row.promote_level)
        .min();
    let Some(needed) = needed.filter(|_| level > 0) else {
        return Err(GmLevelError::OutOfRange(top));
    };

    for promote_level in core.promote_level + 1..=needed {
        set_promote_level(world, avatar, core, promote_level);
        core.promote_level = promote_level;
    }

    if level == core.level {
        return Ok(AvatarExpOutcome { old_level: level, new_level: level });
    }

    Ok(set_level(world, avatar, core, level))
}

/// 7.2 only: the level reaches the client by `AvatarPropNotify`, both levels 0 on a refusal.
pub(crate) fn on_avatar_extra_level_upgrade(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarExtraLevelUpgradeReq,
) -> AvatarExtraLevelUpgradeRsp {
    let (retcode, old_level, cur_level) =
        match check_extra_level(world, ctx.player, Guid(req.avatar_guid)) {
            Ok(plan) => {
                let raised = extra_level(world, plan);
                (Retcode::SUCC, raised.old_level, raised.new_level)
            }
            Err(retcode) => (retcode, 0, 0),
        };
    AvatarExtraLevelUpgradeRsp {
        retcode: retcode.0,
        avatar_guid: req.avatar_guid,
        old_level,
        cur_level,
        ..Default::default()
    }
}

/// Every refusal is `FAIL` but the bag check's own.
pub fn take_promote_reward(
    world: &mut World,
    player: Entity,
    guid: Guid,
    promote_level: u32,
) -> Result<RewardId, Retcode> {
    let avatar = by_guid(world, player, guid).ok_or(Retcode::FAIL)?;
    let (Some(avatar_id), Some(core)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar),
    ) else {
        return Err(Retcode::FAIL);
    };

    if core.promote_level < promote_level {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.avatar().avatars.get(avatar_id).ok_or(Retcode::FAIL)?;
    let reward_id = row
        .avatar_promote_reward_level_list
        .iter()
        .position(|level| *level == promote_level)
        .and_then(|index| row.avatar_promote_reward_id_list.get(index))
        .copied()
        .ok_or(Retcode::FAIL)?;
    let taken = world.get::<TakenPromoteRewards>(avatar);
    if taken.is_some_and(|taken| taken.0.contains(&promote_level)) {
        return Err(Retcode::FAIL);
    }

    let items = reward::items(&data, reward_id).map_err(|_| Retcode::FAIL)?;
    let reason = ActionReason::limited(
        ActionReasonType::AVATAR_PROMOTE_REWARD,
        ItemLimitType::AVATAR_PROMOTE_REWARD,
    );
    check_grant(world, player, &items, reason)?;
    if check_and_record_reward(world, player, reward_id, reason.item_limit) {
        grant(world, player, &items, reason);
    }

    let mut entity = world.entity_mut(avatar);
    let mut taken = entity
        .entry::<TakenPromoteRewards>()
        .or_default()
        .into_mut();
    taken.0.insert(promote_level);

    Ok(reward_id)
}

/// Every reward level of the row not taken, reached or not.
pub(super) fn pending_promote_rewards(world: &World, avatar: Entity) -> Vec<u32> {
    let Some(avatar_id) = world
        .get::<Avatar>(avatar)
        .filter(|_| super::is_formal(world, avatar))
        .map(|avatar| avatar.avatar_id)
    else {
        return Vec::new();
    };

    let Some(data) = world.get_resource::<GameData>() else {
        return Vec::new();
    };

    let Some(row) = data.0.avatar().avatars.get(avatar_id) else {
        return Vec::new();
    };

    let taken = world.get::<TakenPromoteRewards>(avatar);

    row.avatar_promote_reward_level_list
        .iter()
        .copied()
        .filter(|level| !taken.is_some_and(|taken| taken.0.contains(level)))
        .collect()
}

/// The reward id is filled only on success.
pub(crate) fn on_avatar_promote_get_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarPromoteGetRewardReq,
) -> AvatarPromoteGetRewardRsp {
    let taken = take_promote_reward(world, ctx.player, Guid(req.avatar_guid), req.promote_level);
    AvatarPromoteGetRewardRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        avatar_guid: req.avatar_guid,
        promote_level: req.promote_level,
        reward_id: taken.map_or(0, |reward| reward.0),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::AvatarPropNotify;
    use open_shen_resources::{MultiTable, Table};
    use open_shen_types::{EntityId, FightProp, SkillDepotId};

    use super::*;
    use crate::avatar::avatar_info;
    use crate::avatar::{AddNotify, ObtainOutcome, WorldAvatarView, by_id, obtain};
    use crate::basic::props::{PlayerProp, set_prop};
    use crate::basic::testing::{
        AVATAR_EXP_7_2, GEM, HEROS_WIT, Harness, NOW, ORE, OTHER_AVATAR, PROMOTE_REWARD,
        SPECIAL_PROUD_QUEST, STELLA, WANDERERS_ADVICE, avatar_tables, test_pack,
    };
    use crate::item::{count, grant};

    fn required(level: u32) -> Option<u32> {
        AVATAR_EXP_7_2.get(level as usize - 1).copied()
    }

    fn with_avatar() -> (Harness, Entity, Guid) {
        avatar_in(Harness::spawned())
    }

    fn avatar_in(mut harness: Harness) -> (Harness, Entity, Guid) {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };

        harness.settle();
        harness.sent();
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();

        (harness, avatar, guid)
    }

    fn fund(harness: &mut Harness, items: &[(ItemId, u32)]) {
        let items: Vec<_> = items
            .iter()
            .map(|(item, count)| ItemCount { item: *item, count: *count })
            .collect();
        let player = harness.player;
        grant(
            &mut harness.world,
            player,
            &items,
            ActionReasonType::GM.into(),
        );
        harness.settle();
        harness.sent();
    }

    fn set_core(harness: &mut Harness, avatar: Entity, level: u32, exp: u32, promote_level: u32) {
        let mut core = *harness.world.get::<AvatarCore>(avatar).unwrap();
        core.level = level;
        core.exp = exp;
        core.promote_level = promote_level;
        harness.world.entity_mut(avatar).insert(core);
    }

    fn core(harness: &Harness, avatar: Entity) -> (u32, u32, u32) {
        let core = harness.world.get::<AvatarCore>(avatar).unwrap();
        (core.level, core.exp, core.promote_level)
    }

    #[test]
    fn six_heros_wits_take_an_avatar_from_1_to_19_with_13600_exp() {
        let applied = apply_exp(&required, 1, 0, 20, 6 * 20000);
        assert_eq!(applied, ExpApplied { level: 19, exp: 13600 });
    }

    #[test]
    fn exp_stops_at_the_promote_cap_and_is_zeroed_there() {
        let applied = apply_exp(&required, 1, 0, 20, 7 * 20000);
        assert_eq!(applied, ExpApplied { level: 20, exp: 0 });
        let short_cap = apply_exp(&required, 18, 100, 19, 13000);
        assert_eq!(short_cap, ExpApplied { level: 19, exp: 0 });
        let unwalked = apply_exp(&required, 3, 1699, 20, 0);
        assert_eq!(unwalked, ExpApplied { level: 3, exp: 1699 });
    }

    #[test]
    fn a_missing_next_level_row_stops_the_walk_with_the_exp_capped_at_the_row() {
        let applied = apply_exp(&required, 20, 0, 40, 30000);
        assert_eq!(applied, ExpApplied { level: 20, exp: 14875 });
    }

    #[test]
    fn the_cost_ratio_slot_follows_the_quality() {
        let rows = vec![open_shen_resources::ConstValueRow {
            name: UPGRADE_COST_RATIO.to_owned(),
            value: vec!["0.3".to_owned(), "0.2".to_owned(), "0.1".to_owned()],
        }];

        let consts = ConstValues::from_rows("consts", rows).unwrap();
        let ratio = |quality| upgrade_cost_ratio(&consts, quality);
        assert_eq!(ratio(QualityType::OrangeSp), Some(0.3));
        assert_eq!(ratio(QualityType::Orange), Some(0.2));
        assert_eq!(ratio(QualityType::Purple), Some(0.1));
        assert_eq!(ratio(QualityType::Blue), None);
    }

    #[test]
    fn upgrade_mora_is_one_fifth_of_the_exp_and_the_books_are_paid() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(HEROS_WIT, 6), (ItemId(202), 30000)]);
        let player = harness.player;
        let plan = check_upgrade(&harness.world, player, guid, HEROS_WIT, 6).unwrap();
        let outcome = upgrade(&mut harness.world, plan);
        assert_eq!(outcome, AvatarExpOutcome { old_level: 1, new_level: 19 });
        assert_eq!(core(&harness, avatar), (19, 13600, 0));
        assert_eq!(count(&harness.world, player, HEROS_WIT), 0);
        assert_eq!(count(&harness.world, player, ItemId(202)), 30000 - 24000);
    }

    #[test]
    fn an_upgrade_short_of_mora_or_books_is_refused_and_pays_nothing() {
        let (mut harness, _, guid) = with_avatar();
        fund(&mut harness, &[(HEROS_WIT, 2), (ItemId(202), 3999)]);
        let player = harness.player;
        let world = &harness.world;
        let short_mora = check_upgrade(world, player, guid, HEROS_WIT, 1);
        assert_eq!(short_mora.unwrap_err(), Retcode::SCOIN_NOT_ENOUGH);
        let short_books = check_upgrade(world, player, guid, HEROS_WIT, 3);
        assert_eq!(short_books.unwrap_err(), Retcode::ITEM_COUNT_NOT_ENOUGH);
        assert_eq!(count(world, player, HEROS_WIT), 2);
    }

    #[test]
    fn a_count_of_zero_a_non_book_and_a_stranger_s_avatar_are_refused() {
        let (mut harness, _, guid) = with_avatar();
        fund(&mut harness, &[(ORE, 5), (ItemId(202), 100_000)]);
        let player = harness.player;
        let world = &harness.world;
        let zero = check_upgrade(world, player, guid, WANDERERS_ADVICE, 0);
        assert_eq!(zero.unwrap_err(), Retcode::ITEM_COUNT_IS_ZERO);
        let ore = check_upgrade(world, player, guid, ORE, 1);
        assert_eq!(ore.unwrap_err(), Retcode::FAIL);
        let unknown = check_upgrade(world, player, Guid(guid.0 + 99), WANDERERS_ADVICE, 1);
        assert_eq!(unknown.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn an_upgrade_that_still_reaches_the_cap_without_one_book_is_refused() {
        let (mut harness, _, guid) = with_avatar();
        fund(&mut harness, &[(HEROS_WIT, 8), (ItemId(202), 100_000)]);
        let player = harness.player;
        let world = &harness.world;
        assert!(check_upgrade(world, player, guid, HEROS_WIT, 7).is_ok());
        let wasted = check_upgrade(world, player, guid, HEROS_WIT, 8);
        assert_eq!(wasted.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn a_refused_item_stops_the_rest_and_keeps_what_was_applied() {
        let (mut harness, avatar, guid) = with_avatar();
        let funds = [
            (HEROS_WIT, 8),
            (WANDERERS_ADVICE, 1),
            (ItemId(202), 100_000),
        ];
        fund(&mut harness, &funds);
        let player = harness.player;
        let items = [(HEROS_WIT, 1), (HEROS_WIT, 7), (WANDERERS_ADVICE, 1)];
        let fed = upgrade_in_order(&mut harness.world, player, guid, &items);

        assert_eq!(fed, (Some(8), Retcode::FAIL));
        assert_eq!(core(&harness, avatar), (8, 20000 - 15675, 0));
        assert_eq!(count(&harness.world, player, HEROS_WIT), 7);
        assert_eq!(count(&harness.world, player, WANDERERS_ADVICE), 1);
        assert_eq!(count(&harness.world, player, ItemId(202)), 100_000 - 4000);
    }

    #[test]
    fn a_refused_first_item_applies_nothing_and_reports_no_level() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(WANDERERS_ADVICE, 1), (ItemId(202), 1000)]);
        let player = harness.player;
        let items = [(HEROS_WIT, 0), (WANDERERS_ADVICE, 1)];
        let fed = upgrade_in_order(&mut harness.world, player, guid, &items);

        assert_eq!(fed, (None, Retcode::ITEM_COUNT_IS_ZERO));
        assert_eq!(core(&harness, avatar), (1, 0, 0));
        assert_eq!(count(&harness.world, player, WANDERERS_ADVICE), 1);
    }

    #[test]
    fn every_item_applied_answers_succ_with_the_last_level() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(WANDERERS_ADVICE, 3), (ItemId(202), 1000)]);
        let player = harness.player;
        let items = [(WANDERERS_ADVICE, 1), (WANDERERS_ADVICE, 2)];
        let fed = upgrade_in_order(&mut harness.world, player, guid, &items);

        assert_eq!(fed, (Some(3), Retcode::SUCC));
        assert_eq!(core(&harness, avatar), (3, 3000 - 2325, 0));
    }

    #[test]
    fn an_avatar_at_its_cap_cannot_be_upgraded() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(WANDERERS_ADVICE, 1), (ItemId(202), 1000)]);
        set_core(&mut harness, avatar, 20, 0, 0);
        let player = harness.player;
        let capped = check_upgrade(&harness.world, player, guid, WANDERERS_ADVICE, 1);
        assert_eq!(capped.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn a_level_up_sends_the_changed_props_rebuilds_the_base_and_emits_the_event() {
        let (mut harness, avatar, guid) = with_avatar();
        let before = harness.world.get::<PropSources>(avatar).unwrap();
        let base_hp = |sources: &PropSources| {
            let base = sources.get(PropSource::Base).unwrap();
            base.0
                .iter()
                .find(|(prop, _)| *prop == FightProp::BaseHp)
                .unwrap()
                .1
        };

        let hp_before = base_hp(before);

        let outcome = add_exp(&mut harness.world, avatar, 1000 + 1325 + 5);
        assert_eq!(outcome, AvatarExpOutcome { old_level: 1, new_level: 3 });
        let sources = harness.world.get::<PropSources>(avatar).unwrap();
        assert!((base_hp(sources) - 3.0 * hp_before).abs() < 0.01);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.guid, guid.0);

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarPropNotify]);
        let notify = AvatarPropNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(notify.avatar_guid, guid.0);
        let props: Vec<_> = notify.prop_map.into_iter().collect();
        assert_eq!(props, [(1001, 5), (4001, 3)]);
        harness.settle();
        let level_up = PlayerEventKind::AvatarLevelUp { guid, old_level: 1, new_level: 3 };
        assert!(harness.events().contains(&level_up));
    }

    #[test]
    fn exp_within_a_level_sends_only_the_exp_and_no_event() {
        let (mut harness, avatar, _) = with_avatar();
        add_exp(&mut harness.world, avatar, 10);
        let sent = harness.sent();
        let notify = AvatarPropNotify::try_from(sent[0].clone()).unwrap();
        let props: Vec<_> = notify.prop_map.into_iter().collect();
        assert_eq!(props, [(1001, 10)]);
        harness.settle();
        let levelled = harness
            .events()
            .into_iter()
            .any(|event| matches!(event, PlayerEventKind::AvatarLevelUp { .. }));
        assert!(!levelled);
    }

    #[test]
    fn promotion_needs_the_cap_level_and_the_player_level() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(GEM, 1), (ItemId(202), 20000)]);
        let player = harness.player;
        let below_cap = check_promote(&harness.world, player, guid);
        assert_eq!(below_cap.unwrap_err(), Retcode::AVATAR_LEVEL_LESS_THAN);

        set_core(&mut harness, avatar, 20, 0, 0);
        let rank_short = check_promote(&harness.world, player, guid);
        assert_eq!(rank_short.unwrap_err(), Retcode::PLAYER_LEVEL_LESS_THAN);

        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);
        assert!(check_promote(&harness.world, player, guid).is_ok());
    }

    #[test]
    fn a_promotion_short_of_any_cost_is_item_count_not_enough() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(GEM, 1), (ItemId(202), 100)]);
        set_core(&mut harness, avatar, 20, 0, 0);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);
        let short = check_promote(&harness.world, player, guid);
        assert_eq!(short.unwrap_err(), Retcode::ITEM_COUNT_NOT_ENOUGH);
    }

    #[test]
    fn the_top_promote_row_is_the_max_break_level() {
        let (mut harness, avatar, guid) = with_avatar();
        set_core(&mut harness, avatar, 40, 0, 1);
        let player = harness.player;
        let top = check_promote(&harness.world, player, guid);
        assert_eq!(top.unwrap_err(), Retcode::AVATAR_ON_MAX_BREAK_LEVEL);
    }

    #[test]
    fn promotion_pays_raises_the_cap_and_unlocks_the_inherent_proud_skill_of_that_level() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(GEM, 1), (ItemId(202), 20000)]);
        set_core(&mut harness, avatar, 20, 0, 0);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);
        harness.sent();
        let plan = check_promote(&harness.world, player, guid).unwrap();
        promote(&mut harness.world, plan);

        assert_eq!(core(&harness, avatar), (20, 0, 1));
        assert_eq!(count(&harness.world, player, GEM), 0);
        assert_eq!(count(&harness.world, player, ItemId(202)), 0);
        let depots = harness.world.get::<AvatarDepots>(avatar).unwrap();
        let prouds: Vec<_> = depots
            .current_state()
            .unwrap()
            .inherent_proud
            .iter()
            .map(|p| p.0)
            .collect();
        assert_eq!(prouds, [903_101, 903_201]);
        let data = harness.world.resource::<GameData>().0.clone();
        assert_eq!(max_level(data.avatar(), OTHER_AVATAR, 1), Some(40));

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::AvatarPropNotify,
                MessageKind::ProudSkillChangeNotify
            ]
        );
        let props = AvatarPropNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(props.prop_map.into_iter().collect::<Vec<_>>(), [(1002, 1)]);
        let proud = ProudSkillChangeNotify::try_from(sent[1].clone()).unwrap();
        assert_eq!(proud.avatar_guid, guid.0);
        assert_eq!(proud.skill_depot_id, SkillDepotId(9003).0);
        assert_eq!(proud.proud_skill_list, [903_101, 903_201]);
        assert_eq!(proud.entity_id, 0);
        harness.settle();
        let promoted = PlayerEventKind::AvatarPromoted { guid, promote_level: 1 };
        assert!(harness.events().contains(&promoted));
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.inherent_proud_skill_list, [903_101, 903_201]);
    }

    #[test]
    fn a_finished_quest_opens_the_special_proud_skill_that_waited_on_it() {
        let (mut harness, avatar, _) = with_avatar();
        let player = harness.player;
        harness.sent();
        let early = open_special_prouds(&mut harness.world, player, SPECIAL_PROUD_QUEST);
        assert!(harness.sent().is_empty());

        harness.finish_quest(SPECIAL_PROUD_QUEST.0);
        let first = open_special_prouds(&mut harness.world, player, SPECIAL_PROUD_QUEST);
        let again = open_special_prouds(&mut harness.world, player, SPECIAL_PROUD_QUEST);
        assert_eq!([early, first, again], [false, true, false]);

        let sent = harness.sent();
        let [change] = &sent[..] else {
            panic!("{sent:?}");
        };
        let change = ProudSkillChangeNotify::try_from(change.clone()).unwrap();
        assert_eq!(change.proud_skill_list, [903_101, 903_501]);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.inherent_proud_skill_list, [903_101]);
        assert_eq!(scene.special_proud_skill_list, [903_501]);
    }

    #[test]
    fn the_proud_skill_change_carries_the_entity_id_the_world_view_reads() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(GEM, 1), (ItemId(202), 20000)]);
        set_core(&mut harness, avatar, 20, 0, 0);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);
        let view = WorldAvatarView {
            entity_id: Some(|world, entity| {
                world
                    .get::<AvatarCore>(entity)
                    .map(|_| EntityId::from_raw(0x0800_0007))
            }),
            ..WorldAvatarView::default()
        };

        harness.world.insert_resource(view);
        harness.sent();

        let plan = check_promote(&harness.world, player, guid).unwrap();
        promote(&mut harness.world, plan);
        let sent = harness.sent();
        let proud = sent
            .iter()
            .find_map(|packet| ProudSkillChangeNotify::try_from(packet.clone()).ok())
            .unwrap();
        assert_eq!(proud.entity_id, 0x0800_0007);
    }

    #[test]
    fn the_promote_handler_answers_the_check_retcode() {
        let (mut harness, _, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarPromoteReq { guid: guid.0, ..Default::default() };
        let rsp = on_avatar_promote(&mut harness.world, &ctx, req);
        assert_eq!(rsp.retcode, Retcode::AVATAR_LEVEL_LESS_THAN.0);
        assert_eq!(rsp.guid, guid.0);
    }

    #[test]
    fn total_exp_to_a_level_sums_the_levels_below_it() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        assert_eq!(total_exp_to(data.avatar(), 1), 0);
        assert_eq!(total_exp_to(data.avatar(), 3), 2325);
        let empty = AvatarTables {
            levels: Table::default(),
            ..AvatarTables::default()
        };

        assert_eq!(total_exp_to(&empty, 20), 0);
    }

    #[test]
    fn a_promote_reward_is_listed_until_taken_and_granted_once() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        let pending = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(pending.pending_promote_reward_list, [1]);
        let early = take_promote_reward(&mut harness.world, player, guid, 1);
        assert_eq!(early, Err(Retcode::FAIL));

        set_core(&mut harness, avatar, 20, 0, 1);
        let taken = take_promote_reward(&mut harness.world, player, guid, 1);
        assert_eq!(taken, Ok(PROMOTE_REWARD));
        assert_eq!(count(&harness.world, player, ItemId(202)), 1000);
        let again = take_promote_reward(&mut harness.world, player, guid, 1);
        assert_eq!(again, Err(Retcode::FAIL));
        assert_eq!(count(&harness.world, player, ItemId(202)), 1000);
        let info = avatar_info(&harness.world, avatar).unwrap();
        assert!(info.pending_promote_reward_list.is_empty());

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        let info = avatar_info(&restored.world, avatar).unwrap();
        assert!(info.pending_promote_reward_list.is_empty());
    }

    #[test]
    fn a_level_without_a_reward_and_a_stranger_s_avatar_are_refused() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        set_core(&mut harness, avatar, 20, 0, 1);

        let unlisted = take_promote_reward(&mut harness.world, player, guid, 0);
        assert_eq!(unlisted, Err(Retcode::FAIL));
        let stranger = take_promote_reward(&mut harness.world, player, Guid(9), 1);
        assert_eq!(stranger, Err(Retcode::FAIL));
    }

    #[test]
    fn the_promote_reward_handler_echoes_the_request_and_names_the_reward_on_success() {
        let (mut harness, avatar, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarPromoteGetRewardReq {
            avatar_guid: guid.0,
            promote_level: 1,
            ..Default::default()
        };

        let refused = on_avatar_promote_get_reward(&mut harness.world, &ctx, req.clone());
        assert_eq!(refused.retcode, Retcode::FAIL.0);
        assert_eq!((refused.avatar_guid, refused.promote_level), (guid.0, 1));
        assert_eq!(refused.reward_id, 0);

        set_core(&mut harness, avatar, 20, 0, 1);
        let rsp = on_avatar_promote_get_reward(&mut harness.world, &ctx, req);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.reward_id, PROMOTE_REWARD.0);
    }

    fn base_hp(harness: &Harness, avatar: Entity) -> f32 {
        let sources = harness.world.get::<PropSources>(avatar).unwrap();
        let base = sources.get(PropSource::Base).unwrap();

        let (_, hp) = base
            .0
            .iter()
            .find(|(prop, _)| *prop == FightProp::BaseHp)
            .unwrap();
        *hp
    }

    #[test]
    fn an_extra_level_pays_the_row_and_raises_the_level_with_the_props_and_the_event() {
        let (mut harness, avatar, guid) = with_avatar();
        let level_1_hp = base_hp(&harness, avatar);
        fund(&mut harness, &[(STELLA, 3)]);
        set_core(&mut harness, avatar, 40, 0, 1);
        let player = harness.player;

        let plan = check_extra_level(&harness.world, player, guid).unwrap();
        let outcome = extra_level(&mut harness.world, plan);
        assert_eq!(outcome, AvatarExpOutcome { old_level: 40, new_level: 45 });
        assert_eq!(core(&harness, avatar), (45, 0, 1));
        assert_eq!(count(&harness.world, player, STELLA), 2);
        assert!((base_hp(&harness, avatar) - 45.0 * level_1_hp).abs() < 0.01);

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarPropNotify]);
        let notify = AvatarPropNotify::try_from(sent[0].clone()).unwrap();
        let props: Vec<_> = notify.prop_map.into_iter().collect();
        assert_eq!(props, [(4001, 45)]);
        harness.settle();
        let level_up = PlayerEventKind::AvatarLevelUp { guid, old_level: 40, new_level: 45 };
        assert!(harness.events().contains(&level_up));

        let plan = check_extra_level(&harness.world, player, guid).unwrap();
        extra_level(&mut harness.world, plan);
        assert_eq!(core(&harness, avatar), (50, 0, 1));
        assert_eq!(count(&harness.world, player, STELLA), 0);
    }

    #[test]
    fn an_extra_level_needs_the_top_promote_row_its_cap_and_a_row_for_the_level() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(STELLA, 5)]);
        let player = harness.player;
        let refusal = |harness: &Harness| check_extra_level(&harness.world, player, guid).err();

        set_core(&mut harness, avatar, 40, 0, 0);
        assert_eq!(refusal(&harness), Some(Retcode::FAIL));
        set_core(&mut harness, avatar, 39, 0, 1);
        assert_eq!(refusal(&harness), Some(Retcode::FAIL));
        set_core(&mut harness, avatar, 35, 0, 1);
        assert_eq!(refusal(&harness), Some(Retcode::FAIL));
        set_core(&mut harness, avatar, 42, 0, 1);
        assert_eq!(refusal(&harness), Some(Retcode::FAIL));
        set_core(&mut harness, avatar, 50, 0, 1);
        assert_eq!(refusal(&harness), Some(Retcode::FAIL));
        let stranger = check_extra_level(&harness.world, player, Guid(guid.0 + 99));
        assert_eq!(stranger.err(), Some(Retcode::FAIL));

        set_core(&mut harness, avatar, 45, 0, 1);
        assert_eq!(refusal(&harness), None);
    }

    #[test]
    fn an_extra_level_short_of_the_cost_answers_the_cost_retcode() {
        let (mut harness, avatar, guid) = with_avatar();
        fund(&mut harness, &[(STELLA, 1)]);
        set_core(&mut harness, avatar, 45, 0, 1);
        let player = harness.player;

        let short = check_extra_level(&harness.world, player, guid);
        assert_eq!(short.err(), Some(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!(count(&harness.world, player, STELLA), 1);
        assert_eq!(core(&harness, avatar), (45, 0, 1));
    }

    #[test]
    fn the_gm_level_raises_the_promote_level_to_the_lowest_row_that_allows_it() {
        let (mut harness, avatar, guid) = with_avatar();

        let outcome = set_level_by_gm(&mut harness.world, avatar, 30);

        let raised = AvatarExpOutcome { old_level: 1, new_level: 30 };
        assert_eq!(outcome, Ok(raised));
        assert_eq!(core(&harness, avatar), (30, 0, 1));
        let data = harness.world.resource::<GameData>().0.clone();
        let rebuilt = props::base_props(data.avatar(), OTHER_AVATAR, 30, 1).unwrap();
        let sources = harness.world.get::<PropSources>(avatar).unwrap();
        let base = sources.get(PropSource::Base).unwrap();
        assert!(rebuilt.0.iter().all(|prop| base.0.contains(prop)));

        let sent = harness.sent();
        let props: Vec<_> = sent
            .iter()
            .filter_map(|packet| AvatarPropNotify::try_from(packet.clone()).ok())
            .flat_map(|notify| notify.prop_map)
            .collect();
        assert_eq!(props, [(1002, 1), (4001, 30)]);
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert!(kinds.contains(&MessageKind::ProudSkillChangeNotify));
        harness.settle();
        let events = harness.events();
        let promoted = PlayerEventKind::AvatarPromoted { guid, promote_level: 1 };
        let level_up = PlayerEventKind::AvatarLevelUp { guid, old_level: 1, new_level: 30 };
        assert!(events.contains(&promoted));
        assert!(events.contains(&level_up));
    }

    #[test]
    fn the_gm_level_emits_one_promoted_event_for_each_promote_step() {
        let mut tables = avatar_tables();
        let promote_id = tables.avatars.get(OTHER_AVATAR).unwrap().avatar_promote_id;
        let row = |promote_level, unlock_max_level| AvatarPromoteRow {
            avatar_promote_id: promote_id,
            promote_level,
            unlock_max_level,
            ..Default::default()
        };

        tables.promotes =
            MultiTable::from_rows("promotes", vec![row(0, 20), row(1, 40), row(2, 50)]);
        let mut pack = test_pack();
        pack.set_avatar(tables);
        let harness = Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true);
        let (mut harness, avatar, guid) = avatar_in(harness);

        set_level_by_gm(&mut harness.world, avatar, 45).unwrap();

        assert_eq!(core(&harness, avatar), (45, 0, 2));
        harness.settle();
        let promoted: Vec<_> = harness
            .events()
            .into_iter()
            .filter_map(|event| match event {
                PlayerEventKind::AvatarPromoted { guid: promoted, promote_level }
                    if promoted == guid =>
                {
                    Some(promote_level)
                }
                _ => None,
            })
            .collect();
        assert_eq!(promoted, [1, 2]);
    }

    #[test]
    fn the_gm_level_keeps_a_promote_level_that_already_allows_it() {
        let (mut harness, avatar, _) = with_avatar();

        set_level_by_gm(&mut harness.world, avatar, 20).unwrap();
        assert_eq!(core(&harness, avatar), (20, 0, 0));

        set_core(&mut harness, avatar, 40, 0, 1);
        set_level_by_gm(&mut harness.world, avatar, 10).unwrap();
        assert_eq!(core(&harness, avatar), (10, 0, 1));
    }

    #[test]
    fn the_gm_level_refuses_zero_and_a_level_past_the_top_cap() {
        let (mut harness, avatar, _) = with_avatar();
        harness.sent();

        for refused in [0, 41] {
            let outcome = set_level_by_gm(&mut harness.world, avatar, refused);
            assert_eq!(outcome, Err(GmLevelError::OutOfRange(40)), "{refused}");
        }

        assert_eq!(core(&harness, avatar), (1, 0, 0));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn the_extra_level_handler_answers_both_levels_on_success_and_none_on_a_refusal() {
        let (mut harness, avatar, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarExtraLevelUpgradeReq { avatar_guid: guid.0, ..Default::default() };
        let refused = on_avatar_extra_level_upgrade(&mut harness.world, &ctx, req.clone());
        assert_eq!(refused.retcode, Retcode::FAIL.0);
        let levels = (refused.avatar_guid, refused.old_level, refused.cur_level);
        assert_eq!(levels, (guid.0, 0, 0));

        fund(&mut harness, &[(STELLA, 1)]);
        set_core(&mut harness, avatar, 40, 0, 1);
        let rsp = on_avatar_extra_level_upgrade(&mut harness.world, &ctx, req);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(
            (rsp.avatar_guid, rsp.old_level, rsp.cur_level),
            (guid.0, 40, 45)
        );
    }
}
