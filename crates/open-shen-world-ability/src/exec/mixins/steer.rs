use std::time::Duration;

use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ConfigMixin, MixinParams};
use open_shen_world_combat::StaminaRecovery;
use tracing::{debug, trace};

use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, MixinHooks};

/// How long official holds stamina recovery after a steer that may not revive it.
const STAMINA_HOLD: Duration = Duration::from_secs(1);

pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: Some(steer_by_camera),
    on_added: None,
    on_removed: None,
    on_owner_killed: None,
};

/// Official `AbilityAvatarSteerByCameraMixin::handleMixinInvokeEntry`, without its move and turn.
fn steer_by_camera(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::Steer(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    let avatar = ctx.entity;
    if world.get::<Avatar>(avatar).is_none() {
        return Ok(());
    }
    let Some((player, _)) = owner_of(world, avatar) else {
        return Ok(());
    };
    let AbilityData::AbilityMixinAvatarSteerByCamera(msg) = ctx.payload else {
        debug!("{avatar}: steer invoke without its payload");
        return Ok(());
    };
    let dir = msg.target_dir.clone().unwrap_or_default();
    if ![dir.x, dir.y, dir.z]
        .iter()
        .all(|axis| axis.is_finite() && (-1.0..=1.0).contains(axis))
    {
        debug!("{avatar}: steer direction out of range, dropped");
        return Ok(());
    }
    trace!(
        "{avatar}: steer by camera to ({}, {}, {})",
        dir.x, dir.y, dir.z
    );
    if params.can_revive_stamina {
        return Ok(());
    }

    let now = world.resource::<WallClock>().now();
    let mut player = world.entity_mut(player);
    let mut recovery = player.entry::<StaminaRecovery>().or_default().into_mut();
    recovery.last_cost = now.saturating_add(STAMINA_HOLD);
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{AbilityMixinAvatarSteerByCamera, Vector};
    use open_shen_resources::{LocalId, MixinKind, SteerParams};
    use open_shen_types::{FightProp, UnixMillis};

    use super::*;
    use crate::exec::testing::{Stage, mixin};
    use crate::testing::OWNER;

    const SITE: LocalId = LocalId::AbilityMixin {
        mixin: 0,
        config: 0,
        action: 0,
    };

    fn steer(x: f32) -> AbilityData {
        AbilityData::AbilityMixinAvatarSteerByCamera(AbilityMixinAvatarSteerByCamera {
            target_dir: Some(Vector {
                x,
                y: 0.0,
                z: 0.5,
                ..Vector::default()
            }),
            ..AbilityMixinAvatarSteerByCamera::default()
        })
    }

    fn last_cost(stage: &mut Stage) -> UnixMillis {
        let player = stage.harness.player(OWNER);
        stage
            .harness
            .world
            .get::<StaminaRecovery>(player)
            .map_or(UnixMillis(0), |recovery| recovery.last_cost)
    }

    fn stage_with(can_revive_stamina: bool) -> (Stage, crate::ids::InstancedAbilityId) {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let params = MixinParams::Steer(SteerParams { can_revive_stamina });
        let id = stage.ability(
            avatar,
            vec![(SITE, mixin(MixinKind::AvatarSteerByCamera, params))],
            &[],
        );
        (stage, id)
    }

    #[test]
    fn a_steer_holds_stamina_recovery_for_a_second() {
        let (mut stage, id) = stage_with(false);
        let avatar = stage.avatar;
        let now = stage.harness.world.resource::<WallClock>().now();

        stage.invoke(avatar, id, SITE, None, steer(0.5));

        assert_eq!(last_cost(&mut stage), UnixMillis(now.0 + 1000));
    }

    #[test]
    fn a_steer_out_of_range_or_one_that_revives_stamina_holds_nothing() {
        let (mut stage, id) = stage_with(false);
        let avatar = stage.avatar;
        stage.invoke(avatar, id, SITE, None, steer(1.5));
        stage.invoke(avatar, id, SITE, None, steer(f32::NAN));
        assert_eq!(last_cost(&mut stage), UnixMillis(0));

        let (mut stage, id) = stage_with(true);
        let avatar = stage.avatar;
        stage.invoke(avatar, id, SITE, None, steer(0.5));
        assert_eq!(last_cost(&mut stage), UnixMillis(0));
    }
}
