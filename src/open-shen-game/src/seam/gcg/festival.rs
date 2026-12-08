//! The open Heated Battle Mode schedules a card match checks.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::gcg_festival::open_mode_schedules;
use open_shen_feature_gcg::pvp::festival::GcgFestivalReads;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(GcgFestivalReads { open_schedules: open_mode_schedules });
    });
}
