use open_shen_ecs::prelude::*;
use open_shen_proto::game::{PlayerEyePointStateNotify, VisionType, player_eye_point_state_notify};
use open_shen_types::{ConfigId, EntityCategory, EntityId, GroupId, Uid, Vec3};
use tracing::debug;

use crate::aoi::anchor::set_anchor;
use crate::aoi::system::refresh_view;
use crate::aoi::view::{PlayerView, ViewState};
use crate::aoi::vision::Visibility;
use crate::authority::AuthorityRule;
use crate::enter::ScenePresence;
use crate::entity::{
    PlayerOwned, SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, spawn_entities,
};
use crate::error::SceneError;
use crate::ids::InScene;
use crate::team::current_avatar;

const MEET: VisionContext = VisionContext {
    kind: VisionType::MEET,
    param: 0,
};

const MISS: VisionContext = VisionContext {
    kind: VisionType::MISS,
    param: 0,
};

/// A group region as the eye point notify describes it; the script crate fills it.
#[derive(Clone, Debug, PartialEq)]
pub struct EyeRegion {
    pub entity: Entity,
    pub id: EntityId,
    pub config_id: ConfigId,
    pub group_id: GroupId,
    pub pos: Vec3,
    pub shape: u32,
    pub size: Option<player_eye_point_state_notify::RegionSize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EyePointSpec {
    pub region: EyeRegion,
    /// Config id of the related big region in `region.group_id`; never spawned (official dummy).
    pub big_region: ConfigId,
    pub stream: EyeStream,
    /// -1 for none.
    pub fix_lod_level: i32,
}

/// Official `is_stream`, sent as `is_filter_stream_pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EyeStream {
    Stream,
    NoStream,
}

/// On the player: the view and load anchor follow `entity` instead of the current avatar.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct PlayerEyePoint {
    pub entity: Entity,
    pub spec: EyePointSpec,
}

/// Official `setEyePoint`: the same region again keeps the held point and its settings.
pub fn set_eye_point(
    world: &mut World,
    player: Entity,
    spec: EyePointSpec,
) -> Result<Entity, SceneError> {
    let (Some(presence), Some(uid)) = (
        world.get::<ScenePresence>(player).copied(),
        world.get::<PlayerUid>(player).map(|uid| uid.0),
    ) else {
        return Err(SceneError::NotInScene(player));
    };
    if let Some(held) = eye_point(world, player)
        && held.spec.region.entity == spec.region.entity
    {
        return Ok(held.entity);
    }

    drop_held(world, player);

    let eye = world.spawn(PlayerOwned(uid)).id();
    let spawn = SpawnSpec {
        scene: presence.scene,
        category: EntityCategory::EyePoint,
        transform: Transform {
            pos: spec.region.pos,
            rot: Vec3::ZERO,
        },
        visibility: Visibility::Hidden,
        authority: AuthorityRule::Owner(uid),
        id: SpawnId::Allocate,
    };
    if let Err(error) = spawn_entities(world, vec![(Some(eye), spawn)], MEET) {
        world.despawn(eye);
        return Err(error);
    }
    let pos = spec.region.pos;
    debug!(
        "{uid} looks from the eye point of region {} in group {}",
        spec.region.config_id.0, spec.region.group_id.0
    );
    world
        .entity_mut(player)
        .insert(PlayerEyePoint { entity: eye, spec });

    notify(world, player, uid);
    follow_eye(world, player, uid, presence.scene, pos);

    Ok(eye)
}

/// Official `clearEyePoint`: only a point set from `region`; false when there was none to clear.
pub fn clear_eye_point(world: &mut World, player: Entity, region: Entity) -> bool {
    let held = eye_point(world, player).is_some_and(|held| held.spec.region.entity == region);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return false;
    };
    if !held {
        return false;
    }

    drop_held(world, player);
    notify(world, player, uid);

    let avatar = current_avatar(world, player);
    let scene = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene);
    let placed = avatar
        .and_then(|avatar| world.get::<InScene>(avatar))
        .map(|held| held.scene);
    if let (Some(avatar), Some(scene)) = (avatar, scene)
        && placed == Some(scene)
        && let Some(pos) = world
            .get::<Transform>(avatar)
            .map(|transform| transform.pos)
    {
        follow_eye(world, player, uid, scene, pos);
    }

    true
}

