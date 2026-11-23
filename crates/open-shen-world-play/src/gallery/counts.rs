//! Official `BulletGallery` and `BrokenFloorGallery`: a count per player that Lua adds to.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GalleryBrokenFloorFallNotify, GalleryBulletHitNotify, SceneGalleryBrokenFloorInfo,
    SceneGalleryBulletInfo, SceneGalleryInfo, scene_gallery_info,
};
use open_shen_types::{Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, scoring_player};

pub(crate) const BULLET_DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::BulletGame,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_bullet_info),
    settle_detail: None,
    update_score: Some(add_hits),
    on_avatar_died: None,
};

pub(crate) const BROKEN_FLOOR_DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::BrokenFloor,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_broken_floor_info),
    settle_detail: None,
    update_score: Some(add_falls),
    on_avatar_died: None,
};

/// On the gallery entity: hits for a bullet game, falls for a broken floor.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerCounts(pub BTreeMap<Uid, u32>);

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world.entity_mut(gallery).insert(PlayerCounts::default());
    Ok(())
}

/// Adds the table's `key` to the caller's count and returns the caller with the new total.
fn add_to_count(
    world: &mut World,
    gallery: Entity,
    update: &ScoreUpdate,
    key: &str,
) -> Result<(Uid, u32), Retcode> {
    let uid = scoring_player(world, gallery, update)?;
    let added = update.numbers.get(key).ok_or(Retcode::FAIL)?;
    let added = u32::try_from(*added).map_err(|_| Retcode::FAIL)?;

    let mut counts = world
        .get_mut::<PlayerCounts>(gallery)
        .ok_or(Retcode::FAIL)?;
    let count = counts.0.entry(uid).or_default();
    *count = count.saturating_add(added);

    Ok((uid, *count))
}

/// Table key `add_hit_count`.
fn add_hits(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let (uid, hit_count) = add_to_count(world, gallery, update, "add_hit_count")?;
    let gallery_id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id.0;
    let notify = GalleryBulletHitNotify {
        gallery_id,
        hit_count,
        ..GalleryBulletHitNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    Ok(())
}

/// Table key `add_fall_count`.
fn add_falls(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let (uid, fall_count) = add_to_count(world, gallery, update, "add_fall_count")?;
    let gallery_id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id.0;
    let notify = GalleryBrokenFloorFallNotify {
        gallery_id,
        fall_count,
        ..GalleryBrokenFloorFallNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    Ok(())
}

/// The counts by raw uid and the gallery's end, both info oneofs' fields.
fn counts_and_end(world: &World, gallery: Entity) -> Option<(BTreeMap<u32, u32>, u32)> {
    let end_time = world.get::<Gallery>(gallery)?.stage.end_s();
    let counts = world.get::<PlayerCounts>(gallery)?;
    let by_uid = counts
        .0
        .iter()
        .map(|(uid, count)| (uid.0, *count))
        .collect();
    Some((by_uid, end_time))
}

fn fill_bullet_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some((hit_count_map, end_time)) = counts_and_end(world, gallery) else {
        return;
    };
    let bullet = SceneGalleryBulletInfo {
        hit_count_map,
        end_time,
        ..SceneGalleryBulletInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::BulletInfo(bullet));
}

fn fill_broken_floor_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some((fall_count_map, end_time)) = counts_and_end(world, gallery) else {
        return;
    };
    let floor = SceneGalleryBrokenFloorInfo {
        fall_count_map,
        end_time,
        ..SceneGalleryBrokenFloorInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::BrokenFloorInfo(floor));
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::gallery::{start, update_player_score};
    use crate::testing::*;

    fn started(harness: &mut Harness, id: crate::gallery::GalleryId) -> Entity {
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, id).unwrap();
        harness.settle();
        harness.drain();
        gallery
    }

    fn adding(key: &str, count: i64) -> ScoreUpdate {
        ScoreUpdate {
            numbers: BTreeMap::from([(key.to_owned(), count)]),
            uid: Some(OWNER),
            ..ScoreUpdate::default()
        }
    }

    #[test]
    fn a_bullet_hit_adds_to_the_players_count_and_tells_only_that_player() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, BULLET);
        harness.add_guest();
        harness.drain();

        update_player_score(&mut harness.world, gallery, &adding("add_hit_count", 2)).unwrap();
        update_player_score(&mut harness.world, gallery, &adding("add_hit_count", 3)).unwrap();
        harness.settle();

        let hits = harness.sent::<GalleryBulletHitNotify>();
        let last = &hits[1];
        assert_eq!(last.0, Recipient::Player(OWNER));
        assert_eq!((last.1.gallery_id, last.1.hit_count), (BULLET.0, 5));
        let counts = harness.world.get::<PlayerCounts>(gallery).unwrap();
        assert_eq!(counts.0, BTreeMap::from([(OWNER, 5)]));
        assert!(harness.sent::<SceneGalleryInfoNotify>().is_empty());
    }

    #[test]
    fn a_broken_floor_fall_counts_per_player_in_the_info() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, BROKEN_FLOOR).unwrap();

        update_player_score(&mut harness.world, gallery, &adding("add_fall_count", 1)).unwrap();
        harness.settle();

        let falls = harness.sent::<GalleryBrokenFloorFallNotify>();
        assert_eq!(falls[0].1.fall_count, 1);
        let infos = harness.sent::<SceneGalleryInfoNotify>();
        let info = infos[0].1.gallery_info.clone().unwrap();
        let Some(scene_gallery_info::Info::BrokenFloorInfo(floor)) = info.info else {
            panic!("{info:?}");
        };
        assert_eq!(floor.fall_count_map, BTreeMap::from([(OWNER.0, 1)]));
        assert_eq!(floor.end_time, info.end_time);
        assert_ne!(floor.end_time, 0);
    }

    #[test]
    fn a_count_without_its_key_is_refused() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, BULLET);
        let stranger = ScoreUpdate {
            uid: Some(GUEST),
            ..adding("add_hit_count", 1)
        };
        let below_zero = adding("add_hit_count", -1);

        let missing = update_player_score(&mut harness.world, gallery, &adding("hits", 1));
        let negative = update_player_score(&mut harness.world, gallery, &below_zero);
        let outsider = update_player_score(&mut harness.world, gallery, &stranger);

        for refused in [missing, negative, outsider] {
            assert_eq!(refused, Err(Retcode::FAIL));
        }
        assert!(
            harness
                .world
                .get::<PlayerCounts>(gallery)
                .unwrap()
                .0
                .is_empty()
        );
    }
}
