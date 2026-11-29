//! With feature-activity and feature-gcg, the open Heated Battle Mode schedule a match checks.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::gcg_festival::open_mode_schedule;
use open_shen_feature_gcg::festival::GcgFestivalReads;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(GcgFestivalReads { open_schedule });
    });
}

fn open_schedule(world: &World, player: Entity) -> Option<u32> {
    open_mode_schedule(world, player).map(|schedule| schedule.0)
}
