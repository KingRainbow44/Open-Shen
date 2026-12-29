pub(super) mod cooldown;

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::PropChangeReason;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::SkillId;
use open_shen_world_combat::{EnergyGain, add_energy, clear_special_energy, spend_energy};
use tracing::debug;

use crate::exec::actions::change_avatar_stamina;
use crate::exec::actions::skill::cooldown::start_skill_cd;
use crate::exec::{ExecCtx, ExecError, eval};

/// A skill spends no energy below this cost.
const NO_ENERGY_COST: f32 = 1e-7;

/// A skill start, which the avatar's owner hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarSkillStarted {
    pub avatar: Entity,
    pub skill_id: SkillId,
}

impl Event for AvatarSkillStarted {}

/// Starts the avatar's skill.
pub(super) fn avatar_skill_start(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::SkillStart(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let avatar = ctx.target;
    if world.get::<Avatar>(avatar).is_none() {
        debug!(
            "{avatar}: skill {} started on a non-avatar",
            params.skill_id
        );
        return Ok(());
    }

    let started = AvatarSkillStarted { avatar, skill_id: SkillId(params.skill_id) };
    emit(world, started);
    let data = world.resource::<GameData>().0.clone();
    let Some(skill) = data.avatar().skills.get(SkillId(params.skill_id)) else {
        debug!("{avatar}: skill {} has no row", params.skill_id);
        return Ok(());
    };

    let cd_ratio = eval(world, ctx, &action.type_name, &params.cd_ratio);
    start_skill_cd(world, avatar, SkillId(params.skill_id), cd_ratio);

    let ratio = eval(world, ctx, &action.type_name, &params.cost_stamina_ratio);
    change_avatar_stamina(world, avatar, -(skill.cost_stamina * ratio), false);

    let ratio = eval(world, ctx, &action.type_name, &params.cost_energy_ratio);
    let energy = skill.cost_elem_val * ratio;
    if energy > NO_ENERGY_COST {
        spend_energy(world, avatar, energy);
    }

    // A special gauge is spent whole: its cost is only what the burst needs to start.
    if skill.special_energy_cost_start > NO_ENERGY_COST && ratio > NO_ENERGY_COST {
        clear_special_energy(world, avatar);
    }

    Ok(())
}

/// Revives the avatar's elemental energy.
pub(super) fn revive_elem_energy(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::Value(value) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let value = eval(world, ctx, &action.type_name, value);
    add_energy(
        world,
        ctx.target,
        EnergyGain::Flat(value),
        PropChangeReason::ABILITY,
        &[],
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, DynamicFloat, Site, SkillStartParams};
    use open_shen_types::FightProp;
    use open_shen_world_combat::{FightProps, add_special_energy};

    use super::*;
    use crate::exec::actions::stamina::testing::{alive, drowned, full_stamina, stamina};
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::{BURST_SKILL, SMALL_BURST_SKILL, SPECIAL_BURST_SKILL, STAMINA_SKILL};

    const BASE: [(FightProp, f32); 2] =
        [(FightProp::BaseHp, 100.0), (FightProp::MaxFireEnergy, 60.0)];

    fn energy(stage: &Stage) -> f32 {
        let props = stage.harness.world.get::<FightProps>(stage.avatar).unwrap();
        props.energy().unwrap().1
    }

    fn start(skill: SkillId, ratio: f32) -> Site {
        let params = SkillStartParams {
            skill_id: skill.0,
            cost_stamina_ratio: DynamicFloat::Const(ratio),
            ..SkillStartParams::default()
        };
        action(
            ActionKind::AvatarSkillStart,
            ActionParams::SkillStart(params),
        )
    }

    fn free_start(skill: SkillId) -> Site {
        let params = SkillStartParams {
            skill_id: skill.0,
            cost_energy_ratio: DynamicFloat::Const(0.0),
            ..SkillStartParams::default()
        };
        action(
            ActionKind::AvatarSkillStart,
            ActionParams::SkillStart(params),
        )
    }

    #[test]
    fn revived_energy_is_added_up_to_the_max() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let site = action(
            ActionKind::ReviveElemEnergy,
            ActionParams::Value(DynamicFloat::Const(45.0)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        assert_eq!(energy(&stage), 45.0);
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        assert_eq!(energy(&stage), 60.0);
    }

    #[test]
    fn a_burst_start_drains_the_energy_and_a_charged_skill_costs_stamina() {
        let mut stage = Stage::new(&BASE);
        full_stamina(&mut stage);
        let avatar = stage.avatar;
        let refill = action(
            ActionKind::ReviveElemEnergy,
            ActionParams::Value(DynamicFloat::Const(60.0)),
        );
        let sites = vec![
            (on_added(1), refill),
            (on_added(2), start(BURST_SKILL, 1.0)),
            (on_added(3), start(STAMINA_SKILL, 0.5)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        assert_eq!(energy(&stage), 0.0);
        assert_eq!(stamina(&mut stage), 24_000);
        stage.invoke(avatar, id, on_added(3), None, AbilityData::default());
        assert_eq!(stamina(&mut stage), 24_000 - 1_000);
    }

    #[test]
    fn a_burst_cheaper_than_the_gauge_leaves_the_rest_of_the_energy() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let refill = action(
            ActionKind::ReviveElemEnergy,
            ActionParams::Value(DynamicFloat::Const(50.0)),
        );
        let sites = vec![
            (on_added(1), refill),
            (on_added(2), start(SMALL_BURST_SKILL, 1.0)),
            (on_added(3), free_start(SMALL_BURST_SKILL)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        assert_eq!(energy(&stage), 20.0);
        stage.invoke(avatar, id, on_added(3), None, AbilityData::default());
        assert_eq!(energy(&stage), 20.0);
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        assert_eq!(energy(&stage), 0.0);
    }

    fn gauge(stage: &Stage) -> f32 {
        let props = stage.harness.world.get::<FightProps>(stage.avatar).unwrap();
        props.special_energy().unwrap().0
    }

    #[test]
    fn a_special_burst_start_spends_the_whole_gauge_unless_it_is_free() {
        let base = [
            (FightProp::BaseHp, 100.0),
            (FightProp::MaxSpecialEnergy, 100.0),
            (FightProp::StartSpecialEnergy, 50.0),
        ];
        let mut stage = Stage::new(&base);
        let avatar = stage.avatar;
        let sites = vec![
            (on_added(1), free_start(SPECIAL_BURST_SKILL)),
            (on_added(2), start(SPECIAL_BURST_SKILL, 1.0)),
        ];
        let id = stage.ability(avatar, sites, &[]);
        let world = &mut stage.harness.world;
        add_special_energy(world, avatar, 80.0, PropChangeReason::ABILITY);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        assert_eq!(gauge(&stage), 80.0);
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        assert_eq!(gauge(&stage), 0.0);
    }

    #[test]
    fn a_skill_start_that_empties_stamina_drowns_nobody() {
        let mut stage = Stage::new(&BASE);
        full_stamina(&mut stage);
        alive(&mut stage);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(on_added(1), start(STAMINA_SKILL, 12.0))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(stamina(&mut stage), 0);
        assert!(!drowned(&stage));
    }
}
