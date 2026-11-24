//! Official `Skill` cooldowns on the seam's `SkillCooldowns`, and the share cooldown actions.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    ActionParams, AvatarSkillRow, ConfigAction, ConfigMixin, MixinParams, TalentMixin,
};
use open_shen_types::{FightProp, SkillDepotId, SkillId};
use open_shen_world_combat::{
    FightProps, Layer, ShareCdId, check_share_cd, clear_share_cd as clear_player_share_cd,
    update_share_cd,
};
use tracing::{debug, warn};

use crate::exec::actions::skill::AvatarSkillStarted;
use crate::exec::actions::top_owner;
use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, eval};

/// The `AbilityPropExcelConfigData` row official clamps `SKILL_CD_MINUS_RATIO` into.
const CD_MINUS_ROW: &str = "Actor_SkillCDMinusRatio";
/// Official `onSkillStart` queues no charge past this many.
const MAX_QUEUED_CHARGES: usize = 100;

/// Official `Skill::onSkillStart`'s cooldown half; outside the avatar's depot nothing queues.
pub(super) fn start_skill_cd(world: &mut World, avatar: Entity, skill: SkillId, cd_ratio: f32) {
    static WRONG: AtomicU32 = AtomicU32::new(0);

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.avatar().skills.get(skill) else {
        return;
    };
    if !depot_slots(world, avatar)
        .iter()
        .any(|(id, _)| *id == skill)
    {
        debug!(
            "{avatar}: skill {} is not in its depot, no cooldown",
            skill.0
        );
        return;
    }
    let Some(now) = player_now(world, avatar) else {
        debug!("{avatar}: skill {} started without a player clock", skill.0);
        return;
    };

    let mut cooling = queued(world, avatar, skill);
    cooling.settle(now);
    if row.cd_time_s > 0.0 {
        let charges = cooling.full_cd_ms.len();
        if charges > MAX_QUEUED_CHARGES {
            debug!(
                "{avatar}: skill {} already has {charges} charges queued",
                skill.0
            );
            return;
        }
        if charges == 0 {
            cooling.start_ms = now;
        }
        let full_cd_ms = full_cd_ms(world, avatar, row, cd_ratio);
        cooling.full_cd_ms.push_back(full_cd_ms);
    }

    if cooling.full_cd_ms.len() > max_charge_count(world, avatar, row) {
        let count = WRONG.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!(
                "{avatar}: skill {} started with every charge cooling ({count} so far)",
                skill.0
            );
        }
    }
    store(world, avatar, skill, cooling);
}

/// Official `changeCurrentSkillCdTime`: only the oldest queued charge changes.
fn change_skill_cd(world: &mut World, avatar: Entity, skill: SkillId, delta_s: f32, ratio: f32) {
    let Some(now) = player_now(world, avatar) else {
        return;
    };

    let mut cooling = queued(world, avatar, skill);
    cooling.settle(now);
    if let Some(charge) = cooling.full_cd_ms.pop_front() {
        let changed = (ratio + 1.0) * (1000.0 * delta_s + charge as f32);
        let changed = changed.max(0.0) as u32;
        if changed != 0 {
            cooling.full_cd_ms.push_front(changed);
        }
    }
    store(world, avatar, skill, cooling);
}

/// Official `(int) max(0, 1000 * ((1 + ratio) * (cdTime + delta) * ((1 - minus) * cdRatio)))`.
fn full_cd_ms(world: &World, avatar: Entity, row: &AvatarSkillRow, cd_ratio: f32) -> u32 {
    let minus = if row.ignore_cd_minus_ratio {
        0.0
    } else {
        cd_minus_ratio(world, avatar)
    };
    let multiplier = (1.0 - minus) * cd_ratio;
    let talent = talent_cd_change(world, avatar, row.id);
    let cd_s = (talent.ratio + 1.0) * (row.cd_time_s + talent.delta_s);

    (1000.0 * (cd_s * multiplier)).max(0.0) as u32
}

/// Clamped into its prop row, or into 0 to 1 when the pack lacks the row, as official.
fn cd_minus_ratio(world: &World, avatar: Entity) -> f32 {
    let value = world.get::<FightProps>(avatar).map_or(0.0, |props| {
        props.get(FightProp::SkillCdMinusRatio, Layer::WithAbility)
    });
    let data = &world.resource::<GameData>().0;
    let (min, max) = data
        .ability()
        .props
        .get(CD_MINUS_ROW)
        .map_or((0.0, 1.0), |row| (row.overall_min, row.overall_max));

    value.max(min).min(max)
}

