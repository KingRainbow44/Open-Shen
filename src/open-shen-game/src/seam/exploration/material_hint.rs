//! "Go to collect": the item a player tracks, and the areas their map marks for it.

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::material_hint::{Spot, TrackedSpecialty};
use open_shen_proto::game::{
    MaterialHint, MaterialHintNotify, MaterialHintReq, MaterialHintRsp, VectorPlane,
};
use open_shen_types::{GroupId, ItemId, SceneId, Uid, Vec2};
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::scripts::oneoff_gather::dead_gadgets;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::team::current_avatar;

use super::is_player_scene;

/// Where nearly every specialty grows, for a player standing in a scene without the item.
const MAIN_WORLD: SceneId = SceneId(3);

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(on_material_hint);
    r.on_event(on_gathered);
}

/// The client sends its tracked item again at each scene entry, 0 for none or to stop.
fn on_material_hint(world: &mut World, ctx: &HandlerCtx, req: MaterialHintReq) -> MaterialHintRsp {
    let rsp = MaterialHintRsp {
        client_params: req.client_params.clone(),
        ..MaterialHintRsp::default()
    };

    if req.item_id == 0 {
        if world
            .entity_mut(ctx.player)
            .take::<TrackedSpecialty>()
            .is_some()
        {
            send(
                world,
                Recipient::Player(ctx.uid),
                MaterialHintNotify::default(),
            );
        }
        return rsp;
    }

    let mut tracked = TrackedSpecialty {
        item: ItemId(req.item_id),
        scene: MAIN_WORLD,
        client_params: req.client_params,
        areas: Vec::new(),
    };
    let here = world
        .get::<ScenePresence>(ctx.player)
        .map_or(MAIN_WORLD, |at| at.scene_id);
    let mut spots = spots(world, here, tracked.item);
    if spots.is_empty() {
        spots = self::spots(world, MAIN_WORLD, tracked.item);
    } else {
        tracked.scene = here;
    }

    tracked.refill(from(world, ctx.player), &spots);
    notify(world, ctx.uid, &tracked);
    world.entity_mut(ctx.player).insert(tracked);

    rsp
}

/// A pick in a marked area lowers its count, and the last one there marks the next area.
fn on_gathered(world: &mut World, event: &Gathered) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let Some(mut tracked) = world.get::<TrackedSpecialty>(player).cloned() else {
        return;
    };

    if !tracked.pick(event.group_id, event.config_id) {
        return;
    }

    let spots = spots(world, tracked.scene, tracked.item);
    tracked.refill(from(world, player), &spots);
    notify(world, event.uid, &tracked);
    world.entity_mut(player).insert(tracked);
}

/// The item's gather points in the scene that are not picked.
fn spots(world: &World, scene: SceneId, item: ItemId) -> Vec<Spot> {
    if !is_player_scene(world, scene) {
        return Vec::new();
    }

    let Some(groups) = world
        .get_resource::<SceneScripts>()
        .and_then(|scripts| scripts.0.get(&scene).cloned())
    else {
        return Vec::new();
    };

    let data = &world.resource::<GameData>().0;
    let mut spots: Vec<Spot> = data
        .gadget()
        .gathers
        .iter()
        .filter(|row| row.item_id == item)
        .flat_map(|row| groups.gathers.of_type(row.point_type))
        .map(|point| Spot {
            group: point.group,
            config: point.config,
            pos: point.pos.xz(),
        })
        .collect();

    // Sorted so a group's saved state decodes once.
    spots.sort_unstable_by_key(|spot| (spot.group, spot.config));
    let mut picked = (GroupId(0), Default::default());
    spots.retain(|spot| {
        if picked.0 != spot.group {
            picked = (spot.group, dead_gadgets(world, scene, spot.group));
        }
        !picked.1.contains(&spot.config)
    });

    spots
}

fn from(world: &World, player: Entity) -> Vec2 {
    current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .map_or(Vec2::new(0.0, 0.0), |at| at.pos.xz())
}

/// No area tells the client none is left to recommend.
fn notify(world: &mut World, uid: Uid, tracked: &TrackedSpecialty) {
    let hints = tracked
        .areas
        .iter()
        .map(|area| MaterialHint {
            center: Some(VectorPlane {
                x: area.center.x,
                y: area.center.y,
                ..VectorPlane::default()
            }),
            radius: area.radius,
            scene_id: tracked.scene.0,
            collectible: u32::try_from(area.left.len()).unwrap_or(u32::MAX),
            ..MaterialHint::default()
        })
        .collect();

    let notify = MaterialHintNotify {
        hints,
        client_params: tracked.client_params.clone(),
        item_id: tracked.item.0,
        ..MaterialHintNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}
