use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ConfigMixin, MixinKind};
use open_shen_world_combat::InCombat;
use tracing::debug;

use crate::exec::mixins::{MixinSlot, MixinState, MixinStates, remove_state, set_state};
use crate::exec::{ExecCtx, ExecError, MixinHooks};

pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: Some(avatar_combat),
    on_added: Some(added),
    on_removed: Some(removed),
    on_owner_killed: None,
};

fn added(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    set_state(
        world,
        ctx.entity,
        slot,
        MixinKind::AvatarCombat,
        MixinState::InCombat(false),
    );
    Ok(())
}

/// Official `AbilityAvatarCombatMixin::handleMixinInvokeEntry`.
fn avatar_combat(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinAvatarCombat(msg) = ctx.payload else {
        debug!("{}: avatar combat invoke without its payload", ctx.entity);
        return Ok(());
    };
    let state = MixinState::InCombat(msg.is_enter_combat);

    set_state(world, ctx.entity, slot, MixinKind::AvatarCombat, state);
    refresh_in_combat(world, ctx.entity);
    Ok(())
}

fn removed(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    remove_state(world, ctx.entity, slot);
    refresh_in_combat(world, ctx.entity);
    Ok(())
}

/// `InCombat` holds while any of the actor's combat mixins says it does.
fn refresh_in_combat(world: &mut World, actor: Entity) {
    let fighting = world.get::<MixinStates>(actor).is_some_and(|states| {
        states
            .iter()
            .any(|(_, _, state)| state == MixinState::InCombat(true))
    });
    let Ok(mut actor) = world.get_entity_mut(actor) else {
        return;
    };

    if fighting {
        actor.insert(InCombat);
    } else {
        actor.remove::<InCombat>();
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityMixinAvatarCombat;
    use open_shen_resources::{LocalId, MixinParams};
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::mixins::recover_infos;
    use crate::exec::testing::{Stage, mixin};

    const SITE: LocalId = LocalId::AbilityMixin {
        mixin: 0,
        config: 0,
        action: 0,
    };

    fn combat(entering: bool) -> AbilityData {
        AbilityData::AbilityMixinAvatarCombat(AbilityMixinAvatarCombat {
            is_enter_combat: entering,
            ..AbilityMixinAvatarCombat::default()
        })
    }

    #[test]
    fn avatar_combat_flips_in_combat_and_its_recover_flag() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let site = mixin(MixinKind::AvatarCombat, MixinParams::None);
        let id = stage.ability(avatar, vec![(SITE, site)], &[]);
        let data = |stage: &Stage| {
            recover_infos(&stage.harness.world, avatar)[0]
                .data_list
                .clone()
        };
        assert_eq!(data(&stage), [0]);

        stage.invoke(avatar, id, SITE, None, combat(true));
        assert!(stage.harness.world.get::<InCombat>(avatar).is_some());
        assert_eq!(data(&stage), [1]);

        stage.invoke(avatar, id, SITE, None, combat(false));
        assert!(stage.harness.world.get::<InCombat>(avatar).is_none());
        assert_eq!(data(&stage), [0]);
    }

    #[test]
    fn removing_the_ability_drops_in_combat() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let site = mixin(MixinKind::AvatarCombat, MixinParams::None);
        let id = stage.ability(avatar, vec![(SITE, site)], &[]);
        stage.invoke(avatar, id, SITE, None, combat(true));

        crate::instance::remove_ability(&mut stage.harness.world, avatar, id);

        assert!(stage.harness.world.get::<InCombat>(avatar).is_none());
        assert!(recover_infos(&stage.harness.world, avatar).is_empty());
    }
}
