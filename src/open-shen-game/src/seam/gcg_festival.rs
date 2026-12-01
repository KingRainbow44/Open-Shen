//! With feature-activity and feature-gcg, the open Heated Battle Mode schedule a match checks.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::gcg_festival::open_mode_schedules;
use open_shen_feature_gcg::festival::GcgFestivalReads;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(GcgFestivalReads {
            open_schedules: open_mode_schedules,
        });
    });
}
