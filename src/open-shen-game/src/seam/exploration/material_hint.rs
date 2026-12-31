//! "Go to collect": the item a player tracks, and the areas their map marks for it.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::material_hint::{Spot, TrackedSpecialty};
use open_shen_proto::game::{
    MaterialHint, MaterialHintNotify, MaterialHintReq, MaterialHintRsp, VectorPlane,
};
use open_shen_resources::AnimalEntity;
use open_shen_types::{ConfigId, GroupId, ItemId, SceneId, Uid, Vec2};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_gadget::gadget::death::GadgetDied;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_gadget::interact::EnvAnimalCaught;
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::scripts::oneoff_gather::dead_gadgets;
use open_shen_world_group::scripts::sought::Standing;
use open_shen_world_group::scripts::{SceneGroups, SceneScripts};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::current_avatar;

use super::is_player_scene;

/// Where nearly every specialty grows.
const MAIN_WORLD: SceneId = SceneId(3);

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(on_material_hint);
    r.on_event(on_gathered);
    r.on_event(on_animal_caught);
    r.on_event(on_animal_killed);
    r.on_event(on_ore_mined);
}

/// The client sends its tracked item again at each scene entry, 0 for none or to stop.
pub(super) fn on_material_hint(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MaterialHintReq,
) -> MaterialHintRsp {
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
    let here = scene_of(world, ctx.player);
    let (scene, spots) = scene_to_mark(here, scripted_scenes(world), |scene| {
        spots(world, scene, tracked.item)
    });
    tracked.scene = scene;
    tracked.refill(from(world, ctx.player), &spots);
    notify(world, ctx.uid, &tracked);
    world.entity_mut(ctx.player).insert(tracked);

    rsp
}

fn scene_of(world: &World, player: Entity) -> SceneId {
    world
        .get::<ScenePresence>(player)
        .map_or(MAIN_WORLD, |at| at.scene_id)
}

fn on_gathered(world: &mut World, event: &Gathered) {
    picked(world, event.uid, event.group_id, event.config_id);
}

pub(super) fn on_animal_caught(world: &mut World, event: &EnvAnimalCaught) {
    picked(world, event.uid, event.group_id, event.config_id);
}

fn on_animal_killed(world: &mut World, event: &MonsterDied) {
    gone_for_everyone(world, event.scene, event.group_id, event.config_id);
}

/// Ore is broken for its item, so no `Gathered` tells of it.
fn on_ore_mined(world: &mut World, event: &GadgetDied) {
    gone_for_everyone(world, event.scene, event.group_id, event.config_id);
}

/// A pick names no scene, it is the player's own.
fn picked(world: &mut World, uid: Uid, group: GroupId, config: ConfigId) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let scene = scene_of(world, player);
    collected(world, uid, scene, group, config);
}

/// Whoever killed or broke it, nobody in this world can collect it any more.
fn gone_for_everyone(world: &mut World, scene: Entity, group: GroupId, config: ConfigId) {
    let Some(scene) = world.get::<SceneRoot>(scene).map(|root| root.id) else {
        return;
    };

    let players = world.resource::<PlayerIndex>().iter();
    let uids: Vec<Uid> = players.map(|(uid, _)| uid).collect();
    for uid in uids {
        collected(world, uid, scene, group, config);
    }
}

/// A pick in a marked area lowers its count, and the last one there marks the next area.
fn collected(world: &mut World, uid: Uid, scene: SceneId, group: GroupId, config: ConfigId) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let Some(mut tracked) = world.get::<TrackedSpecialty>(player).cloned() else {
        return;
    };

    // Another scene can hold the same group.
    if tracked.scene != scene || !tracked.pick(group, config) {
        return;
    }

    let mut spots = spots(world, tracked.scene, tracked.item).unwrap_or_default();
    // A killed animal or broken ore still stands while its death is told.
    spots.retain(|spot| (spot.group, spot.config) != (group, config));
    tracked.refill(from(world, player), &spots);
    notify(world, uid, &tracked);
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

/// Where the item can be had in the scene now, `None` where it never grows or lives.
fn spots(world: &World, scene: SceneId, item: ItemId) -> Option<Vec<Spot>> {
    if !is_player_scene(world, scene) {
        return None;
    }

    let groups = world
        .get_resource::<SceneScripts>()?
        .0
        .get(&scene)
        .cloned()?;

    let points = points_left(world, scene, &groups, item);
    let animals = animals_left(world, scene, &groups, item);
    if points.is_none() && animals.is_none() {
        return None;
    }

    Some(points.into_iter().chain(animals).flatten().collect())
}

/// The item's gather points that are not picked, `None` without any.
fn points_left(
    world: &World,
    scene: SceneId,
    groups: &SceneGroups,
    item: ItemId,
) -> Option<Vec<Spot>> {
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

/// The animals a catch gives the item for that stand now, `None` without any in the scripts.
///
/// A dynamic group's are left out, as its gather points are.
fn animals_left(
    world: &World,
    scene: SceneId,
    groups: &SceneGroups,
    item: ItemId,
) -> Option<Vec<Spot>> {
    let data = &world.resource::<GameData>().0;
    let givers: BTreeSet<u32> = data
        .monster()
        .env_animal_gathers
        .iter()
        .filter(|row| row.entity_type == AnimalEntity::Monster)
        .filter(|row| row.gather_items.iter().any(|given| given.item == item))
        .map(|row| row.animal_id)
        .collect();

    let mut placed = groups
        .sought
        .iter()
        .filter(|member| member.kind == MemberKind::Monster && !member.is_dynamic)
        .filter(|member| givers.contains(&member.id))
        .peekable();
    placed.peek()?;

    let standing = placed.filter(|member| matches!(member.standing(world, scene), Standing::Up(_)));
    let spots = standing.map(|member| Spot {
        group: member.group,
        config: member.config,
        pos: member.pos.xz(),
    });

    Some(spots.collect())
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
