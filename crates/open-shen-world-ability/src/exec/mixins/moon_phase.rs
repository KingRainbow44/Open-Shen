//! `DamseletteMoonPhaseAreaMixin`: the ground where the Damselette's blessing works.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ConfigMixin, MixinKind};

use crate::exec::mixins::{MixinSlot, MixinState, MixinStates, set_state};
use crate::exec::{ExecCtx, ExecError, MixinHooks};

pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(enter),
    on_removed: Some(leave),
    on_owner_killed: None,
};

/// A team came onto ground where the blessing works, or left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlessedGroundChanged {
    pub team: Entity,
}

impl Event for BlessedGroundChanged {}

pub fn on_blessed_ground(world: &World, team: Entity) -> bool {
    world
        .get::<MixinStates>(team)
        .is_some_and(|states| states.holds(MixinKind::DamseletteMoonPhaseArea))
}

fn enter(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    set_state(world, ctx.entity, slot, mixin.kind, MixinState::Held);
    emit(world, BlessedGroundChanged { team: ctx.entity });

    Ok(())
}

/// The state goes right after this hook, before the event is heard.
fn leave(world: &mut World, ctx: &ExecCtx, _: &ConfigMixin, _: MixinSlot) -> Result<(), ExecError> {
    emit(world, BlessedGroundChanged { team: ctx.entity });

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{LocalId, MixinParams};

    use super::*;
    use crate::exec::mixins::detach_ability;
    use crate::exec::testing::{Stage, mixin};

    const SITE: LocalId = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };

    #[test]
    fn a_team_stands_on_blessed_ground_as_long_as_it_holds_the_area_s_ability() {
        let mut stage = Stage::new(&[]);
        let holder = stage.avatar;
        let ground = mixin(MixinKind::DamseletteMoonPhaseArea, MixinParams::None);

        let before = on_blessed_ground(&stage.harness.world, holder);
        let id = stage.ability(holder, vec![(SITE, ground)], &[]);
        let inside = on_blessed_ground(&stage.harness.world, holder);
        detach_ability(&mut stage.harness.world, holder, id);

        assert!(!before && inside);
        assert!(!on_blessed_ground(&stage.harness.world, holder));
    }
}
