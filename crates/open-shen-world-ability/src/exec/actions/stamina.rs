use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_world_combat::{StaminaReason, change_stamina};
use tracing::debug;

use crate::exec::{ExecCtx, ExecError, eval};

/// Official `reviveStaminaHandler`: a positive value, on an avatar's player.
pub(super) fn revive_stamina(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let points = positive_value(world, ctx, action)?;
    change_avatar_stamina(world, ctx.target, points);
    Ok(())
}

/// Official `deductStaminaHandler`; `change_stamina` has no swim flag, so `is_swim` is dropped.
pub(super) fn deduct_stamina(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    if let AbilityData::AbilityActionDeductStamina(payload) = ctx.payload {
        debug!("{}: deduct stamina, swim {}", ctx.target, payload.is_swim);
    }
    let points = positive_value(world, ctx, action)?;
    change_avatar_stamina(world, ctx.target, -points);
    Ok(())
}

/// Official refuses a value of 0 or below with a log, not a fail notify.
fn positive_value(world: &World, ctx: &ExecCtx, action: &ConfigAction) -> Result<f32, ExecError> {
    let ActionParams::Value(value) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let value = eval(world, ctx, &action.type_name, value)?;
    Ok(value.max(0.0))
}

/// Points to the hundredths `change_stamina` takes, on the player of an avatar target.
pub(crate) fn change_avatar_stamina(world: &mut World, avatar: Entity, points: f32) {
    if points == 0.0 || world.get::<Avatar>(avatar).is_none() {
        return;
    }
    let Some((player, _)) = owner_of(world, avatar) else {
        return;
    };
    let delta = (points * 100.0).round() as i32;
    change_stamina(world, player, delta, StaminaReason::Ability);
}

#[cfg(test)]
pub(crate) mod testing {
    use open_shen_ecs::seam::{Stamina, StaminaValue};
    use open_shen_world_combat::set_limit;

    use crate::exec::testing::Stage;
    use crate::testing::OWNER;

    pub(crate) fn full_stamina(stage: &mut Stage) {
        let player = stage.harness.player(OWNER);
        let world = &mut stage.harness.world;
        set_limit(world, player, StaminaValue(24_000));
        world.entity_mut(player).insert(Stamina {
            cur_persist: StaminaValue(24_000),
            cur_temporary: StaminaValue(0),
        });
    }

    pub(crate) fn stamina(stage: &mut Stage) -> u32 {
        let player = stage.harness.player(OWNER);
        stage
            .harness
            .world
            .get::<Stamina>(player)
            .unwrap()
            .cur_persist
            .0
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityActionDeductStamina;
    use open_shen_resources::{ActionKind, DynamicFloat};
    use open_shen_types::FightProp;

    use super::testing::*;
    use super::*;
    use crate::exec::testing::{Stage, action, on_added};

    #[test]
    fn deduct_and_revive_move_the_players_stamina_in_points() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let avatar = stage.avatar;
        let value = |points| ActionParams::Value(DynamicFloat::Const(points));
        let sites = vec![
            (on_added(1), action(ActionKind::DeductStamina, value(75.0))),
            (on_added(2), action(ActionKind::ReviveStamina, value(20.0))),
            (on_added(3), action(ActionKind::DeductStamina, value(-5.0))),
        ];
        let id = stage.ability(avatar, sites, &[]);
        let swim = AbilityData::AbilityActionDeductStamina(AbilityActionDeductStamina {
            is_swim: true,
            ..AbilityActionDeductStamina::default()
        });

        stage.invoke(avatar, id, on_added(1), None, swim);
        assert_eq!(stamina(&mut stage), 24_000 - 7_500);
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        stage.invoke(avatar, id, on_added(3), None, AbilityData::default());
        assert_eq!(stamina(&mut stage), 24_000 - 5_500);
    }

    #[test]
    fn stamina_actions_on_a_monster_do_nothing() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let site = action(
            ActionKind::DeductStamina,
            ActionParams::Value(DynamicFloat::Const(10.0)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert_eq!(stamina(&mut stage), 24_000);
    }
}
