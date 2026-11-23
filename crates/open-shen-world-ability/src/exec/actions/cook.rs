use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::ConfigAction;
use open_shen_types::{AvatarId, Uid};
use open_shen_world_combat::original_player;
use tracing::debug;

use crate::exec::actions::top_owner;
use crate::exec::{ExecCtx, ExecError};

/// `RequestEscoffierFood` reached the server; it grants nothing, nor does the cook request yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityCookRequested {
    pub uid: Uid,
    pub avatar: AvatarId,
}

impl Event for AbilityCookRequested {}

/// Post-3.4, so no official handler; 7.2 runs it on Escoffier's cooking gadget, not on her.
pub(super) fn request_escoffier_food(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigAction,
) -> Result<(), ExecError> {
    let Some(requested) = cook_request(world, ctx.target) else {
        debug!("{}: escoffier food asked for by no avatar", ctx.target);
        return Ok(());
    };

    emit(world, requested);

    Ok(())
}

/// `target` when it is an avatar, else its top owner when that one is.
fn cook_request(world: &World, target: Entity) -> Option<AbilityCookRequested> {
    let avatar = match world.get::<Avatar>(target) {
        Some(_) => target,
        None => top_owner(world, target)?,
    };
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let uid = original_player(world, avatar)?;
    Some(AbilityCookRequested {
        uid,
        avatar: avatar_id,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, ActionParams};
    use open_shen_world_combat::KillHooks;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::{AVATAR, OWNER};

    #[derive(Component)]
    struct TestOwner(Entity);

    fn test_owner(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<TestOwner>(entity).map(|owner| owner.0)
    }

    /// `OWNER` invokes the request on `entity`.
    fn requested(stage: &mut Stage, entity: Entity) -> Vec<AbilityCookRequested> {
        let site = action(ActionKind::RequestEscoffierFood, ActionParams::None);
        let id = stage.ability(entity, vec![(on_added(1), site)], &[]);
        stage.invoke(entity, id, on_added(1), None, AbilityData::default());
        stage.harness.events::<AbilityCookRequested>()
    }

    #[test]
    fn request_escoffier_food_emits_ability_cook_requested_for_the_avatar() {
        let mut stage = Stage::new(&[]);
        let avatar = stage.avatar;

        let requested = requested(&mut stage, avatar);

        let expected = AbilityCookRequested {
            uid: OWNER,
            avatar: AVATAR,
        };
        assert_eq!(requested, [expected]);
    }

    #[test]
    fn request_escoffier_food_on_a_gadget_names_its_owner_avatar() {
        let mut stage = Stage::new(&[]);
        let (avatar, pot) = (stage.avatar, stage.monster);
        let world = &mut stage.harness.world;
        world.resource_mut::<KillHooks>().gadget_owner = Some(test_owner);
        world.entity_mut(pot).insert(TestOwner(avatar));

        let requested = requested(&mut stage, pot);

        let expected = AbilityCookRequested {
            uid: OWNER,
            avatar: AVATAR,
        };
        assert_eq!(requested, [expected]);
    }

    #[test]
    fn request_escoffier_food_without_an_avatar_emits_nothing() {
        let mut stage = Stage::new(&[]);
        let monster = stage.monster;
        let requested = requested(&mut stage, monster);
        assert!(requested.is_empty());
    }
}
