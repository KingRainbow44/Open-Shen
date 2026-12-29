//! Skill levels, constellations and inherent proud skills per skill depot.

pub(super) mod depot;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AvatarSkillChangeNotify, AvatarSkillMaxChargeCountNotify,
    AvatarSkillUpgradeReq, AvatarSkillUpgradeRsp, AvatarUnlockTalentNotify,
    ProudSkillExtraLevelNotify, Retcode, UnlockAvatarTalentReq, UnlockAvatarTalentRsp,
};
use open_shen_resources::{AvatarSkillDepotRow, AvatarTables, TalentMixin, TalentType};
use open_shen_types::{Guid, ItemCount, QuestId, SkillDepotId, SkillId, Uid};

use super::level::MORA;
use super::{AvatarCore, AvatarDepots, by_guid, info, props};
use crate::basic::cond::{self, CondKey, CondKind};
use crate::basic::open_state::OpenStateId;
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{Cost, CostToken, check_cost, flush_item_notifies, pay};

const ACTIVE_SKILL_MAX_LEVEL: &str = "CONST_VALUE_ACTIVE_SKILL_MAX_LEVEL";
const OPEN_STATE_AVATAR_TALENT: OpenStateId = OpenStateId(4);
/// The 7.2 client switches on the same value.
const TALENT_TYPE_AVATAR_SKILL: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProudSkillId(pub u32);

/// An `AvatarTalentExcelConfigData` id: one constellation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TalentId(pub u32);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DepotState {
    pub skill_levels: BTreeMap<SkillId, u32>,
    pub talents: BTreeSet<TalentId>,
    /// The special ones quests opened included, which the client lists apart.
    pub inherent_proud: BTreeSet<ProudSkillId>,
}

/// Built only by `check_skill_upgrade`.
#[derive(Debug)]
pub struct SkillPlan {
    avatar: Entity,
    skill: SkillId,
    cost: CostToken,
}

/// Built only by `check_unlock_talent`.
#[derive(Debug)]
pub struct TalentPlan {
    avatar: Entity,
    talent: TalentId,
    cost: CostToken,
}

/// Its checks before the payment.
pub fn check_skill_upgrade(
    world: &World,
    player: Entity,
    guid: Guid,
    skill: SkillId,
    old_level: u32,
) -> Result<SkillPlan, Retcode> {
    let avatar = by_guid(world, player, guid).ok_or(Retcode::FAIL)?;
    let (Some(core), Some(depot)) = (
        world.get::<AvatarCore>(avatar),
        world
            .get::<AvatarDepots>(avatar)
            .and_then(AvatarDepots::current_state),
    ) else {
        return Err(Retcode::FAIL);
    };

    let level = *depot.skill_levels.get(&skill).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let group = tables
        .skills
        .get(skill)
        .ok_or(Retcode::FAIL)?
        .proud_skill_group_id;
    if level != old_level {
        return Err(Retcode::FAIL);
    }

    if level >= active_skill_max_level(world) {
        return Err(Retcode::PROUD_SKILL_MAX_LEVEL);
    }

    let next = tables
        .proud_skills
        .iter()
        .find(|row| row.proud_skill_group_id == group && row.level == level + 1)
        .ok_or(Retcode::FAIL)?;
    if core.promote_level < next.break_level {
        return Err(Retcode::AVATAR_BREAK_LEVEL_LESS_THAN);
    }

    let mut cost = Vec::new();
    if next.coin_cost > 0 {
        cost.push(ItemCount { item: MORA, count: next.coin_cost });
    }

    cost.extend(next.cost_items.iter().copied());
    let cost = check_cost(world, player, &Cost(cost), ActionReasonType::UPGRADE_SKILL)?;

    Ok(SkillPlan { avatar, skill, cost })
}

/// `CONST_VALUE_ACTIVE_SKILL_MAX_LEVEL`, 0 without the row so nothing upgrades.
fn active_skill_max_level(world: &World) -> u32 {
    let data = &world.resource::<GameData>().0;
    data.item()
        .const_values
        .get(ACTIVE_SKILL_MAX_LEVEL)
        .and_then(|values| values.first())
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

/// Pays, raises the level and sends `AvatarSkillChangeNotify`, returning the new level.
pub fn upgrade_skill(world: &mut World, plan: SkillPlan) -> u32 {
    let SkillPlan { avatar, skill, cost } = plan;
    pay(world, cost);

    let Some(mut depots) = world.get::<AvatarDepots>(avatar).cloned() else {
        return 0;
    };

    let current = depots.current;
    let Some(level) = depots
        .depots
        .get_mut(&current)
        .and_then(|state| state.skill_levels.get_mut(&skill))
    else {
        return 0;
    };

    let old_level = *level;
    *level += 1;
    let new_level = *level;
    world.entity_mut(avatar).insert(depots);
    let change = SkillChange { skill, old_level, new_level };
    announce_skill_changes(world, avatar, current, &[change]);

    new_level
}

struct SkillChange {
    skill: SkillId,
    old_level: u32,
    new_level: u32,
}

/// Rebuilds the avatar, then a notify for each change and `SkillUpgraded` for each level gained.
fn announce_skill_changes(
    world: &mut World,
    avatar: Entity,
    depot: SkillDepotId,
    changes: &[SkillChange],
) {
    props::rebuild_talent(world, avatar);
    info::write_scene_info(world, avatar);

    let (Some((player, uid)), Some(guid)) = (
        owner_of(world, avatar),
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
    ) else {
        return;
    };

    for &SkillChange { skill, old_level, new_level } in changes {
        let notify = AvatarSkillChangeNotify {
            avatar_guid: guid.0,
            entity_id: info::entity_id(world, avatar),
            skill_depot_id: depot.0,
            avatar_skill_id: skill.0,
            old_level,
            cur_level: new_level,
            ..Default::default()
        };

        send(world, Recipient::Player(uid), notify);
        for level in old_level + 1..=new_level {
            let kind = PlayerEventKind::SkillUpgraded { guid, skill, level };
            emit_player(world, player, kind);
        }
    }
}

/// Base levels, without what constellations add.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SkillLevels {
    pub normal: u32,
    pub elemental: u32,
    pub burst: u32,
}

