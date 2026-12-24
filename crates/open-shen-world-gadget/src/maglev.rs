//! Nod-Krai's maglev: the client rides it alone, on the lines the server unlocks.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::MaglevStateChangeNotify;
use open_shen_world_scene::events::SceneEnterDone;

/// The client's `MaglevState::Unlocked`. It offers no ride on a line in any other state.
const UNLOCKED: u32 = 2;

pub(crate) fn on_scene_enter_done(world: &mut World, done: &SceneEnterDone) {
    let data = world.resource::<GameData>().0.clone();
    let lines = data.scene().maglev_lines.iter();
    for line in lines.filter(|line| line.scene_id == done.scene_id) {
        let notify = MaglevStateChangeNotify {
            state: UNLOCKED,
            // Its name is wrong, the client reads the line's curve id here.
            point_index: line.id,
            ..MaglevStateChangeNotify::default()
        };
        send(world, Recipient::Player(done.uid), notify);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{SceneId, Vec3};

    use super::*;
    use crate::testing::{BIG_WORLD, Harness, MAGLEV_LINE, OWNER};

    #[test]
    fn entering_a_scene_unlocks_its_lines() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);

        for (scene_id, unlocked) in [
            (BIG_WORLD, vec![(MAGLEV_LINE, UNLOCKED)]),
            (SceneId(99), vec![]),
        ] {
            let done = SceneEnterDone { uid: OWNER, scene_id };
            emit(&mut harness.world, done);
            harness.settle();

            let sent: Vec<_> = harness
                .sent::<MaglevStateChangeNotify>()
                .into_iter()
                .map(|(to, notify)| {
                    assert_eq!(to, Recipient::Player(OWNER));
                    (notify.point_index, notify.state)
                })
                .collect();
            assert_eq!(sent, unlocked, "scene {scene_id}");
        }
    }
}
