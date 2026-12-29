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

/// Where nearly every specialty grows.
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
    let (scene, spots) = scene_to_mark(here, scripted_scenes(world), |scene| {
        spots(world, scene, tracked.item)
    });
    tracked.scene = scene;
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

    let spots = spots(world, tracked.scene, tracked.item).unwrap_or_default();
    tracked.refill(from(world, player), &spots);
    notify(world, event.uid, &tracked);
    world.entity_mut(player).insert(tracked);
}

/// Every scene with scripts, by id.
fn scripted_scenes(world: &World) -> Vec<SceneId> {
    let scripts = world.get_resource::<SceneScripts>();
    let mut scenes: Vec<SceneId> = scripts
        .into_iter()
        .flat_map(|scripts| scripts.0.keys().copied())
        .collect();
    scenes.sort_unstable();

    scenes
}

/// The player's own scene, then the main world, then the first of `others` with a point left.
///
/// A main world picked clean stays the answer, as the player may not reach the others.
fn scene_to_mark(
    here: SceneId,
    others: Vec<SceneId>,
    spots: impl Fn(SceneId) -> Option<Vec<Spot>>,
) -> (SceneId, Vec<Spot>) {
    let unpicked = |scene| Some((scene, spots(scene).filter(|left| !left.is_empty())?));

    unpicked(here)
        .or_else(|| Some((MAIN_WORLD, spots(MAIN_WORLD)?)))
        .or_else(|| others.into_iter().find_map(unpicked))
        .unwrap_or((MAIN_WORLD, Vec::new()))
}

/// The item's gather points in the scene that are not picked, `None` where it never grows.
fn spots(world: &World, scene: SceneId, item: ItemId) -> Option<Vec<Spot>> {
    if !is_player_scene(world, scene) {
        return None;
    }

    let groups = world
        .get_resource::<SceneScripts>()?
        .0
        .get(&scene)
        .cloned()?;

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
    if spots.is_empty() {
        return None;
    }

    // Sorted so a group's saved state decodes once.
    spots.sort_unstable_by_key(|spot| (spot.group, spot.config));
    let mut picked = (GroupId(0), Default::default());
    spots.retain(|spot| {
        if picked.0 != spot.group {
            picked = (spot.group, dead_gadgets(world, scene, spot.group));
        }
        !picked.1.contains(&spot.config)
    });

    Some(spots)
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

#[cfg(test)]
mod tests {
    use open_shen_types::ConfigId;

    use super::*;

    const ENKANOMIYA: SceneId = SceneId(5);
    const CHASM: SceneId = SceneId(6);

    /// The scene marked from `here` for an item with `left` points unpicked per scene it grows in.
    fn marked(here: SceneId, left: &[(SceneId, usize)]) -> (SceneId, usize) {
        let spot = Spot {
            group: GroupId(1),
            config: ConfigId(1),
            pos: Vec2::new(0.0, 0.0),
        };
        let others = vec![MAIN_WORLD, ENKANOMIYA, CHASM];
        let (scene, spots) = scene_to_mark(here, others, |scene| {
            let (_, count) = left.iter().find(|(grown, _)| *grown == scene)?;
            Some(vec![spot; *count])
        });

        (scene, spots.len())
    }

    #[test]
    fn an_item_is_marked_where_the_player_is_then_in_the_main_world() {
        let everywhere = [(MAIN_WORLD, 3), (ENKANOMIYA, 1), (CHASM, 2)];

        assert_eq!(marked(CHASM, &everywhere), (CHASM, 2));
        assert_eq!(
            marked(CHASM, &[(MAIN_WORLD, 3), (CHASM, 0)]),
            (MAIN_WORLD, 3)
        );
        assert_eq!(
            marked(CHASM, &[(MAIN_WORLD, 3), (ENKANOMIYA, 1)]),
            (MAIN_WORLD, 3)
        );
    }

    #[test]
    fn a_main_world_picked_clean_marks_no_other_scene() {
        let picked = [(MAIN_WORLD, 0), (ENKANOMIYA, 2)];

        assert_eq!(marked(MAIN_WORLD, &picked), (MAIN_WORLD, 0));
        assert_eq!(marked(CHASM, &picked), (MAIN_WORLD, 0));
    }

    #[test]
    fn an_item_the_main_world_never_grows_is_marked_where_it_does() {
        let elsewhere = [(ENKANOMIYA, 0), (CHASM, 2)];

        assert_eq!(marked(MAIN_WORLD, &elsewhere), (CHASM, 2));
        assert_eq!(marked(MAIN_WORLD, &[]), (MAIN_WORLD, 0));
    }
}