impl SkillLevels {
    /// Each level with its skill, `None` for a depot without the three slots.
    fn by_skill(self, depot: &AvatarSkillDepotRow) -> Option<[(SkillId, u32); 3]> {
        // A filled third slot is an alternate sprint.
        let &[normal, elemental, ..] = depot.skills.as_slice() else {
            return None;
        };

        Some([
            (normal, self.normal),
            (elemental, self.elemental),
            (depot.energy_skill, self.burst),
        ])
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum GmSkillError {
    #[error("the current skill depot lacks one of the three combat skills")]
    NoSkills,
    #[error("skill levels must be in 1..={0}")]
    OutOfRange(u32),
    #[error("skill level {level} needs ascension {needed}")]
    Ascension { level: u32, needed: u32 },
}

/// Sets the current depot's three skills for free, or none of them when one is refused.
pub(crate) fn set_skill_levels_by_gm(
    world: &mut World,
    avatar: Entity,
    levels: SkillLevels,
) -> Result<(), GmSkillError> {
    let (Some(core), Some(mut depots)) = (
        world.get::<AvatarCore>(avatar).copied(),
        world.get::<AvatarDepots>(avatar).cloned(),
    ) else {
        return Err(GmSkillError::NoSkills);
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let depot = depots.current;
    let targets = tables
        .skill_depots
        .get(depot)
        .and_then(|row| levels.by_skill(row))
        .ok_or(GmSkillError::NoSkills)?;
    let state = depots
        .depots
        .get_mut(&depot)
        .ok_or(GmSkillError::NoSkills)?;

    let max_level = active_skill_max_level(world);
    let mut changes = Vec::new();
    for (skill, new_level) in targets {
        let held = state
            .skill_levels
            .get_mut(&skill)
            .ok_or(GmSkillError::NoSkills)?;
        check_gm_level(tables, skill, new_level, max_level, core.promote_level)?;

        let old_level = std::mem::replace(held, new_level);
        if old_level != new_level {
            changes.push(SkillChange { skill, old_level, new_level });
        }
    }

    if !changes.is_empty() {
        world.entity_mut(avatar).insert(depots);
        announce_skill_changes(world, avatar, depot, &changes);
    }

    Ok(())
}

fn check_gm_level(
    tables: &AvatarTables,
    skill: SkillId,
    level: u32,
    max_level: u32,
    promote_level: u32,
) -> Result<(), GmSkillError> {
    let row = tables.skills.get(skill).ok_or(GmSkillError::NoSkills)?;
    let steps: Vec<_> = tables
        .proud_skills
        .iter()
        .filter(|step| step.proud_skill_group_id == row.proud_skill_group_id)
        .collect();
    // Rows run past the cap for constellation levels.
    let top = steps.iter().map(|step| step.level).max();
    let top = top.unwrap_or(1).min(max_level);
    if !(1..=top).contains(&level) {
        return Err(GmSkillError::OutOfRange(top));
    }

    let needed = steps
        .iter()
        .find(|step| step.level == level)
        .map_or(0, |step| step.break_level);
    if promote_level < needed {
        return Err(GmSkillError::Ascension { level, needed });
    }

    Ok(())
}

/// Its checks before the payment.
pub fn check_unlock_talent(
    world: &World,
    player: Entity,
    guid: Guid,
    talent: TalentId,
) -> Result<TalentPlan, Retcode> {
    if !crate::basic::is_open(world, player, OPEN_STATE_AVATAR_TALENT) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let avatar = by_guid(world, player, guid).ok_or(Retcode::FAIL)?;
    let depots = world.get::<AvatarDepots>(avatar).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let row = tables.talents.get(talent.0).ok_or(Retcode::FAIL)?;
    let in_depot = tables
        .skill_depots
        .get(depots.current)
        .is_some_and(|depot| talent.0 != 0 && depot.talents.contains(&talent.0));
    if !in_depot {
        return Err(Retcode::FAIL);
    }

    let state = depots.current_state().ok_or(Retcode::FAIL)?;
    if state.talents.contains(&talent) {
        return Err(Retcode::TALENT_ALREAY_UNLOCKED);
    }

    if row.prev_talent != 0 && !state.talents.contains(&TalentId(row.prev_talent)) {
        return Err(Retcode::PREV_TALENT_NOT_UNLOCKED);
    }

    let cost = Cost(vec![ItemCount {
        item: row.main_cost_item_id,
        count: row.main_cost_item_count,
    }]);

    let cost = check_cost(world, player, &cost, ActionReasonType::UNLOCK_TALENT)?;

    Ok(TalentPlan { avatar, talent, cost })
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConstellationError {
    #[error("the avatar has no current skill depot")]
    NoDepot,
    #[error("its skill depot has only {0} constellations")]
    PastDepot(usize),
    #[error("{0} constellations are unlocked already, and none are taken back")]
    BelowUnlocked(usize),
}

/// The talents `count` constellations hold: the depot's first `count`, `None` past its list.
pub fn constellation_talents(depot: &AvatarSkillDepotRow, count: usize) -> Option<Vec<TalentId>> {
    let talents: Vec<TalentId> = depot
        .talents
        .iter()
        .filter(|id| **id != 0)
        .take(count)
        .map(|id| TalentId(*id))
        .collect();
    (talents.len() == count).then_some(talents)
}

/// GM `TALENT UNLOCK` on each of the first `count` talents still locked, returning those unlocked.
pub fn unlock_constellations(
    world: &mut World,
    avatar: Entity,
    count: usize,
) -> Result<Vec<TalentId>, ConstellationError> {
    let data = world.resource::<GameData>().0.clone();
    let depots = world.get::<AvatarDepots>(avatar);
    let (Some(row), Some(state)) = (
        depots.and_then(|depots| data.avatar().skill_depots.get(depots.current)),
        depots.and_then(AvatarDepots::current_state),
    ) else {
        return Err(ConstellationError::NoDepot);
    };

    let unlocked = state.talents.len();
    if count < unlocked {
        return Err(ConstellationError::BelowUnlocked(unlocked));
    }

    let Some(talents) = constellation_talents(row, count) else {
        let listed = row.talents.iter().filter(|id| **id != 0).count();
        return Err(ConstellationError::PastDepot(listed));
    };

    let missing: Vec<TalentId> = talents
        .into_iter()
        .filter(|talent| !state.talents.contains(talent))
        .collect();
    for talent in &missing {
        add_talent(world, avatar, *talent);
    }

    Ok(missing)
}

/// Pays, then `add_talent`.
pub fn unlock_talent(world: &mut World, plan: TalentPlan) {
    let TalentPlan { avatar, talent, cost } = plan;
    pay(world, cost);
    // The client counts the items left as it hears of the unlock, for its red dot.
    if let Some((player, _)) = owner_of(world, avatar) {
        flush_item_notifies(world, player);
    }

    add_talent(world, avatar, talent);
}

/// Unlocks, rebuilds `Talent`, then the unlock and mixin notifies.
fn add_talent(world: &mut World, avatar: Entity, talent: TalentId) {
    let Some(mut depots) = world.get::<AvatarDepots>(avatar).cloned() else {
        return;
    };

    let current = depots.current;
    let state = depots.depots.entry(current).or_default();
    state.talents.insert(talent);
    let after = state.clone();
    let before = extra_index_of(world, avatar);
    world.entity_mut(avatar).insert(depots);
    props::rebuild_talent(world, avatar);
    info::write_scene_info(world, avatar);

    let (Some((player, uid)), Some(guid)) = (
        owner_of(world, avatar),
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
    ) else {
        return;
    };

    let entity_id = info::entity_id(world, avatar);
    let notify = AvatarUnlockTalentNotify {
        avatar_guid: guid.0,
        entity_id,
        skill_depot_id: current.0,
        talent_id: talent.0,
        ..Default::default()
    };

    send(world, Recipient::World { except: None }, notify);
    let unlocked = Unlocked { avatar, guid, uid, depot: current, talent };
    send_mixin_notifies(world, &unlocked, &before, &after);
    emit_player(
        world,
        player,
        PlayerEventKind::TalentUnlocked { guid, talent },
    );
}

struct Unlocked {
    avatar: Entity,
    guid: Guid,
    uid: Uid,
    depot: SkillDepotId,
    talent: TalentId,
}

/// The new talent's mixins in config order.
fn send_mixin_notifies(
    world: &mut World,
    unlocked: &Unlocked,
    old: &BTreeMap<u32, u32>,
    after: &DepotState,
) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let (Some(depot), Some(talent)) = (
        tables.skill_depots.get(unlocked.depot),
        tables.talents.get(unlocked.talent.0),
    ) else {
        return;
    };

    let new = extra_index_of(world, unlocked.avatar);
    let team = props::team_granted(world, unlocked.avatar);
    let charges = props::charge_deltas(tables, unlocked.depot, after, &team);
    for mixin in tables.open_configs.get(&talent.open_config) {
        match mixin {
            TalentMixin::AddTalentExtraLevel {
                talent_type: TalentType::AvatarSkill,
                talent_index,
                ..
            } => {
                let extra_level = new.get(talent_index).copied().unwrap_or(0);
                let moved = old.get(talent_index).copied().unwrap_or(0) != extra_level;
                if !moved || skill_at(depot, *talent_index).is_none() {
                    continue;
                }

                let notify = extra_level_notify(unlocked.guid, *talent_index, extra_level);
                send(world, Recipient::World { except: None }, notify);
            }
            TalentMixin::ModifySkillPoint { skill_id, .. } => {
                let Some(skill) = tables.skills.get(*skill_id) else {
                    continue;
                };

                let delta = charges.get(skill_id).copied().unwrap_or(0);
                let notify = AvatarSkillMaxChargeCountNotify {
                    avatar_guid: unlocked.guid.0,
                    skill_id: skill_id.0,
                    max_charge_count: max_charge_count(skill.max_charge_num, delta),
                    ..Default::default()
                };
                send(world, Recipient::Player(unlocked.uid), notify);
            }
            _ => {}
        }
    }
}

/// Never below 0.
pub(super) fn max_charge_count(max_charge_num: u32, delta: i32) -> u32 {
    max_charge_num.saturating_add_signed(delta)
}

fn extra_level_notify(
    guid: Guid,
    talent_index: u32,
    extra_level: u32,
) -> ProudSkillExtraLevelNotify {
    ProudSkillExtraLevelNotify {
        avatar_guid: guid.0,
        talent_type: TALENT_TYPE_AVATAR_SKILL,
        talent_index,
        extra_level,
        ..Default::default()
    }
}

/// Talents, inherent proud skills, then team talents.
pub(crate) fn extra_configs<'a>(
    tables: &'a AvatarTables,
    depot: &DepotState,
    team: &'a [GrantedTalent],
) -> Vec<&'a str> {
    let talents = depot
        .talents
        .iter()
        .filter_map(|talent| tables.talents.get(talent.0))
        .map(|row| row.open_config.as_str());
    let inherent = depot
        .inherent_proud
        .iter()
        .filter_map(|proud| tables.proud_skills.get(proud.0))
        .map(|row| row.open_config.as_str());
    let team = team.iter().map(|talent| talent.open_config.as_str());

    talents.chain(inherent).chain(team).collect()
}

/// `AddTalentExtraLevel` totals by `talentIndex`, `AvatarSkill` entries only.
fn extra_by_index(tables: &AvatarTables, configs: &[&str]) -> BTreeMap<u32, u32> {
    let mut extra = BTreeMap::new();
    let mixins = configs
        .iter()
        .filter(|config| !config.is_empty())
        .flat_map(|config| tables.open_configs.get(config));
    for mixin in mixins {
        if let TalentMixin::AddTalentExtraLevel {
            talent_type: TalentType::AvatarSkill,
            talent_index,

            extra_level,
        } = mixin
        {
            *extra.entry(*talent_index).or_default() += extra_level;
        }
    }

    extra
}

/// Index 0 or past `skills` is the energy skill, `None` for an empty slot.
fn skill_at(depot: &AvatarSkillDepotRow, index: u32) -> Option<SkillId> {
    let slot = index
        .checked_sub(1)
        .and_then(|slot| depot.skills.get(slot as usize));
    let skill = slot.copied().unwrap_or(depot.energy_skill);

    (skill.0 != 0).then_some(skill)
}

/// `proud_skill_extra_level_map`: proud skill group to the bonus of `configs`, uncapped.
pub fn extra_levels(
    depot: &AvatarSkillDepotRow,
    tables: &AvatarTables,
    configs: &[&str],
) -> BTreeMap<u32, u32> {
    let mut groups = BTreeMap::new();
    for (index, extra_level) in extra_by_index(tables, configs) {
        let group = skill_at(depot, index)
            .and_then(|skill| tables.skills.get(skill))
            .map_or(0, |row| row.proud_skill_group_id);
        if group != 0 && extra_level != 0 {
            *groups.entry(group).or_default() += extra_level;
        }
    }

    groups
}

/// `extra_levels` of the avatar's current depot, its team talents included.
pub(crate) fn extra_levels_of(world: &World, avatar: Entity) -> BTreeMap<u32, u32> {
    let Some(depots) = world.get::<AvatarDepots>(avatar) else {
        return BTreeMap::new();
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let (Some(row), Some(state)) = (
        tables.skill_depots.get(depots.current),
        depots.current_state(),
    ) else {
        return BTreeMap::new();
    };

    let team = props::team_granted(world, avatar);

    extra_levels(row, tables, &extra_configs(tables, state, &team))
}

/// The avatar's `talentIndex` totals, team talents included, empty with no current depot.
pub(crate) fn extra_index_of(world: &World, avatar: Entity) -> BTreeMap<u32, u32> {
    let Some(state) = world
        .get::<AvatarDepots>(avatar)
        .and_then(AvatarDepots::current_state)
    else {
        return BTreeMap::new();
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();

    let team = props::team_granted(world, avatar);

    extra_by_index(tables, &extra_configs(tables, state, &team))
}

/// Notifies each skill whose total moved since `before`.
pub(crate) fn notify_extra_levels(world: &mut World, avatar: Entity, before: &BTreeMap<u32, u32>) {
    let after = extra_index_of(world, avatar);
    let data = world.resource::<GameData>().0.clone();
    let (Some(guid), Some(depot)) = (
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
        world
            .get::<AvatarDepots>(avatar)
            .and_then(|depots| data.avatar().skill_depots.get(depots.current)),
    ) else {
        return;
    };

    let indices: BTreeSet<u32> = before.keys().chain(after.keys()).copied().collect();
    for index in indices {
        let extra_level = after.get(&index).copied().unwrap_or(0);
        if before.get(&index).copied().unwrap_or(0) == extra_level
            || skill_at(depot, index).is_none()
        {
            continue;
        }

        let notify = extra_level_notify(guid, index, extra_level);
        send(world, Recipient::World { except: None }, notify);
    }
}

pub(crate) fn on_avatar_skill_upgrade(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarSkillUpgradeReq,
) -> AvatarSkillUpgradeRsp {
    let guid = Guid(req.avatar_guid);
    let skill = SkillId(req.avatar_skill_id);
    let mut rsp = AvatarSkillUpgradeRsp {
        avatar_guid: req.avatar_guid,
        avatar_skill_id: req.avatar_skill_id,
        old_level: req.old_level,
        ..Default::default()
    };

    if by_guid(world, ctx.player, guid).is_none() {
        rsp.retcode = Retcode::CAN_NOT_FIND_AVATAR.0;
        return rsp;
    }

    rsp.cur_level = req.old_level;
    match check_skill_upgrade(world, ctx.player, guid, skill, req.old_level) {
        Ok(plan) => rsp.cur_level = upgrade_skill(world, plan),
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

pub(crate) fn on_unlock_avatar_talent(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UnlockAvatarTalentReq,
) -> UnlockAvatarTalentRsp {
    let guid = Guid(req.avatar_guid);
    let mut rsp = UnlockAvatarTalentRsp {
        avatar_guid: req.avatar_guid,
        talent_id: req.talent_id,
        ..Default::default()
    };

    if by_guid(world, ctx.player, guid).is_none() {
        rsp.retcode = Retcode::CAN_NOT_FIND_AVATAR.0;
        return rsp;
    }

    match check_unlock_talent(world, ctx.player, guid, TalentId(req.talent_id)) {
        Ok(plan) => unlock_talent(world, plan),
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

/// Adds what is missing.
pub(super) fn open_depot(
    tables: &AvatarTables,
    depot: SkillDepotId,
    promote_level: u32,
    state: &mut DepotState,
) {
    let Some(row) = tables.skill_depots.get(depot) else {
        return;
    };

    let skills = std::iter::once(row.energy_skill).chain(row.skills.iter().copied());
    for skill in skills.filter(|skill| skill.0 != 0) {
        let levelled = tables
            .skills
            .get(skill)
            .is_some_and(|row| row.proud_skill_group_id != 0);
        if levelled {
            state.skill_levels.entry(skill).or_insert(1);
        }
    }

    for open in &row.inherent_proud_skill_opens {
        if promote_level < open.need_avatar_promote_level {
            continue;
        }
        if let Some(proud) = first_level(tables, open.proud_skill_group_id) {
            state.inherent_proud.insert(proud);
        }
    }
}

/// The depot's special proud skills whose quests are all finished.
pub(super) fn finished_special_prouds(
    world: &World,
    player: Entity,
    tables: &AvatarTables,
    depot: SkillDepotId,
) -> Vec<ProudSkillId> {
    let Some(row) = tables.skill_depots.get(depot) else {
        return Vec::new();
    };

    let finished = |quest: &QuestId| {
        let key = CondKey {
            kind: CondKind::QuestFinished,
            params: [quest.0, 0],
        };
        cond::eval(world, player, key)
    };

    row.special_proud_skill_opens
        .iter()
        .filter(|open| open.quest_ids.iter().all(finished))
        .filter_map(|open| first_level(tables, open.proud_skill_group_id))
        .collect()
}

pub(super) fn first_level(tables: &AvatarTables, group: u32) -> Option<ProudSkillId> {
    tables
        .proud_skills
        .iter()
        .find(|row| row.proud_skill_group_id == group && row.level == 1)
        .map(|row| ProudSkillId(row.proud_skill_id))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AvatarSkillDepotRow, AvatarSkillRow, InherentProudSkillOpen, ProudSkillRow, Table,
    };

    use super::*;

    fn skill(id: u32, proud_skill_group_id: u32) -> AvatarSkillRow {
        AvatarSkillRow {
            id: SkillId(id),
            proud_skill_group_id,
            ..AvatarSkillRow::default()
        }
    }

    fn proud(proud_skill_id: u32, proud_skill_group_id: u32, level: u32) -> ProudSkillRow {
        ProudSkillRow {
            proud_skill_id,
            proud_skill_group_id,
            level,
            ..ProudSkillRow::default()
        }
    }

    fn open(proud_skill_group_id: u32, need_avatar_promote_level: u32) -> InherentProudSkillOpen {
        InherentProudSkillOpen { proud_skill_group_id, need_avatar_promote_level }
    }

    fn ids(ids: &[u32]) -> Vec<SkillId> {
        ids.iter().copied().map(SkillId).collect()
    }

    /// 7.2's depots 501 (the elementless traveler) and 201 (Kamisato Ayaka), cut to what is read.
    fn tables() -> AvatarTables {
        let traveler = AvatarSkillDepotRow {
            id: SkillDepotId(501),
            skills: ids(&[100_540, 0, 0, 0]),
            sub_skills: ids(&[10035, 10101, 10001, 10102, 5_005_010]),
            ..AvatarSkillDepotRow::default()
        };

        let ayaka = AvatarSkillDepotRow {
            id: SkillDepotId(201),
            skills: ids(&[10024, 10018, 10013, 0]),
            sub_skills: ids(&[10020, 10021, 10052, 10053, 10111, 10001, 5_002_010]),
            energy_skill: SkillId(10019),
            inherent_proud_skill_opens: vec![open(221, 1), open(222, 4), open(223, 0)],
            ..AvatarSkillDepotRow::default()
        };

        let skills = vec![
            skill(100_540, 730),
            skill(10035, 0),
            skill(10101, 0),
            skill(10001, 0),
            skill(10102, 0),
            skill(5_005_010, 0),
            skill(10024, 231),
            skill(10018, 232),
            skill(10013, 233),
            skill(10019, 239),
            skill(10020, 0),
            skill(10021, 0),
        ];
        let prouds = vec![
            proud(22101, 221, 1),
            proud(22102, 221, 2),
            proud(22201, 222, 1),
            proud(22301, 223, 1),
        ];

        AvatarTables {
            skill_depots: Table::from_rows("depots", vec![traveler, ayaka]).unwrap(),
            skills: Table::from_rows("skills", skills).unwrap(),
            proud_skills: Table::from_rows("proud", prouds).unwrap(),
            ..AvatarTables::default()
        }
    }

    fn levels(state: &DepotState) -> Vec<(u32, u32)> {
        state
            .skill_levels
            .iter()
            .map(|(skill, level)| (skill.0, *level))
            .collect()
    }

    #[test]
    fn the_born_traveler_depot_opens_only_its_normal_attack() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(501), 0, &mut state);
        assert_eq!(levels(&state), [(100_540, 1)]);
        assert!(state.inherent_proud.is_empty());
    }

    #[test]
    fn the_burst_level_goes_to_ayaka_s_burst_past_her_sprint() {
        let tables = tables();
        let ayaka = tables.skill_depots.get(SkillDepotId(201)).unwrap();
        let levels = SkillLevels { normal: 6, elemental: 8, burst: 10 };

        let by_skill = levels.by_skill(ayaka).unwrap();

        assert_eq!(
            by_skill.map(|(skill, level)| (skill.0, level)),
            [(10024, 6), (10018, 8), (10019, 10)]
        );
    }

    #[test]
    fn ayaka_s_depot_opens_four_skills_and_her_promote_zero_passive() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(201), 0, &mut state);
        assert_eq!(
            levels(&state),
            [(10013, 1), (10018, 1), (10019, 1), (10024, 1)]
        );
        let prouds: Vec<_> = state.inherent_proud.iter().map(|id| id.0).collect();
        assert_eq!(prouds, [22301]);
    }

    #[test]
    fn opening_again_keeps_raised_levels_and_adds_reached_passives() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(201), 0, &mut state);
        state.skill_levels.insert(SkillId(10024), 6);
        open_depot(&tables(), SkillDepotId(201), 1, &mut state);
        assert_eq!(state.skill_levels[&SkillId(10024)], 6);
        let prouds: Vec<_> = state.inherent_proud.iter().map(|id| id.0).collect();
        assert_eq!(prouds, [22101, 22301]);
    }

