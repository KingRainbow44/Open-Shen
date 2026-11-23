//! Official `FlowerGallery`: one shared catch score against a target scaled by the player count.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GalleryFlowerCatchNotify, GalleryFlowerStartParam, SceneGalleryFlowerInfo, SceneGalleryInfo,
    gallery_start_notify, scene_gallery_info,
};
use open_shen_types::Retcode;
use open_shen_world_scene::scene::players_in_scene;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::param::{row_param, split_map};
use crate::gallery::{Gallery, StartDetail, StopReason, recipients, scoring_player, stop};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::CatchFlower,
    init,
    can_start: None,
    on_start: Some(on_start),
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

/// On the gallery entity.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Flower {
    base_target: u32,
    coefs: BTreeMap<u32, f32>,
    pub score: u32,
    /// `base_target` scaled for the scene's players at the start.
    pub target: u32,
}

impl Flower {
    /// `["200", "1:1;2:1.2;3:1.4", ...]`: the target, then a coefficient per scene player count.
    pub fn from_param(param: &[String]) -> Option<Self> {
        let [target, coefs, ..] = param else {
            return None;
        };
        let base_target = target.trim().parse().ok()?;
        Some(Self {
            base_target,
            coefs: split_map(coefs, ';')?,
            score: 0,
            target: base_target,
        })
    }

    /// Official `onStart`: an unlisted player count keeps the target as it is.
    fn scale_target(&mut self, players: u32) {
        let coef = self.coefs.get(&players).copied().unwrap_or(1.0);
        self.target = (self.base_target as f32 * coef) as u32;
    }

    /// A negative catch takes away, never below 0.
    fn catch(&mut self, delta: i32) {
        self.score = if delta >= 0 {
            self.score.saturating_add(delta.unsigned_abs())
        } else {
            self.score.saturating_sub(delta.unsigned_abs())
        };
    }
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    let flower = row_param(world, gallery).and_then(|param| Flower::from_param(&param));
    let flower = flower.ok_or(Retcode::FAIL)?;
    world.entity_mut(gallery).insert(flower);
    Ok(())
}

fn on_start(world: &mut World, gallery: Entity) {
    let Some(scene) = world.get::<Gallery>(gallery).map(|held| held.scene) else {
        return;
    };
    let players = players_in_scene(world, scene).len() as u32;
    let Some(mut flower) = world.get_mut::<Flower>(gallery) else {
        return;
    };
    flower.scale_target(players);

    let start_param = GalleryFlowerStartParam {
        target_score: flower.target,
        ..GalleryFlowerStartParam::default()
    };
    let detail = gallery_start_notify::Detail::FlowerStartParam(start_param);
    world.entity_mut(gallery).insert(StartDetail(detail));
}