pub fn eye_point(world: &World, player: Entity) -> Option<&PlayerEyePoint> {
    world.get::<PlayerEyePoint>(player)
}

/// Official `resetPlayerViewMgr`: a held point goes with a notify, before the view's miss.
pub(crate) fn drop_eye_point(world: &mut World, player: Entity) {
    if eye_point(world, player).is_none() {
        return;
    }
    drop_held(world, player);
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        notify(world, player, uid);
    }
}

/// The eye entity goes without a notify; the caller says what replaces it.
fn drop_held(world: &mut World, player: Entity) {
    let Some(held) = world.entity_mut(player).take::<PlayerEyePoint>() else {
        return;
    };
    if world.get_entity(held.entity).is_ok() {
        despawn_entities(world, &[held.entity], MISS);
    }
}

fn notify(world: &mut World, player: Entity, uid: Uid) {
    let notify = eye_notify(world, eye_point(world, player));
    send(world, Recipient::Player(uid), notify);
}

/// One view diff and an anchor move, as official's eye prop guard leaves behind.
fn follow_eye(world: &mut World, player: Entity, uid: Uid, scene: Entity, pos: Vec3) {
    set_anchor(world, player, scene, pos);
    let active = world
        .get::<PlayerView>(player)
        .is_some_and(|view| view.state == ViewState::Active && view.scene == Some(scene));
    if active {
        refresh_view(world, player, uid);
    }
}

