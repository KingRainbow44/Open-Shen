//! With feature-activity and feature-gcg, the 7.2 card game PvE activity starts and their bests.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityScheduleId;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_activity::gcg_pve::{self, GcgPveReads};
use open_shen_feature_gcg::duel;
use open_shen_feature_gcg::model::GcgPve;
use open_shen_feature_gcg::pve::{self, GcgPveHooks};
use open_shen_proto::game::{GCGPVELevelDataInfo, GCGPVEStartGameReq};
use open_shen_resources::NewActivityType;

pub(super) fn register(r: &mut Registrar) {
    r.on_notify(start_pve);
    r.init_world(|world, _| {
        world.insert_resource(GcgPveReads {
            level_data,
            infinite_bests,
            puzzles_won,
        });
        world.insert_resource(GcgPveHooks {
            best_kept: gcg_pve::best_kept,
            opening_schedule,
        });
    });
}

/// Never answered: no version maps `GCGPVEStartGameRsp`, so a refusal is only logged.
fn start_pve(world: &mut World, ctx: &HandlerCtx, req: GCGPVEStartGameReq) {
    let opening = opening_of_type(world, ctx.player, NewActivityType::GcgPve);
    let schedule = opening.map(|(_, schedule)| schedule.0);

    duel::start_pve(world, ctx, req, schedule);
}

fn opening_schedule(world: &World, player: Entity, activity_type: NewActivityType) -> Option<u32> {
    let opening = opening_of_type(world, player, activity_type);
    opening.map(|(_, schedule)| schedule.0)
}

fn level_data(
    world: &World,
    player: Entity,
    schedule: ActivityScheduleId,
) -> Vec<GCGPVELevelDataInfo> {
    let Some(bests) = world.get::<GcgPve>(player) else {
        return Vec::new();
    };
    let data = &world.resource::<GameData>().0;
    pve::level_data(bests, schedule.0, data.gcg())
}

fn infinite_bests(
    world: &World,
    player: Entity,
    schedule: ActivityScheduleId,
) -> BTreeMap<u32, u32> {
    let Some(pve) = world.get::<GcgPve>(player) else {
        return BTreeMap::new();
    };
    let data = &world.resource::<GameData>().0;
    pve::infinite_bests(pve, schedule.0, data.gcg())
}

fn puzzles_won(world: &World, player: Entity, schedule: ActivityScheduleId) -> Vec<u32> {
    let Some(pve) = world.get::<GcgPve>(player) else {
        return Vec::new();
    };
    let data = &world.resource::<GameData>().0;
    pve::puzzles_won(pve, schedule.0, data.gcg())
}