/// Table key `catch_flower_score`, signed.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    scoring_player(world, gallery, update)?;
    let delta = update
        .numbers
        .get("catch_flower_score")
        .ok_or(Retcode::FAIL)?;
    let delta = i32::try_from(*delta).map_err(|_| Retcode::FAIL)?;
    let gallery_id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id.0;

    let mut flower = world.get_mut::<Flower>(gallery).ok_or(Retcode::FAIL)?;
    flower.catch(delta);
    let (cur_score, reached) = (flower.score, flower.score >= flower.target);
    let notify = GalleryFlowerCatchNotify {
        cur_score,
        gallery_id,
        ..GalleryFlowerCatchNotify::default()
    };
    send(
        world,
        Recipient::Players(recipients(world, gallery)),
        notify,
    );

    if reached {
        stop(world, gallery, StopReason::None, true);
    }

    Ok(())
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let (Some(held), Some(flower)) = (world.get::<Gallery>(gallery), world.get::<Flower>(gallery))
    else {
        return;
    };
    let flower_info = SceneGalleryFlowerInfo {
        cur_score: flower.score,
        target_score: flower.target,
        end_time: held.stage.end_s(),
        ..SceneGalleryFlowerInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::FlowerInfo(flower_info));
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{GalleryStartNotify, GalleryStopNotify, SceneGalleryInfoNotify};
    use open_shen_types::Uid;

    use super::*;
    use crate::gallery::{find, start, update_player_score};
    use crate::testing::*;

    fn catch(uid: Uid, delta: i64) -> ScoreUpdate {
        ScoreUpdate {
            numbers: BTreeMap::from([("catch_flower_score".to_owned(), delta)]),
            uid: Some(uid),
            ..ScoreUpdate::default()
        }
    }

    fn param(entries: [&str; 4]) -> Vec<String> {
        entries.map(str::to_owned).to_vec()
    }

    #[test]
    fn a_row_needs_a_target_and_parses_its_coefficients() {
        let mut flower = Flower::from_param(&param(["200", "1:1;2:1.2;3:1.4", "", ""])).unwrap();
        flower.scale_target(2);
        let target_for_two = flower.target;
        flower.scale_target(9);

        assert_eq!((target_for_two, flower.target), (240, 200));
        assert!(Flower::from_param(&param(["150", "", "", ""])).is_some());
        assert!(Flower::from_param(&param(["", "1:1", "", ""])).is_none());
        assert!(Flower::from_param(&param(["200", "1:x", "", ""])).is_none());
    }

    #[test]
    fn the_target_scales_with_the_scene_player_count_and_rides_the_start_notify() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        let scene = harness.scene();

        let gallery = start(&mut harness.world, scene, FLOWER).unwrap();
        harness.settle();

        let starts = harness.sent::<GalleryStartNotify>();
        let detail = starts[0].1.detail.clone();
        let Some(gallery_start_notify::Detail::FlowerStartParam(start_param)) = detail else {
            panic!("{detail:?}");
        };
        assert_eq!(start_param.target_score, 240);
        assert_eq!(harness.world.get::<Flower>(gallery).unwrap().target, 240);
        let infos = harness.sent::<SceneGalleryInfoNotify>();
        let info = infos[0].1.gallery_info.clone().unwrap();
        let Some(scene_gallery_info::Info::FlowerInfo(flower)) = info.info else {
            panic!("{info:?}");
        };
        assert_eq!((flower.cur_score, flower.target_score), (0, 240));
        assert_eq!(flower.end_time, info.end_time);
    }

    #[test]
    fn a_catch_scores_for_everyone_and_floors_at_zero() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, FLOWER).unwrap();
        harness.settle();
        harness.drain();
        let missing = ScoreUpdate {
            uid: Some(OWNER),
            ..ScoreUpdate::default()
        };

        update_player_score(&mut harness.world, gallery, &catch(GUEST, 30)).unwrap();
        update_player_score(&mut harness.world, gallery, &catch(OWNER, -50)).unwrap();
        update_player_score(&mut harness.world, gallery, &catch(OWNER, 12)).unwrap();
        let refused = update_player_score(&mut harness.world, gallery, &missing);
        harness.settle();

        let catches = harness.sent::<GalleryFlowerCatchNotify>();
        let scores: Vec<u32> = catches.iter().map(|(_, notify)| notify.cur_score).collect();
        assert_eq!(scores, [30, 0, 12]);
        assert_eq!(catches[0].0, Recipient::Players(vec![OWNER, GUEST]));
        assert_eq!(catches[0].1.add_score, 0);
        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn reaching_the_target_stops_the_gallery_with_the_interrupt_flag() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, FLOWER).unwrap();
        harness.settle();
        harness.sequence();

        update_player_score(&mut harness.world, gallery, &catch(OWNER, 199)).unwrap();
        let below = find(&harness.world, scene, FLOWER).is_some();
        update_player_score(&mut harness.world, gallery, &catch(OWNER, 1)).unwrap();
        harness.settle();

        assert!(below);
        assert!(find(&harness.world, scene, FLOWER).is_none());
        assert_eq!(harness.sequence(), ["9 71 6002 1"]);
        let stops = harness.sent::<GalleryStopNotify>();
        assert_eq!(stops[0].1.reason.0, StopReason::None.code() as i32);
    }
}