    #[test]
    fn extra_level_index_0_or_past_the_skills_targets_the_energy_skill() {
        let tables = tables();
        let ayaka = tables.skill_depots.get(SkillDepotId(201)).unwrap();
        let traveler = tables.skill_depots.get(SkillDepotId(501)).unwrap();

        let targets: Vec<_> = [0, 1, 3, 4, 5, 9]
            .into_iter()
            .map(|index| skill_at(ayaka, index).map(|skill| skill.0))
            .collect();

        let energy = Some(10019);
        assert_eq!(
            targets,
            [energy, Some(10024), Some(10013), None, energy, energy]
        );
        assert_eq!(skill_at(traveler, 0), None);
    }

    #[test]
    fn constellation_talents_are_the_depots_first_ids_and_none_past_its_list() {
        let ayaka = AvatarSkillDepotRow {
            id: SkillDepotId(201),
            talents: vec![21, 22, 23, 24, 25, 26],
            ..AvatarSkillDepotRow::default()
        };

        let cut = AvatarSkillDepotRow {
            talents: vec![901, 902, 903, 0, 0, 0],
            ..AvatarSkillDepotRow::default()
        };

        let talents = |depot, count| {
            constellation_talents(depot, count).map(|ids| ids.iter().map(|id| id.0).collect())
        };

        assert_eq!(talents(&ayaka, 0), Some(Vec::new()));
        assert_eq!(talents(&ayaka, 2), Some(vec![21, 22]));
        assert_eq!(talents(&ayaka, 6), Some(vec![21, 22, 23, 24, 25, 26]));
        assert_eq!(talents(&ayaka, 7), None);
        assert_eq!(talents(&cut, 3), Some(vec![901, 902, 903]));
        assert_eq!(talents(&cut, 4), None);
    }

