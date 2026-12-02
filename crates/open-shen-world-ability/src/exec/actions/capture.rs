use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::{AvatarId, Uid};
use open_shen_world_combat::original_player;
use tracing::debug;

use crate::exec::actions::top_owner;
use crate::exec::{ExecCtx, ExecError};

/// The sender's avatar netted `target` with `capture_tags`; the seam decides what it catches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvatarCaptureRequested {
    pub uid: Uid,
    pub avatar: AvatarId,
    pub target: Entity,
    pub capture_tags: Vec<u32>,
}

impl Event for AvatarCaptureRequested {}

/// Post-3.4, so no official handler; 7.2 runs it on Linnea's arrow, aimed at the animal.
pub(super) fn capture_animal_by_avatar(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::CaptureTags(params) = &action.params else {
        return Ok(());
    };
    // Aimed at `Other`: an invoke naming no target leaves it on the arrow itself.
    if ctx.target == ctx.entity {
        debug!("{}: avatar capture aimed at nothing", ctx.entity);
        return Ok(());
    }
    let Some((uid, avatar)) =
        catcher(world, ctx.entity).filter(|(uid, _)| ctx.sender == Some(*uid))
    else {
        debug!("{}: avatar capture by no avatar of the sender", ctx.entity);
        return Ok(());
    };

    let requested = AvatarCaptureRequested {
        uid,
        avatar,
        target: ctx.target,
        capture_tags: params.capture_tags.clone(),
    };
    emit(world, requested);

    Ok(())
}

/// `entity` when it is an avatar, else its top owner when that one is, with its player.
fn catcher(world: &World, entity: Entity) -> Option<(Uid, AvatarId)> {
    let avatar = match world.get::<Avatar>(entity) {
        Some(_) => entity,
        None => top_owner(world, entity)?,
    };
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let uid = original_player(world, avatar)?;
    Some((uid, avatar_id))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, CaptureTagsParams};
    use open_shen_types::Vec3;
    use open_shen_world_combat::KillHooks;
    use open_shen_world_scene::enter::ScenePresence;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::{AVATAR, GUEST, OWNER};

    const TAGS: [u32; 3] = [1001, 1002, 1003];

    #[derive(Component)]
    struct TestOwner(Entity);

    fn test_owner(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<TestOwner>(entity).map(|owner| owner.0)
    }

    /// `OWNER` invokes the capture on `entity`, aimed at `target`.
    fn netted(
        stage: &mut Stage,
        entity: Entity,
        target: Option<Entity>,
    ) -> Vec<AvatarCaptureRequested> {
        let params = ActionParams::CaptureTags(CaptureTagsParams {
            capture_tags: TAGS.to_vec(),
        });
        let site = action(ActionKind::CaptureAnimalByAvatar, params);
        let id = stage.ability(entity, vec![(on_added(1), site)], &[]);
        stage.invoke(entity, id, on_added(1), target, AbilityData::default());
        stage.harness.events::<AvatarCaptureRequested>()
    }

    fn arrow_of(stage: &mut Stage, avatar: Entity) -> Entity {
        let player = stage.harness.player(OWNER);
        let scene = stage
            .harness
            .world
            .get::<ScenePresence>(player)
            .unwrap()
            .scene;
        let arrow = stage.harness.monster(scene, OWNER);
        let world = &mut stage.harness.world;
        world.resource_mut::<KillHooks>().gadget_owner = Some(test_owner);
        world.entity_mut(arrow).insert(TestOwner(avatar));
        arrow
    }

    #[test]
    fn an_arrow_of_the_senders_avatar_nets_its_target_with_the_action_s_tags() {
        let mut stage = Stage::new(&[]);
        let (avatar, animal) = (stage.avatar, stage.monster);
        let arrow = arrow_of(&mut stage, avatar);

        let netted = netted(&mut stage, arrow, Some(animal));

        let expected = AvatarCaptureRequested {
            uid: OWNER,
            avatar: AVATAR,
            target: animal,
            capture_tags: TAGS.to_vec(),
        };
        assert_eq!(netted, [expected]);
    }

    #[test]
    fn the_avatar_itself_may_net_its_target() {
        let mut stage = Stage::new(&[]);
        let (avatar, animal) = (stage.avatar, stage.monster);

        let netted = netted(&mut stage, avatar, Some(animal));

        assert_eq!(netted.len(), 1);
        assert_eq!(netted[0].target, animal);
    }

    #[test]
    fn an_invoke_aimed_at_nothing_nets_nothing() {
        let mut stage = Stage::new(&[]);
        let avatar = stage.avatar;
        let arrow = arrow_of(&mut stage, avatar);

        let netted = netted(&mut stage, arrow, None);

        assert!(netted.is_empty());
    }

    #[test]
    fn a_peers_avatar_or_an_ownerless_entity_nets_nothing() {
        let mut stage = Stage::new(&[]);
        let player = stage.harness.player(OWNER);
        let scene = stage
            .harness
            .world
            .get::<ScenePresence>(player)
            .unwrap()
            .scene;
        let peer = stage.harness.enter(GUEST, scene, Vec3::ZERO);
        let (avatar, monster) = (stage.avatar, stage.monster);

        let by_peer = netted(&mut stage, peer, Some(monster));
        let by_monster = netted(&mut stage, monster, Some(avatar));

        assert!(by_peer.is_empty());
        assert!(by_monster.is_empty());
    }
}
