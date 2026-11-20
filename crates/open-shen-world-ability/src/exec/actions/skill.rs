use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::PropChangeReason;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::SkillId;
use open_shen_world_combat::{EnergyGain, add_energy, clear_energy};
use tracing::debug;

use crate::exec::actions::change_avatar_stamina;
use crate::exec::{ExecCtx, ExecError, eval};

/// Official `cost_elem_val` floor below which a skill spends no energy.
const NO_ENERGY_COST: f32 = 1e-7;

/// Official `AbilityAvatarSkillStartEvent`, which the avatar's owner hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarSkillStarted {
    pub avatar: Entity,
    pub skill_id: SkillId,
}

impl Event for AvatarSkillStarted {}

/// Official `avatarSkillStartHandler`; skill cooldowns are stage 4.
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
    let started = AvatarSkillStarted {
        avatar,
        skill_id: SkillId(params.skill_id),
    };
    emit(world, started);
    let data = world.resource::<GameData>().0.clone();
    let Some(skill) = data.avatar().skills.get(SkillId(params.skill_id)) else {
        debug!("{avatar}: skill {} has no row", params.skill_id);
        return Ok(());
    };

    let ratio = eval(world, ctx, &action.type_name, &params.cost_stamina_ratio);
    change_avatar_stamina(world, avatar, -(skill.cost_stamina * ratio), false);
    if skill.cost_elem_val > NO_ENERGY_COST {
        clear_energy(world, avatar);
    }
    Ok(())
}

/// Official `reviveElemEnergyHandler`.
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
    use open_shen_resources::{ActionKind, DynamicFloat, SkillStartParams};
    use open_shen_types::FightProp;
    use open_shen_world_combat::FightProps;

    use super::*;
    use crate::exec::actions::stamina::testing::{alive, drowned, full_stamina, stamina};
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::{BURST_SKILL, STAMINA_SKILL};

    const BASE: [(FightProp, f32); 2] =
        [(FightProp::BaseHp, 100.0), (FightProp::MaxFireEnergy, 60.0)];

    fn energy(stage: &Stage) -> f32 {
        let props = stage.harness.world.get::<FightProps>(stage.avatar).unwrap();
        props.energy().unwrap().1
    }

    fn start(skill: SkillId, ratio: f32) -> open_shen_resources::Site {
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
