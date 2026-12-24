//! Runs of arenas that went mid-battle, whose settle event arrives after the scene.

use std::collections::HashMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::ley_line::LeyLineFight;
use open_shen_world_scene::info::InfoHooks;

use super::context::{Run, fight_of};

#[derive(Clone, Debug)]
pub(super) struct KeptRun {
    pub(super) run: Run,
    pub(super) fight: LeyLineFight,
}

#[derive(Resource, Default)]
struct KeptRuns(HashMap<Entity, KeptRun>);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.init_resource::<KeptRuns>();
        // Ahead of world-dungeon's hook, whose settle event arrives once the scene is gone.
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.despawning.insert(0, keep_despawned);
    });
}

fn keep_despawned(world: &mut World, scene: Entity) {
    let run = world.get::<Run>(scene).filter(|run| run.stage.in_battle());
    let Some((run, fight)) = run.cloned().zip(fight_of(world, scene)) else {
        return;
    };

    let mut kept = world.resource_mut::<KeptRuns>();
    kept.0.insert(scene, KeptRun { run, fight });
}

pub(super) fn take_kept(world: &mut World, scene: Entity) -> Option<KeptRun> {
    world.resource_mut::<KeptRuns>().0.remove(&scene)
}
