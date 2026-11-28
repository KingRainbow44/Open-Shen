//! With feature-activity, the 7.2 card game PvE activity start (GCG-103).

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_gcg::duel;
use open_shen_proto::game::GCGPVEStartGameReq;
use open_shen_resources::NewActivityType;

pub(super) fn register(r: &mut Registrar) {
    r.on_notify(start_pve);
}

/// Never answered: no version maps `GCGPVEStartGameRsp`, so a refusal is only logged.
fn start_pve(world: &mut World, ctx: &HandlerCtx, req: GCGPVEStartGameReq) {
    let opening = opening_of_type(world, ctx.player, NewActivityType::GcgPve);
    let schedule = opening.map(|(_, schedule)| schedule.0);

    duel::start_pve(world, ctx, req, schedule);
}
