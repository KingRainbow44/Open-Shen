//! Official `CharAmusementCommonGallery`: the score, target and finish flags Lua sets.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SceneGalleryCharAmusementInfo, SceneGalleryInfo, scene_gallery_info};
use open_shen_types::Retcode;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, StopReason, mark_info};

/// Official 3.4 maps the first seven; the last four are 7.2 types on the same kind.
pub(crate) const KINDS: [GalleryKind; 11] = [
    GalleryKind::CharAmuseSpinBall,
    GalleryKind::CharAmusePillar,
    GalleryKind::CharAmuseRunOnWater,
    GalleryKind::CharAmuseBaseBall,
    GalleryKind::CharAmuseFootBall,
    GalleryKind::CharAmuseBrickWall,
    GalleryKind::CharAmuseBattle,
    GalleryKind::CharAmuseAceCombat,
    GalleryKind::CharAmuseBasketballShoot,
    GalleryKind::CharAmuseBrokenFloor,
    GalleryKind::CharAmuseCustom,
];

pub(crate) const fn def(kind: GalleryKind) -> GalleryKindDef {
    GalleryKindDef {
        kind,
        init,
        can_start: None,
        on_start: Some(on_start),
        on_stop: Some(on_stop),
        on_player_enter: None,
        fill_info: Some(fill_info),
        settle_detail: None,
        update_score: Some(update_score),
        on_avatar_died: None,
    }
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CharAmusementScore {
    pub cur_score: u32,
    pub max_score: u32,
    pub is_last_level: bool,
    pub is_finish: bool,
    pub is_success: bool,
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world
        .entity_mut(gallery)
        .insert(CharAmusementScore::default());
    Ok(())
}

fn on_start(world: &mut World, gallery: Entity) {
    if let Some(mut score) = world.get_mut::<CharAmusementScore>(gallery) {
        *score = CharAmusementScore::default();
    }
}

/// Official `onStop`: the scene's first char amusement play keeps the reason.
fn on_stop(world: &mut World, gallery: Entity, reason: StopReason) {
    if let Some(scene) = world.get::<Gallery>(gallery).map(|held| held.scene) {
        crate::multistage::char_amusement::on_gallery_stop(world, scene, reason);
    }
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(score) = world.get::<CharAmusementScore>(gallery) else {
        return;
    };
    let char_amusement = SceneGalleryCharAmusementInfo {
        cur_score: score.cur_score,
        max_score: score.max_score,
        is_last_level: score.is_last_level,
        is_finish: score.is_finish,
        is_success: score.is_success,
        ..SceneGalleryCharAmusementInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::CharAmusementInfo(char_amusement));
}

/// Official `updatePlayerScore`: each key Lua gave, then the info notify; never refused.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let number = |key| {
        update
            .numbers
            .get(key)
            .and_then(|value| u32::try_from(*value).ok())
    };
    let Some(mut score) = world.get_mut::<CharAmusementScore>(gallery) else {
        return Ok(());
    };
    if let Some(added) = number("add_score") {
        score.cur_score = score.cur_score.saturating_add(added);
    }
    if let Some(max) = number("max_score") {
        score.max_score = max;
    }
    if let Some(flag) = update.flag("is_last_level") {
        score.is_last_level = flag;
    }
    if let Some(flag) = update.flag("is_finish") {
        score.is_finish = flag;
    }
    if let Some(flag) = update.flag("is_success") {
        score.is_success = flag;
    }

    mark_info(world, gallery);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::gallery::{start, stop, update_player_score};
    use crate::multistage::{self, char_amusement};
    use crate::testing::*;

    fn started(harness: &mut Harness) -> Entity {
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, FOOTBALL).unwrap();
        harness.settle();
        harness.drain();
        gallery
    }

    fn last_info(harness: &mut Harness) -> SceneGalleryCharAmusementInfo {
        let sent = harness.sent::<SceneGalleryInfoNotify>();
        let info = sent.last().unwrap().1.gallery_info.clone().unwrap().info;
        match info {
            Some(scene_gallery_info::Info::CharAmusementInfo(info)) => info,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn every_char_amuse_type_of_7_2_runs_on_the_kind() {
        let harness = Harness::new();
        let names = [
            "SPIN_BALL",
            "PILLAR",
            "RUN_ON_WATER",
            "BASE_BALL",
            "FOOT_BALL",
            "BRICK_WALL",
            "BATTLE",
            "ACE_COMBAT",
            "BASKETBALL_SHOOT",
            "BROKEN_FLOOR",
            "CUSTOM",
        ];

        for name in names {
            let kind = GalleryKind::from_name(&format!("GALLERY_TYPE_CHAR_AMUSE_{name}"));
            let def = crate::gallery::kinds::def_of(&harness.world, kind);
            assert!(def.is_some_and(|def| def.update_score.is_some()), "{name}");
        }
    }

    #[test]
    fn an_update_sets_the_target_adds_the_score_and_sends_the_info() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness);
        let numbers = |pairs: &[(&str, i64)]| {
            let pairs = pairs.iter().map(|(key, value)| ((*key).to_owned(), *value));
            ScoreUpdate {
                numbers: pairs.collect(),
                ..ScoreUpdate::default()
            }
        };
        let finish = ScoreUpdate {
            flags: BTreeMap::from([
                ("is_last_level".to_owned(), true),
                ("is_finish".to_owned(), true),
            ]),
            ..ScoreUpdate::default()
        };

        update_player_score(&mut harness.world, gallery, &numbers(&[("max_score", 35)])).unwrap();
        harness.settle();
        let target = last_info(&mut harness);
        update_player_score(&mut harness.world, gallery, &numbers(&[("add_score", 2)])).unwrap();
        update_player_score(&mut harness.world, gallery, &numbers(&[("add_score", 3)])).unwrap();
        update_player_score(&mut harness.world, gallery, &finish).unwrap();
        harness.settle();

        assert_eq!((target.cur_score, target.max_score), (0, 35));
        let info = last_info(&mut harness);
        assert_eq!((info.cur_score, info.max_score), (5, 35));
        assert_eq!(
            (info.is_last_level, info.is_finish, info.is_success),
            (true, true, false)
        );
    }

    #[test]
    fn the_start_zeroes_the_score() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness);
        let mut score = harness
            .world
            .get_mut::<CharAmusementScore>(gallery)
            .unwrap();
        score.cur_score = 4;

        on_start(&mut harness.world, gallery);

        let score = harness.world.get::<CharAmusementScore>(gallery).unwrap();
        assert_eq!(*score, CharAmusementScore::default());
    }

    #[test]
    fn the_stop_reason_reaches_the_play_until_its_next_gallery_stage() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness);
        let scene = harness.scene();
        let uids = BTreeSet::from([OWNER]);
        let play = multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            7,
            uids,
            &BTreeMap::new(),
        )
        .unwrap();

        stop(&mut harness.world, gallery, StopReason::LuaFail, false);
        let stopped = harness.world.get::<char_amusement::CharAmusementPlay>(play);
        let stopped = stopped.unwrap().stop_reason;
        let index = BTreeMap::from([("gallery_stage_index".to_owned(), 1)]);
        let stage = char_amusement::GALLERY;
        multistage::start_stage(&mut harness.world, play, 0, stage, "Play", &index).unwrap();

        assert_eq!(stopped, StopReason::LuaFail);
        let held = harness.world.get::<char_amusement::CharAmusementPlay>(play);
        assert_eq!(held.unwrap().stop_reason, StopReason::None);
    }
}