/// Official `getMaxChargeCount`: the row plus each granted `ModifySkillPoint` for the skill.
fn max_charge_count(world: &World, avatar: Entity, row: &AvatarSkillRow) -> usize {
    let mut delta = 0;
    for mixin in granted_talent_mixins(world, avatar) {
        if let TalentMixin::ModifySkillPoint {
            skill_id,
            point_delta,
        } = mixin
            && *skill_id == row.id
        {
            delta += point_delta;
        }
    }

    row.max_charge_num.saturating_add_signed(delta) as usize
}

/// Official `cd_time_delta_` and `cd_time_ratio_`, the sum of the skill's `ModifySkillCD`s.
#[derive(Clone, Copy, Debug, Default)]
struct TalentCdChange {
    delta_s: f32,
    ratio: f32,
}

fn talent_cd_change(world: &World, avatar: Entity, skill: SkillId) -> TalentCdChange {
    let mut change = TalentCdChange::default();
    for mixin in granted_talent_mixins(world, avatar) {
        if let TalentMixin::ModifySkillCd {
            skill_id,
            cd_delta,
            cd_ratio,
        } = mixin
            && *skill_id == skill
        {
            change.delta_s += cd_delta;
            change.ratio += cd_ratio;
        }
    }

    change
}

/// The open config mixins of every talent granted to `avatar`, in grant order.
fn granted_talent_mixins(world: &World, avatar: Entity) -> impl Iterator<Item = &TalentMixin> {
    let open_configs = &world.resource::<GameData>().0.avatar().open_configs;
    world
        .get::<GrantedTalents>(avatar)
        .into_iter()
        .flat_map(GrantedTalents::iter)
        .flat_map(move |(_, talent)| open_configs.get(&talent.open_config))
}

fn player_now(world: &World, avatar: Entity) -> Option<u64> {
    let (player, _) = owner_of(world, avatar)?;
    world
        .get::<PausableClock>(player)
        .map(PausableClock::now_ms)
}

fn queued(world: &World, avatar: Entity, skill: SkillId) -> SkillCooldown {
    world
        .get::<SkillCooldowns>(avatar)
        .and_then(|cooldowns| cooldowns.0.get(&skill))
        .cloned()
        .unwrap_or_default()
}

/// An emptied queue leaves the map, so a skill off cooldown is neither listed nor saved.
fn store(world: &mut World, avatar: Entity, skill: SkillId, cooling: SkillCooldown) {
    if !cooling.full_cd_ms.is_empty() {
        let mut entity = world.entity_mut(avatar);
        let mut cooldowns = entity.entry::<SkillCooldowns>().or_default().into_mut();
        cooldowns.0.insert(skill, cooling);
        return;
    }

    let Some(mut cooldowns) = world.get_mut::<SkillCooldowns>(avatar) else {
        return;
    };
    if cooldowns.0.contains_key(&skill) {
        cooldowns.0.remove(&skill);
    }
}

/// The current depot's skills and slots in id order, as official `SkillComp::skill_map_`.
fn depot_slots(world: &World, avatar: Entity) -> Vec<(SkillId, u32)> {
    let Some(info) = world.get::<AvatarSceneInfo>(avatar) else {
        return Vec::new();
    };
    let data = &world.resource::<GameData>().0;
    let depot = SkillDepotId(info.0.skill_depot_id);
    let mut slots = data
        .avatar()
        .skill_depots
        .get(depot)
        .map_or_else(Vec::new, |row| row.skill_slots());

    slots.sort_by_key(|(skill, _)| *skill);
    slots
}

/// Official `getSkillsOnSameSlot`: `skill` and each depot skill sharing its non-zero `cdSlot`.
fn skills_on_same_slot(world: &World, avatar: Entity, skill: SkillId) -> Vec<SkillId> {
    let data = &world.resource::<GameData>().0;
    let rows = &data.avatar().skills;
    let cd_slot = rows.get(skill).map_or(0, |row| row.cd_slot);
    let mut same = Vec::new();
    for (id, _) in depot_slots(world, avatar) {
        let shares = cd_slot != 0 && rows.get(id).is_some_and(|row| row.cd_slot == cd_slot);
        if id == skill || shares {
            same.push(id);
        }
    }

    same
}

