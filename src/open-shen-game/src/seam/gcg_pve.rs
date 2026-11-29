//! With feature-activity, the 7.2 card game PvE activity start and its detail's bests.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityScheduleId;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_activity::gcg_pve::{self, GcgPveReads};
use open_shen_feature_gcg::duel;
use open_shen_feature_gcg::model::GcgPve;
use open_shen_feature_gcg::pve::{self as gcg, GcgPveBestKept};
use open_shen_proto::game::{GCGPVELevelDataInfo, GCGPVEStartGameReq};
use open_shen_resources::NewActivityType;

pub(super) fn register(r: &mut Registrar) {
    r.on_notify(start_pve);
    r.on_event(best_kept);
    r.init_world(|world, _| world.insert_resource(GcgPveReads { level_data }));
}

/// Never answered: no version maps `GCGPVEStartGameRsp`, so a refusal is only logged.
fn start_pve(world: &mut World, ctx: &HandlerCtx, req: GCGPVEStartGameReq) {
    let opening = opening_of_type(world, ctx.player, NewActivityType::GcgPve);
    let schedule = opening.map(|(_, schedule)| schedule.0);

    duel::start_pve(world, ctx, req, schedule);
}

fn best_kept(world: &mut World, event: &GcgPveBestKept) {
    gcg_pve::best_kept(world, event.player);
}

fn level_data(
    world: &World,
    player: Entity,
    schedule: ActivityScheduleId,
) -> Vec<GCGPVELevelDataInfo> {
    let Some(pve) = world.get::<GcgPve>(player) else {
        return Vec::new();
    };
    let data = &world.resource::<GameData>().0;
    gcg::level_data(pve, schedule.0, data.gcg())
}
