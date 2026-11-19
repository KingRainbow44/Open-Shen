use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::LifeState;
use open_shen_world_combat::{FightProps, HpReason, Life, ReviveHp, mark_revive_after_die, revive};
use open_shen_world_scene::team::on_field;
use tracing::debug;

use crate::exec::actions::hp::heal_amount;
use crate::exec::{ExecCtx, ExecError};

/// Official `reviveAvatarHandler`: the target revives in place once its die animation ends.
pub(super) fn revive_avatar(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::HealHp(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let target = ctx.target;
    if world.get::<Avatar>(target).is_none() {
        debug!("{target}: ReviveAvatar on a non-avatar");
        return Ok(());
    }
    let hp = heal_amount(world, ctx, &action.type_name, params, target);
    if let Err(error) = mark_revive_after_die(world, target, hp, Some(ctx.entity)) {
        debug!("{target}: ReviveAvatar refused, {error}");
    }
    Ok(())
}

/// Official `reviveDeadAvatarHandler` for the target's own avatars; `skillID` is not read.
pub(super) fn revive_dead_avatar(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::HealHp(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some((player, _)) = owner_of(world, ctx.target) else {
        debug!(
            "{}: ReviveDeadAvatar on an entity with no player",
            ctx.target
        );
        return Ok(());
    };
    for avatar in on_field(world, player) {
        if is_alive(world, avatar) {
            continue;
        }
        let hp = heal_amount(world, ctx, &action.type_name, params, avatar);
        let cur = world
            .get::<FightProps>(avatar)
            .map_or(0.0, FightProps::cur_hp);
        if let Err(error) = revive(world, avatar, ReviveHp::Flat(cur + hp), HpReason::AddRevive) {
            debug!("{avatar}: ReviveDeadAvatar refused, {error}");
        }
    }
    Ok(())
}

fn is_alive(world: &World, avatar: Entity) -> bool {
    world
        .get::<Life>(avatar)
        .is_none_or(|life| life.state != LifeState::Dead)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, DynamicFloat, HealHpParams};
    use open_shen_types::FightProp;
    use open_shen_world_combat::{HpGuards, ReviveAfterDie, kill};
    use open_shen_world_scene::enter::ScenePresence;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::OWNER;

    const BASE: [(FightProp, f32); 1] = [(FightProp::BaseHp, 1000.0)];

    fn half_max_hp(kind: ActionKind) -> open_shen_resources::Site {
        let params = HealHpParams {
            amount_by_target_max_hp_ratio: DynamicFloat::Const(0.5),
            ignore_ability_property: true,
            ..HealHpParams::default()
        };
        action(kind, ActionParams::HealHp(Box::new(params)))
    }

    /// A dead party member of `OWNER` beside the stage's current avatar.
    fn fallen(stage: &mut Stage) -> Entity {
        let player = stage.harness.player(OWNER);
        let scene = stage
            .harness
            .world
            .get::<ScenePresence>(player)
            .unwrap()
            .scene;
        let avatar = stage.harness.off_field_avatar(OWNER, scene);
        stage.props(avatar, &BASE);
        let world = &mut stage.harness.world;
        world
            .entity_mut(avatar)
            .insert((Life::ALIVE, HpGuards::default()));
        kill(world, avatar, HpReason::SubFall, None);
        avatar
    }

    fn state(stage: &Stage, avatar: Entity) -> LifeState {
        stage.harness.world.get::<Life>(avatar).unwrap().state
    }

    #[test]
    fn revive_avatar_leaves_a_pending_revive_on_a_dead_target() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let dead = fallen(&mut stage);
        let site = half_max_hp(ActionKind::ReviveAvatar);
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), Some(dead), AbilityData::default());

        let pending = stage.harness.world.get::<ReviveAfterDie>(dead).copied();
        let expected = ReviveAfterDie {
            hp: 500.0,
            source: Some(avatar),
        };
        assert_eq!(pending, Some(expected));
        assert_eq!(state(&stage, dead), LifeState::Dead);
    }

    #[test]
    fn revive_dead_avatar_revives_every_dead_avatar_of_the_targets_player() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let dead = fallen(&mut stage);
        let site = half_max_hp(ActionKind::ReviveDeadAvatar);
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(state(&stage, dead), LifeState::Alive);
        assert_eq!(stage.hp(dead), 500.0);
        assert_eq!(stage.hp(avatar), 1000.0);
    }
}