    #[test]
    fn an_unknown_depot_opens_nothing() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(9), 6, &mut state);
        assert_eq!(state, DepotState::default());
    }

    mod with_harness {
        use open_shen_proto::MessageKind;
        use open_shen_types::ItemId;

        use super::super::*;
        use crate::avatar::{AddNotify, ObtainOutcome, avatar_info, by_id, obtain};
        use crate::basic::testing::{CONSTELLATION, GEM, Harness, OTHER_AVATAR, TALENTS, UID};
        use crate::item::{count, grant};

        const ATTACK: SkillId = SkillId(90031);
        const SECOND: SkillId = SkillId(90032);

        fn with_avatar() -> (Harness, Entity, Guid) {
            let mut harness = Harness::spawned();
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
                .map(|&(item, count)| ItemCount { item, count })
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

        fn set_level(harness: &mut Harness, avatar: Entity, skill: SkillId, level: u32) {
            let mut depots = harness.world.get::<AvatarDepots>(avatar).unwrap().clone();
            let current = depots.current;
            let state = depots.depots.get_mut(&current).unwrap();
            state.skill_levels.insert(skill, level);
            harness.world.entity_mut(avatar).insert(depots);
        }

        fn level_of(harness: &Harness, avatar: Entity, skill: SkillId) -> u32 {
            let depots = harness.world.get::<AvatarDepots>(avatar).unwrap();
            depots.current_state().unwrap().skill_levels[&skill]
        }

        fn unlock(harness: &mut Harness, guid: Guid, talent: u32) -> Result<(), Retcode> {
            let player = harness.player;
            let plan = check_unlock_talent(&harness.world, player, guid, TalentId(talent))?;
            unlock_talent(&mut harness.world, plan);

            Ok(())
        }

        const RAISED: SkillLevels = SkillLevels { normal: 2, elemental: 1, burst: 1 };

        fn gm_set(
            harness: &mut Harness,
            avatar: Entity,
            levels: SkillLevels,
        ) -> Result<(), GmSkillError> {
            set_skill_levels_by_gm(&mut harness.world, avatar, levels)
        }

        #[test]
        fn a_gm_skill_level_goes_up_and_down_for_free_beside_the_constellation_bonus() {
            let (mut harness, avatar, _) = with_avatar();
            unlock_constellations(&mut harness.world, avatar, 2).unwrap();
            harness.sent();

            gm_set(&mut harness, avatar, RAISED).unwrap();
            let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
            assert_eq!(scene.skill_level_map[&ATTACK.0], 2);
            assert_eq!(scene.skill_level_map[&SECOND.0], 1);
            assert_eq!(scene.proud_skill_extra_level_map[&9302], 3);

            let lowered = SkillLevels { normal: 1, ..RAISED };
            gm_set(&mut harness, avatar, lowered).unwrap();
            assert_eq!(level_of(&harness, avatar, ATTACK), 1);
            let changes: Vec<_> = harness
                .sent()
                .into_iter()
                .filter_map(|packet| AvatarSkillChangeNotify::try_from(packet).ok())
                .map(|change| (change.avatar_skill_id, change.old_level, change.cur_level))
                .collect();
            assert_eq!(changes, [(ATTACK.0, 1, 2), (ATTACK.0, 2, 1)]);
        }

        #[test]
        fn only_a_skill_level_gained_by_gm_counts_as_an_upgrade() {
            let (mut harness, avatar, guid) = with_avatar();
            let core = harness.world.get::<AvatarCore>(avatar).copied().unwrap();
            let ascended = AvatarCore { promote_level: 1, ..core };
            harness.world.entity_mut(avatar).insert(ascended);

            let top = SkillLevels { normal: 3, ..RAISED };
            for levels in [top, top, SkillLevels { normal: 1, ..RAISED }] {
                gm_set(&mut harness, avatar, levels).unwrap();
            }
            harness.settle();

            let events = harness.events();
            let upgrades: Vec<_> = events
                .iter()
                .filter(|event| matches!(event, PlayerEventKind::SkillUpgraded { .. }))
                .collect();
            let gained = |level| PlayerEventKind::SkillUpgraded { guid, skill: ATTACK, level };
            assert_eq!(upgrades, [&gained(2), &gained(3)]);
        }

        #[test]
        fn one_refused_gm_skill_level_leaves_all_three() {
            use GmSkillError::{Ascension, OutOfRange};

            let (mut harness, avatar, _) = with_avatar();
            let before = harness.world.get::<AvatarDepots>(avatar).unwrap().clone();
            let cases = [
                (SkillLevels { normal: 0, ..RAISED }, OutOfRange(3)),
                (SkillLevels { normal: 4, ..RAISED }, OutOfRange(3)),
                (
                    SkillLevels { normal: 3, ..RAISED },
                    Ascension { level: 3, needed: 1 },
                ),
                (SkillLevels { burst: 2, ..RAISED }, OutOfRange(1)),
            ];

            for (levels, error) in cases {
                assert_eq!(gm_set(&mut harness, avatar, levels), Err(error));
                assert_eq!(harness.world.get::<AvatarDepots>(avatar), Some(&before));
            }
            assert!(harness.sent().is_empty());
        }

        #[test]
        fn a_skill_upgrade_charges_the_next_proud_skill_row() {
            let (mut harness, avatar, guid) = with_avatar();
            fund(&mut harness, &[(GEM, 2), (MORA, 200)]);
            let player = harness.player;

            let plan = check_skill_upgrade(&harness.world, player, guid, ATTACK, 1).unwrap();
            assert_eq!(upgrade_skill(&mut harness.world, plan), 2);

            assert_eq!(level_of(&harness, avatar, ATTACK), 2);
            assert_eq!(count(&harness.world, player, GEM), 1);
            assert_eq!(count(&harness.world, player, MORA), 75);
            let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
            assert_eq!(scene.skill_level_map[&ATTACK.0], 2);
            let sent = harness.sent();
            let change = sent
                .iter()
                .find_map(|packet| AvatarSkillChangeNotify::try_from(packet.clone()).ok())
                .unwrap();
            assert_eq!(change.avatar_guid, guid.0);
            assert_eq!(change.skill_depot_id, 9003);
            assert_eq!(change.avatar_skill_id, ATTACK.0);
            assert_eq!((change.old_level, change.cur_level), (1, 2));
            harness.settle();
            let upgraded = PlayerEventKind::SkillUpgraded { guid, skill: ATTACK, level: 2 };
            assert!(harness.events().contains(&upgraded));
        }

        #[test]
        fn a_skill_needs_the_break_level_of_its_row() {
            let (mut harness, avatar, guid) = with_avatar();
            fund(&mut harness, &[(MORA, 200)]);
            set_level(&mut harness, avatar, ATTACK, 2);
            let player = harness.player;

            let refused = check_skill_upgrade(&harness.world, player, guid, ATTACK, 2);
            assert_eq!(refused.unwrap_err(), Retcode::AVATAR_BREAK_LEVEL_LESS_THAN);
        }

        #[test]
        fn a_wrong_level_a_sub_skill_or_a_missing_next_row_fails() {
            let (mut harness, _, guid) = with_avatar();
            fund(&mut harness, &[(GEM, 2), (MORA, 200)]);
            let player = harness.player;
            let world = &harness.world;

            let stale = check_skill_upgrade(world, player, guid, ATTACK, 2);
            assert_eq!(stale.unwrap_err(), Retcode::FAIL);
            let sub = check_skill_upgrade(world, player, guid, SkillId(90034), 1);
            assert_eq!(sub.unwrap_err(), Retcode::FAIL);
            let no_row = check_skill_upgrade(world, player, guid, SECOND, 1);
            assert_eq!(no_row.unwrap_err(), Retcode::FAIL);
        }

        #[test]
        fn a_skill_at_the_active_max_level_is_proud_skill_max_level() {
            let (mut harness, avatar, guid) = with_avatar();
            set_level(&mut harness, avatar, ATTACK, 10);
            let player = harness.player;

            let capped = check_skill_upgrade(&harness.world, player, guid, ATTACK, 10);
            assert_eq!(capped.unwrap_err(), Retcode::PROUD_SKILL_MAX_LEVEL);
        }

        #[test]
        fn a_skill_short_of_its_cost_is_refused_and_pays_nothing() {
            let (mut harness, avatar, guid) = with_avatar();
            fund(&mut harness, &[(MORA, 200)]);
            let player = harness.player;

            let short = check_skill_upgrade(&harness.world, player, guid, ATTACK, 1);
            assert_eq!(short.unwrap_err(), Retcode::ITEM_COUNT_NOT_ENOUGH);
            assert_eq!(count(&harness.world, player, MORA), 200);
            assert_eq!(level_of(&harness, avatar, ATTACK), 1);
        }

        #[test]
        fn the_skill_handler_echoes_the_request_and_reports_the_new_level() {
            let (mut harness, _, guid) = with_avatar();
            fund(&mut harness, &[(GEM, 1), (MORA, 125)]);
            let ctx = harness.ctx();
            let req = |avatar_guid| AvatarSkillUpgradeReq {
                avatar_guid,
                avatar_skill_id: ATTACK.0,
                old_level: 1,
                ..Default::default()
            };

            let missing = on_avatar_skill_upgrade(&mut harness.world, &ctx, req(guid.0 + 99));
            assert_eq!(missing.retcode, Retcode::CAN_NOT_FIND_AVATAR.0);
            assert_eq!((missing.old_level, missing.cur_level), (1, 0));
            let done = on_avatar_skill_upgrade(&mut harness.world, &ctx, req(guid.0));
            assert_eq!(done.retcode, Retcode::SUCC.0);
            assert_eq!(done.avatar_guid, guid.0);
            assert_eq!(done.avatar_skill_id, ATTACK.0);
            assert_eq!((done.old_level, done.cur_level), (1, 2));
        }

        #[test]
        fn talents_unlock_only_after_their_previous_one() {
            let (mut harness, _, guid) = with_avatar();
            fund(&mut harness, &[(CONSTELLATION, 1)]);

            let skipped = unlock(&mut harness, guid, TALENTS[1]);
            assert_eq!(skipped.unwrap_err(), Retcode::PREV_TALENT_NOT_UNLOCKED);
            assert_eq!(unlock(&mut harness, guid, 999).unwrap_err(), Retcode::FAIL);
            unlock(&mut harness, guid, TALENTS[0]).unwrap();
            let again = unlock(&mut harness, guid, TALENTS[0]);
            assert_eq!(again.unwrap_err(), Retcode::TALENT_ALREAY_UNLOCKED);
            let short = unlock(&mut harness, guid, TALENTS[1]);
            assert_eq!(short.unwrap_err(), Retcode::ITEM_COUNT_NOT_ENOUGH);
        }

        #[test]
        fn unlocking_a_talent_pays_its_item_and_tells_the_world() {
            let (mut harness, avatar, guid) = with_avatar();
            fund(&mut harness, &[(CONSTELLATION, 1)]);

            unlock(&mut harness, guid, TALENTS[0]).unwrap();

            let player = harness.player;
            assert_eq!(count(&harness.world, player, CONSTELLATION), 0);
            let outbound = harness.world.resource_mut::<Outbox>().take();
            let kinds: Vec<_> = outbound.iter().map(|out| out.packet.kind()).collect();
            let paid = [
                MessageKind::StoreItemDelNotify,
                MessageKind::AvatarUnlockTalentNotify,
            ];
            assert!(kinds.ends_with(&paid), "{kinds:?}");
            let notify = outbound.last().unwrap();
            assert_eq!(notify.to, Recipient::World { except: None });
            let unlocked = AvatarUnlockTalentNotify::try_from(notify.packet.clone()).unwrap();
            assert_eq!(unlocked.avatar_guid, guid.0);
            assert_eq!(unlocked.talent_id, TALENTS[0]);
            assert_eq!(unlocked.skill_depot_id, 9003);
            let info = avatar_info(&harness.world, avatar).unwrap();
            assert_eq!(info.talent_id_list, [TALENTS[0]]);
            assert_eq!(info.core_proud_skill_level, 1);
            let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
            assert_eq!(scene.talent_id_list, [TALENTS[0]]);
            harness.settle();
            let event = PlayerEventKind::TalentUnlocked { guid, talent: TalentId(TALENTS[0]) };
            assert!(harness.events().contains(&event));
        }

        #[test]
        fn the_second_constellation_adds_three_levels_to_its_skill_group() {
            let (mut harness, avatar, guid) = with_avatar();
            fund(&mut harness, &[(CONSTELLATION, 2)]);
            unlock(&mut harness, guid, TALENTS[0]).unwrap();
            harness.sent();

            unlock(&mut harness, guid, TALENTS[1]).unwrap();

            let sent = harness.sent();
            let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
            let tail = &kinds[kinds.len() - 2..];
            assert_eq!(
                tail,
                [
                    MessageKind::AvatarUnlockTalentNotify,
                    MessageKind::ProudSkillExtraLevelNotify
                ]
            );
            let extra = ProudSkillExtraLevelNotify::try_from(sent.last().unwrap().clone()).unwrap();
            assert_eq!(extra.avatar_guid, guid.0);
            assert_eq!((extra.talent_index, extra.extra_level), (2, 3));
            let info = avatar_info(&harness.world, avatar).unwrap();
            let map: Vec<_> = info.proud_skill_extra_level_map.into_iter().collect();
            assert_eq!(map, [(9302, 3)]);
            let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
            assert_eq!(scene.proud_skill_extra_level_map[&9302], 3);
        }

        #[test]
        fn unlocking_up_to_two_constellations_is_free_and_adds_the_second_s_extra_level() {
            let (mut harness, avatar, guid) = with_avatar();

            let unlocked = unlock_constellations(&mut harness.world, avatar, 2).unwrap();

            assert_eq!(unlocked, [TalentId(TALENTS[0]), TalentId(TALENTS[1])]);
            let sent = harness.sent();
            let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
            let notifies = kinds
                .iter()
                .filter(|kind| **kind == MessageKind::AvatarUnlockTalentNotify)
                .count();
            assert_eq!(notifies, 2);
            assert_eq!(kinds.last(), Some(&MessageKind::ProudSkillExtraLevelNotify));
            let extra = ProudSkillExtraLevelNotify::try_from(sent.last().unwrap().clone()).unwrap();
            assert_eq!(extra.avatar_guid, guid.0);
            assert_eq!((extra.talent_index, extra.extra_level), (2, 3));
            let info = avatar_info(&harness.world, avatar).unwrap();
            assert_eq!(info.talent_id_list, [TALENTS[0], TALENTS[1]]);
            let map: Vec<_> = info.proud_skill_extra_level_map.into_iter().collect();
            assert_eq!(map, [(9302, 3)]);
        }

        #[test]
        fn unlocking_constellations_adds_only_the_missing_and_refuses_fewer_or_past_the_depot() {
            let (mut harness, avatar, _) = with_avatar();
            unlock_constellations(&mut harness.world, avatar, 1).unwrap();
            harness.sent();

            let fewer = unlock_constellations(&mut harness.world, avatar, 0);
            let past = unlock_constellations(&mut harness.world, avatar, 4);
            let same = unlock_constellations(&mut harness.world, avatar, 1);
            let third = unlock_constellations(&mut harness.world, avatar, 3);

            assert_eq!(fewer, Err(ConstellationError::BelowUnlocked(1)));
            assert_eq!(past, Err(ConstellationError::PastDepot(3)));
            assert_eq!(same, Ok(Vec::new()));
            assert_eq!(third, Ok(vec![TalentId(TALENTS[1]), TalentId(TALENTS[2])]));
            assert_eq!(crate::avatar::talent_count(&harness.world, avatar), 3);
        }

        #[test]
        fn a_constellation_s_skill_point_sends_the_new_max_charge_count() {
            let (mut harness, _, guid) = with_avatar();
            fund(&mut harness, &[(CONSTELLATION, 3)]);
            unlock(&mut harness, guid, TALENTS[0]).unwrap();
            unlock(&mut harness, guid, TALENTS[1]).unwrap();
            harness.world.resource_mut::<Outbox>().take();

            unlock(&mut harness, guid, TALENTS[2]).unwrap();

            let outbound = harness.world.resource_mut::<Outbox>().take();
            let kinds: Vec<_> = outbound.iter().map(|out| out.packet.kind()).collect();
            assert_eq!(
                kinds[kinds.len() - 3..],
                [
                    MessageKind::AvatarUnlockTalentNotify,
                    MessageKind::ProudSkillExtraLevelNotify,
                    MessageKind::AvatarSkillMaxChargeCountNotify
                ]
            );
            let extra = &outbound[outbound.len() - 2];
            let extra = ProudSkillExtraLevelNotify::try_from(extra.packet.clone()).unwrap();
            assert_eq!(extra.talent_type, 3);
            assert_eq!((extra.talent_index, extra.extra_level), (9, 3));
            let charge = outbound.last().unwrap();
            assert_eq!(charge.to, Recipient::Player(UID));
            let charge = AvatarSkillMaxChargeCountNotify::try_from(charge.packet.clone()).unwrap();
            assert_eq!(charge.avatar_guid, guid.0);
            assert_eq!((charge.skill_id, charge.max_charge_count), (90032, 2));
        }

        #[test]
        fn extra_level_index_9_targets_the_energy_skill() {
            let harness = Harness::spawned();
            let data = harness.world.resource::<GameData>().0.clone();
            let tables = data.avatar();
            let depot = tables.skill_depots.get(SkillDepotId(9003)).unwrap();
            let state = DepotState {
                talents: TALENTS.into_iter().map(TalentId).collect(),
                ..DepotState::default()
            };

            let extra = extra_levels(depot, tables, &extra_configs(tables, &state, &[]));

            assert_eq!(
                extra.into_iter().collect::<Vec<_>>(),
                [(9039, 3), (9302, 3)]
            );
            let none = extra_levels(depot, tables, &[]);
            assert!(none.is_empty());
        }
    }
}
