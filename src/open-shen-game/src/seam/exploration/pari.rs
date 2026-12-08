//! The world side of the pari search: each hint gadget of an offering's groups, got or not.

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::offering::pari::{self, PariPoint, PariPointsRead};
use open_shen_proto::game::{
    OfferingPariSearchReq, OfferingPariSearchRsp, OfferingPariTakeFinishRewardReq,
    OfferingPariTakeFinishRewardRsp,
};
use open_shen_types::{ConfigId, GadgetId, GroupId, Retcode};
use open_shen_world_gadget::gadget::death::GadgetDied;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_group::load;
use open_shen_world_group::scripts::oneoff_gather::dead_gadgets;
use tracing::debug;

use super::avatar_pos;
use crate::seam::quest::group_scene;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(on_search);
    r.on_request(on_take_finish_reward);
    r.on_event(gathered);
    r.on_event(gadget_died);
    r.init_world(|world, _| world.insert_resource(PariPointsRead(points)));
}

fn on_search(
    world: &mut World,
    ctx: &HandlerCtx,
    req: OfferingPariSearchReq,
) -> OfferingPariSearchRsp {
    let points = points(world, req.offering_id);
    let from = avatar_pos(world, ctx.player);
    let result = pari::search(world, ctx.player, req.offering_id, &points, from);

    OfferingPariSearchRsp {
        offering_id: req.offering_id,
        retcode: result.err().unwrap_or(Retcode::SUCC).0,
        ..OfferingPariSearchRsp::default()
    }
}

fn on_take_finish_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: OfferingPariTakeFinishRewardReq,
) -> OfferingPariTakeFinishRewardRsp {
    let points = points(world, req.offering_id);
    let mut rsp = OfferingPariTakeFinishRewardRsp {
        offering_id: req.offering_id,
        ..OfferingPariTakeFinishRewardRsp::default()
    };
    match pari::take_finish_reward(world, ctx.player, req.offering_id, &points) {
        Ok(item_list) => rsp.item_list = item_list,
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

/// The row's hint gadgets in its groups' scripts.
///
/// A group without a script adds none.
fn points(world: &mut World, offering_id: u32) -> Vec<PariPoint> {
    let Some(row) = pari::row(world, offering_id) else {
        return Vec::new();
    };

    // A hint group in no block takes the scene of a listed one; its script still loads.
    let row_scene = row
        .hint_group_id_list
        .iter()
        .find_map(|&group| group_scene(world, group));

    let mut points = Vec::new();
    for &group in &row.hint_group_id_list {
        let Some(scene) = group_scene(world, group).or(row_scene) else {
            debug!("pari {offering_id}: hint group {group} is in no scene");
            continue;
        };

        let Ok(script) = load::group_script(world, scene, group) else {
            debug!("pari {offering_id}: hint group {group} has no script");
            continue;
        };

        let dead = dead_gadgets(world, scene, group);
        let hints = script
            .gadgets
            .iter()
            .filter(|gadget| row.hint_gadget_id_list.contains(&gadget.gadget_id));
        for gadget in hints {
            points.push(PariPoint {
                group,
                config: gadget.config_id,
                pos: gadget.pos,
                got: dead.contains(&gadget.config_id),
            });
        }
    }

    points
}

fn gathered(world: &mut World, event: &Gathered) {
    owner_point_got(world, event.group_id, event.config_id, event.gadget_id);
}

fn gadget_died(world: &mut World, event: &GadgetDied) {
    owner_point_got(world, event.group_id, event.config_id, event.gadget_id);
}

/// The hint is the owner's, as only the owner's own world reaches the search.
fn owner_point_got(world: &mut World, group: GroupId, config: ConfigId, gadget: GadgetId) {
    let owner = world.resource::<WorldOwner>().uid;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    pari::point_got(world, player, group, config, gadget);
}