/// Official `notifyEyePointState`; a despawned region leaves its fields out.
fn eye_notify(world: &World, held: Option<&PlayerEyePoint>) -> PlayerEyePointStateNotify {
    let Some(held) = held else {
        return PlayerEyePointStateNotify::default();
    };
    let pos = world
        .get::<Transform>(held.entity)
        .map_or(held.spec.region.pos, |transform| transform.pos);
    let notify = PlayerEyePointStateNotify {
        eye_point_pos: Some(to_vector(pos)),
        is_use_eye_point: true,
        is_filter_stream_pos: held.spec.stream == EyeStream::Stream,
        fix_lod_level: held.spec.fix_lod_level,
        ..PlayerEyePointStateNotify::default()
    };
    let region = &held.spec.region;
    if world.get::<InScene>(region.entity).is_none() {
        return notify;
    }

    PlayerEyePointStateNotify {
        region_config_id: region.config_id.0,
        region_shape: region.shape,
        region_entity_id: region.id.raw(),
        region_group_id: region.group_id.0,
        region_size: region.size.clone(),
        ..notify
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{SceneEntityAppearNotify, SceneEntityDisappearNotify};

    use super::*;
    use crate::aoi::{LoadAnchor, reset_view};
    use crate::entity::EntityKind;
    use crate::team::CurrentAvatar;
    use crate::testing::{self, Harness};

    const REGION_AT: Vec3 = Vec3::new(500.0, 0.0, 500.0);

    fn hidden_region(harness: &mut Harness, scene: Entity, pos: Vec3) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Region,
            transform: Transform {
                pos,
                rot: Vec3::ZERO,
            },
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };
        let born = VisionContext {
            kind: VisionType::BORN,
            param: 0,
        };
        spawn_entities(&mut harness.world, vec![(None, spec)], born).unwrap()[0]
    }

    fn spec(harness: &Harness, region: Entity, config: u32) -> EyePointSpec {
        let in_scene = harness.world.get::<InScene>(region).unwrap();
        let pos = harness.world.get::<Transform>(region).unwrap().pos;
        EyePointSpec {
            region: EyeRegion {
                entity: region,
                id: in_scene.id,
                config_id: ConfigId(config),
                group_id: GroupId(7),
                pos,
                shape: 1,
                size: Some(player_eye_point_state_notify::RegionSize::SphereRadius(8.0)),
            },
            big_region: ConfigId(90),
            stream: EyeStream::NoStream,
            fix_lod_level: 2,
        }
    }

    fn set(harness: &mut Harness, player: Entity, region: Entity, config: u32) -> Entity {
        let spec = spec(harness, region, config);
        set_eye_point(&mut harness.world, player, spec).unwrap()
    }

    fn notifies(harness: &mut Harness) -> Vec<PlayerEyePointStateNotify> {
        harness
            .sent::<PlayerEyePointStateNotify>()
            .into_iter()
            .map(|(to, notify)| {
                assert_eq!(to, Recipient::Player(testing::OWNER));
                notify
            })
            .collect()
    }

    fn id_of(harness: &Harness, entity: Entity) -> u32 {
        harness.world.get::<InScene>(entity).unwrap().id.raw()
    }

    fn seen(harness: &mut Harness) -> (Vec<u32>, Vec<u32>) {
        let appeared = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .map(|info| info.entity_id)
            .collect();
        let disappeared = harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .collect();
        (appeared, disappeared)
    }

    fn eye_world() -> (Harness, Entity, Entity, Entity) {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let region = hidden_region(&mut harness, scene, REGION_AT);
        harness.tick();
        harness.clear_sent();
        (harness, scene, avatar, region)
    }

    #[test]
    fn an_eye_point_spawns_at_the_region_and_tells_the_player_about_it() {
        let (mut harness, _, _, region) = eye_world();
        let owner = harness.player(harness.owner);
        let spec = spec(&harness, region, 4);

        let eye = set_eye_point(&mut harness.world, owner, spec.clone()).unwrap();

        let world = &harness.world;
        assert_eq!(
            world.get::<EntityKind>(eye),
            Some(&EntityKind(EntityCategory::EyePoint))
        );
        assert_eq!(world.get::<Transform>(eye).unwrap().pos, REGION_AT);
        assert_eq!(world.get::<Visibility>(eye), Some(&Visibility::Hidden));
        assert_eq!(eye_point(world, owner).unwrap().entity, eye);
        let sent = notifies(&mut harness);
        let expected = PlayerEyePointStateNotify {
            eye_point_pos: Some(to_vector(REGION_AT)),
            region_config_id: 4,
            region_shape: 1,
            is_use_eye_point: true,
            is_filter_stream_pos: false,
            region_entity_id: spec.region.id.raw(),
            region_group_id: 7,
            fix_lod_level: 2,
            region_size: Some(player_eye_point_state_notify::RegionSize::SphereRadius(8.0)),
            ..PlayerEyePointStateNotify::default()
        };
        assert_eq!(sent, [expected]);
    }

    #[test]
    fn the_view_and_the_anchor_follow_the_eye_point_until_it_is_cleared() {
        let (mut harness, scene, _, region) = eye_world();
        let owner = harness.player(harness.owner);
        let near_avatar = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let near_region = harness.spawn_in(scene, EntityCategory::Monster, REGION_AT);
        harness.tick();
        harness.clear_sent();

        let spec = spec(&harness, region, 4);
        set_eye_point(&mut harness.world, owner, spec).unwrap();
        harness.tick();
        let (appeared, disappeared) = seen(&mut harness);
        assert_eq!(appeared, [id_of(&harness, near_region)]);
        assert_eq!(disappeared, [id_of(&harness, near_avatar)]);
        let anchor = harness.world.get::<LoadAnchor>(owner).unwrap();
        assert_eq!(anchor.pos, REGION_AT);

        assert!(clear_eye_point(&mut harness.world, owner, region));
        harness.tick();
        let (appeared, disappeared) = seen(&mut harness);
        assert_eq!(appeared, [id_of(&harness, near_avatar)]);
        assert_eq!(disappeared, [id_of(&harness, near_region)]);
        assert_eq!(
            harness.world.get::<LoadAnchor>(owner).unwrap().pos,
            Vec3::ZERO
        );
        let sent = notifies(&mut harness);
        assert_eq!(sent.len(), 2);
        assert!(!sent[1].is_use_eye_point);
        assert!(eye_point(&harness.world, owner).is_none());
    }

    #[test]
    fn the_same_region_again_keeps_the_eye_point_and_sends_nothing() {
        let (mut harness, _, _, region) = eye_world();
        let owner = harness.player(harness.owner);
        let first = set(&mut harness, owner, region, 4);
        harness.clear_sent();

        let again = EyePointSpec {
            fix_lod_level: 5,
            ..spec(&harness, region, 4)
        };
        let second = set_eye_point(&mut harness.world, owner, again).unwrap();

        assert_eq!(first, second);
        assert_eq!(
            eye_point(&harness.world, owner).unwrap().spec.fix_lod_level,
            2
        );
        assert!(notifies(&mut harness).is_empty());
    }

    #[test]
    fn another_region_replaces_the_eye_point_with_one_notify() {
        let (mut harness, scene, _, region) = eye_world();
        let owner = harness.player(harness.owner);
        let first = set(&mut harness, owner, region, 4);
        let other = hidden_region(&mut harness, scene, Vec3::new(520.0, 0.0, 500.0));
        harness.clear_sent();

        let second = set(&mut harness, owner, other, 5);

        assert!(harness.world.get_entity(first).is_err());
        assert_ne!(first, second);
        let sent = notifies(&mut harness);
        assert_eq!(sent.len(), 1);
        assert_eq!(
            (sent[0].is_use_eye_point, sent[0].region_config_id),
            (true, 5)
        );
    }

    #[test]
    fn clearing_another_region_keeps_the_eye_point() {
        let (mut harness, scene, _, region) = eye_world();
        let owner = harness.player(harness.owner);
        set(&mut harness, owner, region, 4);
        let other = hidden_region(&mut harness, scene, Vec3::new(520.0, 0.0, 500.0));
        harness.clear_sent();

        assert!(!clear_eye_point(&mut harness.world, owner, other));
        assert!(eye_point(&harness.world, owner).is_some());
        assert!(notifies(&mut harness).is_empty());
    }

    #[test]
    fn the_eye_point_clears_once_the_player_has_no_current_avatar() {
        let (mut harness, _, avatar, region) = eye_world();
        let owner = harness.player(harness.owner);
        let eye = set(&mut harness, owner, region, 4);
        harness.clear_sent();

        harness.world.entity_mut(avatar).remove::<CurrentAvatar>();
        harness.tick();

        assert!(eye_point(&harness.world, owner).is_none());
        assert!(harness.world.get_entity(eye).is_err());
        let sent = notifies(&mut harness);
        assert_eq!(sent.len(), 1);
        assert!(!sent[0].is_use_eye_point);
    }

    #[test]
    fn a_view_reset_drops_the_eye_point_and_says_so_before_the_miss() {
        let (mut harness, _, _, region) = eye_world();
        let owner = harness.player(harness.owner);
        set(&mut harness, owner, region, 4);
        harness.tick();
        harness.clear_sent();

        reset_view(&mut harness.world, owner);

        assert!(eye_point(&harness.world, owner).is_none());
        let sent: Vec<&str> = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|sent| {
                if PlayerEyePointStateNotify::try_from(sent.packet.clone()).is_ok() {
                    "eye"
                } else if SceneEntityDisappearNotify::try_from(sent.packet).is_ok() {
                    "miss"
                } else {
                    "other"
                }
            })
            .collect();
        assert_eq!(sent, ["eye", "miss"]);
    }

    #[test]
    fn a_despawned_region_leaves_its_fields_out_of_the_notify() {
        let (mut harness, _, _, region) = eye_world();
        let owner = harness.player(harness.owner);
        set(&mut harness, owner, region, 4);
        crate::entity::despawn_entities(
            &mut harness.world,
            &[region],
            VisionContext {
                kind: VisionType::MISS,
                param: 0,
            },
        );

        let held = eye_point(&harness.world, owner).cloned();
        let notify = eye_notify(&harness.world, held.as_ref());

        assert!(notify.is_use_eye_point);
        assert_eq!((notify.region_entity_id, notify.region_config_id), (0, 0));
        assert_eq!(notify.region_size, None);
    }
}