/// Official `findSkillBySlot`: the first depot skill by id at `slot`.
fn skill_by_slot(world: &World, avatar: Entity, slot: u32) -> Option<SkillId> {
    depot_slots(world, avatar)
        .into_iter()
        .find(|(_, at)| *at == slot)
        .map(|(skill, _)| skill)
}

/// Official `modifyAvatarSkillCDHandler` on an avatar target.
pub(super) fn modify_avatar_skill_cd(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ModifySkillCd(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let avatar = ctx.target;
    if world.get::<Avatar>(avatar).is_none() {
        debug!("{avatar}: ModifyAvatarSkillCD on a non-avatar");
        return Ok(());
    }

    let mut skills = Vec::new();
    if params.skill_id != 0 {
        skills = skills_on_same_slot(world, avatar, SkillId(params.skill_id));
    }
    for slot in &params.skill_slot {
        skills.extend(skill_by_slot(world, avatar, *slot));
    }

    let delta_s = eval(world, ctx, &action.type_name, &params.cd_delta);
    let ratio = eval(world, ctx, &action.type_name, &params.cd_ratio);
    for skill in skills {
        change_skill_cd(world, avatar, skill, delta_s, ratio);
    }
    Ok(())
}

/// Official `AbilityModifySkillCDByModifierCountMixin::handleMixinInvokeEntry`, per client invoke.
pub(crate) fn modify_skill_cd_by_modifier_count(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::ModifySkillCdByModifierCount(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    let avatar = ctx.entity;
    if world.get::<Avatar>(avatar).is_none() {
        debug!("{avatar}: ModifySkillCDByModifierCountMixin on a non-avatar");
        return Ok(());
    }
    let skill = SkillId(params.skill_id);
    let in_depot = depot_slots(world, avatar)
        .iter()
        .any(|(id, _)| *id == skill);
    if skill.0 == 0 || !in_depot {
        debug!(
            "{avatar}: modifier count cd change for skill {} outside its depot",
            skill.0
        );
        return Ok(());
    }

    let delta_s = eval(world, ctx, &mixin.type_name, &params.cd_delta);
    change_skill_cd(world, avatar, skill, delta_s, 0.0);

    Ok(())
}

/// Official `avatarShareCDSkillStartHandler`: the skill row's share cooldown, no skill cooldown.
pub(super) fn avatar_share_cd_skill_start(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ShareCdSkillStart(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let avatar = ctx.target;
    let owner = owner_of(world, avatar).filter(|_| world.get::<Avatar>(avatar).is_some());
    let Some((player, _)) = owner else {
        debug!("{avatar}: AvatarShareCDSkillStart on an entity that is no player's avatar");
        return Ok(());
    };
    let skill_id = SkillId(params.skill_id);
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.avatar().skills.get(skill_id) else {
        debug!("{avatar}: share cd skill {} has no row", skill_id.0);
        return Ok(());
    };

    let id = ShareCdId(row.share_cd_id);
    if let Err(error) = check_share_cd(world, player, id) {
        debug!("{avatar}: share cd skill {} refused, {error}", skill_id.0);
        return Ok(());
    }
    if let Err(error) = update_share_cd(world, player, id, params.share_cd_type) {
        debug!("{avatar}: share cd {} not started, {error}", id.0);
    }

    emit(world, AvatarSkillStarted { avatar, skill_id });
    Ok(())
}

/// 7.2's `ClearShareCD`, no official handler: the share cooldown of the top owner's player.
pub(super) fn clear_share_cd(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ClearShareCd(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let owner = top_owner(world, ctx.entity).unwrap_or(ctx.entity);
    let Some((player, _)) = owner_of(world, owner) else {
        debug!("{}: ClearShareCD on an entity with no player", ctx.entity);
        return Ok(());
    };

    clear_player_share_cd(world, player, ShareCdId(params.share_cd_id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneAvatarInfo;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{
        ActionKind, ClearShareCdParams, DynamicFloat, LocalId, MixinKind,
        ModifySkillCdByModifierCountParams, ModifySkillCdParams, ShareCdSkillStartParams,
        SkillStartParams,
    };
    use open_shen_types::UnixMillis;
    use open_shen_world_combat::{ShareCharge, ShareCooldowns};

    use super::*;
    use crate::exec::testing::{Stage, action, mixin, on_added};
    use crate::ids::InstancedAbilityId;
    use crate::testing::{
        BURST_SKILL, CD_DEPOT, CD_SKILL, CD_TALENT, ENERGY_CD_SKILL, ENERGY_CD_TALENT, OWNER,
        SHARE_CD, SUB_CD_SKILL,
    };

    /// The avatar wears `CD_DEPOT` and its player's clock reads 10 s.
    fn stage(base: &[(FightProp, f32)]) -> Stage {
        let mut stage = Stage::new(base);
        let info = SceneAvatarInfo {
            skill_depot_id: CD_DEPOT.0,
            ..SceneAvatarInfo::default()
        };
        let avatar = stage.avatar;
        stage
            .harness
            .world
            .entity_mut(avatar)
            .insert(AvatarSceneInfo(info));
        set_player_time(&mut stage, 10_000);
        stage
    }

    fn set_player_time(stage: &mut Stage, ms: u64) {
        let player = stage.harness.player(OWNER);
        let clock = PausableClock::new(ms, UnixMillis(0));
        stage.harness.world.entity_mut(player).insert(clock);
    }

    fn skill_start(skill: SkillId, cd_ratio: f32) -> open_shen_resources::Site {
        let params = SkillStartParams {
            skill_id: skill.0,
            cd_ratio: DynamicFloat::Const(cd_ratio),
            cost_stamina_ratio: DynamicFloat::Const(0.0),
            ..SkillStartParams::default()
        };
        action(
            ActionKind::AvatarSkillStart,
            ActionParams::SkillStart(params),
        )
    }

    fn modify(
        skill: SkillId,
        slots: &[u32],
        delta_s: f32,
        ratio: f32,
    ) -> open_shen_resources::Site {
        let params = ModifySkillCdParams {
            skill_id: skill.0,
            skill_slot: slots.to_vec(),
            cd_delta: DynamicFloat::Const(delta_s),
            cd_ratio: DynamicFloat::Const(ratio),
        };
        action(
            ActionKind::ModifyAvatarSkillCd,
            ActionParams::ModifySkillCd(Box::new(params)),
        )
    }

    fn run(stage: &mut Stage, ability: InstancedAbilityId, site: u32) {
        let avatar = stage.avatar;
        stage.invoke(
            avatar,
            ability,
            on_added(site),
            None,
            AbilityData::default(),
        );
    }

    fn cooldown(stage: &Stage, skill: SkillId) -> Option<(u64, Vec<u32>)> {
        let cooldowns = stage.harness.world.get::<SkillCooldowns>(stage.avatar)?;
        let cooling = cooldowns.0.get(&skill)?;
        Some((
            cooling.start_ms,
            cooling.full_cd_ms.iter().copied().collect(),
        ))
    }

    #[test]
    fn a_skill_start_queues_the_rows_cooldown_from_the_player_clock() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let sites = vec![
            (on_added(1), skill_start(CD_SKILL, 1.0)),
            (on_added(2), skill_start(CD_SKILL, 0.5)),
        ];
        let ability = stage.ability(avatar, sites, &[]);

        run(&mut stage, ability, 1);
        assert_eq!(cooldown(&stage, CD_SKILL), Some((10_000, vec![6_000])));
        set_player_time(&mut stage, 16_000);
        run(&mut stage, ability, 2);

        assert_eq!(cooldown(&stage, CD_SKILL), Some((16_000, vec![3_000])));
    }

    #[test]
    fn a_start_inside_the_cooldown_queues_one_more_charge() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let ability = stage.ability(avatar, vec![(on_added(1), skill_start(CD_SKILL, 1.0))], &[]);

        run(&mut stage, ability, 1);
        set_player_time(&mut stage, 12_000);
        run(&mut stage, ability, 1);

        assert_eq!(
            cooldown(&stage, CD_SKILL),
            Some((10_000, vec![6_000, 6_000]))
        );
    }

    #[test]
    fn the_cd_minus_ratio_shortens_within_its_row_unless_the_skill_ignores_it() {
        let mut stage = stage(&[(FightProp::SkillCdMinusRatio, 0.9)]);
        let avatar = stage.avatar;
        let sites = vec![
            (on_added(1), skill_start(CD_SKILL, 1.0)),
            (on_added(2), skill_start(SUB_CD_SKILL, 1.0)),
        ];
        let ability = stage.ability(avatar, sites, &[]);

        run(&mut stage, ability, 1);
        run(&mut stage, ability, 2);

        assert_eq!(cooldown(&stage, CD_SKILL), Some((10_000, vec![3_000])));
        assert_eq!(cooldown(&stage, SUB_CD_SKILL), Some((10_000, vec![4_000])));
    }

    #[test]
    fn a_skill_outside_the_depot_queues_no_cooldown() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let ability = stage.ability(
            avatar,
            vec![(on_added(1), skill_start(BURST_SKILL, 1.0))],
            &[],
        );

        run(&mut stage, ability, 1);

        assert_eq!(cooldown(&stage, BURST_SKILL), None);
    }

    #[test]
    fn modify_avatar_skill_cd_changes_every_skill_sharing_the_cd_slot() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let sites = vec![
            (on_added(1), skill_start(CD_SKILL, 1.0)),
            (on_added(2), skill_start(SUB_CD_SKILL, 1.0)),
            (on_added(3), skill_start(ENERGY_CD_SKILL, 1.0)),
            (on_added(4), modify(CD_SKILL, &[], -2.0, 0.0)),
        ];
        let ability = stage.ability(avatar, sites, &[]);
        for site in 1..=3 {
            run(&mut stage, ability, site);
        }

        run(&mut stage, ability, 4);

        assert_eq!(cooldown(&stage, CD_SKILL), Some((10_000, vec![4_000])));
        assert_eq!(cooldown(&stage, SUB_CD_SKILL), Some((10_000, vec![2_000])));
        assert_eq!(
            cooldown(&stage, ENERGY_CD_SKILL),
            Some((10_000, vec![15_000]))
        );
    }

    #[test]
    fn modify_avatar_skill_cd_by_slot_scales_the_oldest_charge_and_drops_one_cut_to_zero() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let sites = vec![
            (on_added(1), skill_start(ENERGY_CD_SKILL, 1.0)),
            (on_added(2), modify(SkillId(0), &[5], 0.0, -0.5)),
            (on_added(3), modify(SkillId(0), &[5, 3], -100.0, 0.0)),
        ];
        let ability = stage.ability(avatar, sites, &[]);
        run(&mut stage, ability, 1);
        run(&mut stage, ability, 1);

        run(&mut stage, ability, 2);
        assert_eq!(
            cooldown(&stage, ENERGY_CD_SKILL),
            Some((10_000, vec![7_500, 15_000]))
        );
        run(&mut stage, ability, 3);

        assert_eq!(
            cooldown(&stage, ENERGY_CD_SKILL),
            Some((10_000, vec![15_000]))
        );
    }

    fn grant(stage: &mut Stage, open_config: &str) {
        let talent = GrantedTalent {
            open_config: open_config.to_owned(),
            params: Vec::new(),
        };
        let avatar = stage.avatar;
        let mut entity = stage.harness.world.entity_mut(avatar);
        let mut granted = entity.entry::<GrantedTalents>().or_default().into_mut();
        GrantedTalents::set(&mut granted, AbilitySource::Talent, vec![talent]);
    }

    #[test]
    fn a_granted_modify_skill_cd_talent_scales_and_shortens_the_skills_cooldown() {
        let mut stage = stage(&[]);
        grant(&mut stage, CD_TALENT);
        let avatar = stage.avatar;
        let ability = stage.ability(avatar, vec![(on_added(1), skill_start(CD_SKILL, 1.0))], &[]);

        run(&mut stage, ability, 1);

        // (1 - 0.2 - 0.3) * (6 s - 1 s)
        assert_eq!(cooldown(&stage, CD_SKILL), Some((10_000, vec![2_500])));
    }

    #[test]
    fn a_modify_skill_cd_talent_for_another_skill_changes_nothing() {
        let mut stage = stage(&[]);
        grant(&mut stage, ENERGY_CD_TALENT);
        let avatar = stage.avatar;
        let ability = stage.ability(avatar, vec![(on_added(1), skill_start(CD_SKILL, 1.0))], &[]);

        run(&mut stage, ability, 1);

        assert_eq!(cooldown(&stage, CD_SKILL), Some((10_000, vec![6_000])));
    }

    const COUNT_MIXIN: LocalId = LocalId::AbilityMixin {
        mixin: 0,
        config: 0,
        action: 0,
    };

    fn by_modifier_count(skill: SkillId, delta_s: f32) -> open_shen_resources::Site {
        let params = ModifySkillCdByModifierCountParams {
            skill_id: skill.0,
            cd_delta: DynamicFloat::Const(delta_s),
        };
        mixin(
            MixinKind::ModifySkillCdByModifierCount,
            MixinParams::ModifySkillCdByModifierCount(params),
        )
    }

    #[test]
    fn a_modifier_count_invoke_changes_the_skills_oldest_charge_by_its_delta() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let sites = vec![
            (on_added(1), skill_start(CD_SKILL, 1.0)),
            (COUNT_MIXIN, by_modifier_count(CD_SKILL, -2.0)),
        ];
        let ability = stage.ability(avatar, sites, &[]);
        run(&mut stage, ability, 1);
        run(&mut stage, ability, 1);

        stage.invoke(avatar, ability, COUNT_MIXIN, None, AbilityData::default());

        assert_eq!(
            cooldown(&stage, CD_SKILL),
            Some((10_000, vec![4_000, 6_000]))
        );
    }

    #[test]
    fn a_modifier_count_invoke_for_a_skill_outside_the_depot_changes_nothing() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let cooling = SkillCooldown {
            start_ms: 10_000,
            full_cd_ms: [6_000].into(),
        };
        let cooldowns = SkillCooldowns([(BURST_SKILL, cooling)].into());
        stage.harness.world.entity_mut(avatar).insert(cooldowns);
        let sites = vec![(COUNT_MIXIN, by_modifier_count(BURST_SKILL, -2.0))];
        let ability = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, ability, COUNT_MIXIN, None, AbilityData::default());

        assert_eq!(cooldown(&stage, BURST_SKILL), Some((10_000, vec![6_000])));
    }

    fn share_charges(stage: &mut Stage) -> Vec<ShareCharge> {
        let player = stage.harness.player(OWNER);
        let cooldowns = stage.harness.world.get::<ShareCooldowns>(player);
        cooldowns.map_or_else(Vec::new, |cooldowns| {
            cooldowns.charges(ShareCdId(SHARE_CD)).to_vec()
        })
    }

    #[test]
    fn a_share_cd_skill_start_takes_the_skill_rows_share_cd_once_per_charge() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let params = ShareCdSkillStartParams {
            skill_id: CD_SKILL.0,
            share_cd_type: 0,
        };
        let site = action(
            ActionKind::AvatarShareCdSkillStart,
            ActionParams::ShareCdSkillStart(params),
        );
        let ability = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        run(&mut stage, ability, 1);
        set_player_time(&mut stage, 11_000);
        run(&mut stage, ability, 1);

        let first = ShareCharge {
            index: 0,
            start_ms: 10_000,
        };
        assert_eq!(share_charges(&mut stage), [first]);
        let started = stage.harness.events::<AvatarSkillStarted>();
        assert_eq!(started.len(), 1);
        assert_eq!(cooldown(&stage, CD_SKILL), None);
    }

    #[test]
    fn clear_share_cd_frees_the_share_cd_of_the_entitys_player() {
        let mut stage = stage(&[]);
        let avatar = stage.avatar;
        let start = ShareCdSkillStartParams {
            skill_id: CD_SKILL.0,
            share_cd_type: 0,
        };
        let clear = ClearShareCdParams {
            share_cd_id: SHARE_CD,
        };
        let sites = vec![
            (
                on_added(1),
                action(
                    ActionKind::AvatarShareCdSkillStart,
                    ActionParams::ShareCdSkillStart(start),
                ),
            ),
            (
                on_added(2),
                action(ActionKind::ClearShareCd, ActionParams::ClearShareCd(clear)),
            ),
        ];
        let ability = stage.ability(avatar, sites, &[]);
        run(&mut stage, ability, 1);

        run(&mut stage, ability, 2);
        assert!(share_charges(&mut stage).is_empty());
        run(&mut stage, ability, 1);

        assert_eq!(share_charges(&mut stage).len(), 1);
        assert_eq!(stage.harness.events::<AvatarSkillStarted>().len(), 2);
    }
}
