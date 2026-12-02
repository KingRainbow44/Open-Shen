use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::ConfigAction;
use open_shen_types::Uid;
use open_shen_world_combat::original_player;
use tracing::debug;

use crate::exec::{ExecCtx, ExecError};

/// The player of the avatar that called their train; the train gadget itself is not moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerTrainCalled {
    pub uid: Uid,
}

impl Event for PlayerTrainCalled {}

/// Post-3.4, so no official handler; 7.2 runs it on the caller's avatar, `CurLocalAvatar`.
pub(super) fn call_player_snezhnaya_train(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigAction,
) -> Result<(), ExecError> {
    let caller = world
        .get::<Avatar>(ctx.target)
        .and_then(|_| original_player(world, ctx.target))
        .filter(|&uid| ctx.sender == Some(uid));
    let Some(uid) = caller else {
        debug!("{}: train called by no avatar of the sender", ctx.target);
        return Ok(());
    };

    emit(world, PlayerTrainCalled { uid });

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, ActionParams};
    use open_shen_types::Vec3;
    use open_shen_world_scene::enter::ScenePresence;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::{GUEST, OWNER};

    /// `OWNER` invokes the call on `entity`, aimed at `target`.
    fn called(stage: &mut Stage, entity: Entity, target: Option<Entity>) -> Vec<PlayerTrainCalled> {
        let site = action(ActionKind::CallPlayerSnezhnayaTrain, ActionParams::None);
        let id = stage.ability(entity, vec![(on_added(1), site)], &[]);
        stage.invoke(entity, id, on_added(1), target, AbilityData::default());
        stage.harness.events::<PlayerTrainCalled>()
    }

    #[test]
    fn a_train_call_on_an_avatar_names_its_player() {
        let mut stage = Stage::new(&[]);
        let avatar = stage.avatar;

        let called = called(&mut stage, avatar, None);

        assert_eq!(called, [PlayerTrainCalled { uid: OWNER }]);
    }

    #[test]
    fn a_train_call_on_a_peers_avatar_names_nobody() {
        let mut stage = Stage::new(&[]);
        let player = stage.harness.player(OWNER);
        let scene = stage
            .harness
            .world
            .get::<ScenePresence>(player)
            .unwrap()
            .scene;
        let peer = stage.harness.enter(GUEST, scene, Vec3::ZERO);
        let avatar = stage.avatar;

        let called = called(&mut stage, avatar, Some(peer));

        assert!(called.is_empty());
    }

    #[test]
    fn a_train_call_on_no_avatar_names_nobody() {
        let mut stage = Stage::new(&[]);
        let monster = stage.monster;

        let called = called(&mut stage, monster, None);

        assert!(called.is_empty());
    }
}
