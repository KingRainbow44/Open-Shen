//! Official `HideAndSeekGallery`: what the group's `UpdatePlayerGalleryScore` says of a round.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SceneGalleryHideAndSeekInfo, SceneGalleryInfo, scene_gallery_info};
use open_shen_types::{Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, mark_info};
use crate::multistage;

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::HideAndSeek,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

/// Official `hunter_visible_uid_vec_`, `caught_uid_set_`, `ghost_uid_set_` and `result_opt_`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HideAndSeekRound {
    pub visible: Vec<Uid>,
    pub caught: BTreeSet<Uid>,
    pub ghosts: BTreeSet<Uid>,
    pub hunter_won: Option<bool>,
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world
        .entity_mut(gallery)
        .insert(HideAndSeekRound::default());
    Ok(())
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(round) = world.get::<HideAndSeekRound>(gallery) else {
        return;
    };
    let shown = SceneGalleryHideAndSeekInfo {
        visible_uid_list: round.visible.iter().map(|uid| uid.0).collect(),
        caught_uid_list: round.caught.iter().map(|uid| uid.0).collect(),
        ..SceneGalleryHideAndSeekInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::HideAndSeekInfo(shown));
}

/// Official `updatePlayerScore`: every failure, an unknown `update_type` too, is -1.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    match update.text("update_type") {
        Some("updateVisibleUidList") => {
            let listed = update.list("uid_list").ok_or(Retcode::FAIL)?;
            let visible = listed
                .iter()
                .map(|uid| player_of(world, gallery, Some(*uid)))
                .collect::<Result<Vec<_>, _>>()?;
            round_mut(world, gallery)?.visible = visible;
            mark_info(world, gallery);
        }
        Some("updateCaughtUid") => {
            let uid = player_of(world, gallery, update.numbers.get("caught_uid").copied())?;
            if !round_mut(world, gallery)?.caught.insert(uid) {
                return Err(Retcode::FAIL);
            }
            mark_info(world, gallery);
        }
        Some("updateGhostUid") => {
            let uid = player_of(world, gallery, update.numbers.get("ghost_uid").copied())?;
            // Official also sends `HideAndSeekPlayerCapturedNotify`, which no client has an id for.
            if !round_mut(world, gallery)?.ghosts.insert(uid) {
                return Err(Retcode::FAIL);
            }
        }
        Some("updateGalleryResult") => {
            let hunter_won = update.flag("is_hunter_win").ok_or(Retcode::FAIL)?;
            round_mut(world, gallery)?.hunter_won = Some(hunter_won);

            let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
            let play = multistage::hide_and_seek::of_gallery(world, held.scene, held.id);
            multistage::end_stage(world, play.ok_or(Retcode::FAIL)?, true);
        }
        _ => return Err(Retcode::FAIL),
    }

    Ok(())
}

/// Official's `player_info_map_` check: one of the uids the gallery started for.
fn player_of(world: &World, gallery: Entity, uid: Option<i64>) -> Result<Uid, Retcode> {
    let uid = uid.and_then(|uid| u32::try_from(uid).ok()).map(Uid);
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    uid.filter(|uid| held.players.contains(uid))
        .ok_or(Retcode::FAIL)
}

fn round_mut(world: &mut World, gallery: Entity) -> Result<Mut<'_, HideAndSeekRound>, Retcode> {
    world
        .get_mut::<HideAndSeekRound>(gallery)
        .ok_or(Retcode::FAIL)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::gallery::{self, GalleryStage};
    use crate::multistage::hide_and_seek::{self, HideAndSeekPlay, HideAndSeekStage};
    use crate::testing::*;

    const STRANGER: Uid = Uid(9);

    /// A two-player round on `HIDE_MAP`, its seek just started.
    fn seeking(harness: &mut Harness) -> (Entity, Entity) {
        harness.add_guest();
        let start = hide_and_seek::HideAndSeekStart {
            map_id: HIDE_MAP,
            activity_id: 5111,
            owner: OWNER,
            hunter: OWNER,
            players: [OWNER, GUEST].into(),
            match_id: 0,
        };
        let play = hide_and_seek::start(&mut harness.world, 1, start).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
        harness.advance(Duration::from_secs(10 + 70 + 40));
        harness.drain();

        let scene = harness.scene();
        let gallery = gallery::find(&harness.world, scene, HIDE_GALLERY).unwrap();
        (play, gallery)
    }

    fn typed(update_type: &str) -> ScoreUpdate {
        let mut update = ScoreUpdate::default();
        update
            .texts
            .insert("update_type".into(), update_type.into());
        update
    }

    fn with_uid(update_type: &str, key: &str, uid: Uid) -> ScoreUpdate {
        let mut update = typed(update_type);
        update.numbers.insert(key.into(), uid.0.into());
        update
    }

    fn round(harness: &Harness, gallery: Entity) -> HideAndSeekRound {
        harness
            .world
            .get::<HideAndSeekRound>(gallery)
            .unwrap()
            .clone()
    }

    fn stage(harness: &Harness, play: Entity) -> HideAndSeekStage {
        harness.world.get::<HideAndSeekPlay>(play).unwrap().stage
    }

    #[test]
    fn the_result_ends_the_seek_and_the_play_settles() {
        let mut harness = Harness::new();
        let (play, gallery) = seeking(&mut harness);
        assert_eq!(stage(&harness, play), HideAndSeekStage::Seek);
        let mut result = typed("updateGalleryResult");
        result.flags.insert("is_hunter_win".into(), false);

        gallery::update_player_score(&mut harness.world, gallery, &result).unwrap();
        harness.settle();

        assert_eq!(stage(&harness, play), HideAndSeekStage::Settle);
        let held = harness.world.get::<Gallery>(gallery);
        assert!(held.is_none_or(|held| matches!(held.stage, GalleryStage::Stopped(_))));
        harness.advance(Duration::from_secs(20));
        assert!(harness.world.get_entity(play).is_err());
    }

    #[test]
    fn visible_and_caught_uids_fill_the_gallery_info() {
        let mut harness = Harness::new();
        let (_, gallery) = seeking(&mut harness);
        let mut visible = typed("updateVisibleUidList");
        visible.lists.insert("uid_list".into(), vec![2, 1]);
        let caught = with_uid("updateCaughtUid", "caught_uid", GUEST);
        let ghost = with_uid("updateGhostUid", "ghost_uid", GUEST);

        let world = &mut harness.world;
        gallery::update_player_score(world, gallery, &visible).unwrap();
        gallery::update_player_score(world, gallery, &caught).unwrap();
        gallery::update_player_score(world, gallery, &ghost).unwrap();
        harness.settle();

        let held = round(&harness, gallery);
        assert_eq!(held.visible, [GUEST, OWNER]);
        assert_eq!(held.caught, [GUEST].into());
        assert_eq!(held.ghosts, [GUEST].into());
        let infos = harness.sent::<SceneGalleryInfoNotify>();
        let info = infos.last().unwrap().1.gallery_info.clone().unwrap();
        let Some(scene_gallery_info::Info::HideAndSeekInfo(shown)) = info.info else {
            panic!("a hide and seek gallery fills its info");
        };
        assert_eq!(shown.visible_uid_list, [2, 1]);
        assert_eq!(shown.caught_uid_list, [2]);
    }

    #[test]
    fn an_update_naming_no_gallery_player_or_a_repeat_is_refused() {
        let mut harness = Harness::new();
        let (play, gallery) = seeking(&mut harness);
        let mut visible = typed("updateVisibleUidList");
        visible
            .lists
            .insert("uid_list".into(), vec![1, STRANGER.0.into()]);
        let caught = with_uid("updateCaughtUid", "caught_uid", GUEST);
        let stranger = with_uid("updateGhostUid", "ghost_uid", STRANGER);
        let no_flag = typed("updateGalleryResult");

        let world = &mut harness.world;
        assert_eq!(
            gallery::update_player_score(world, gallery, &visible),
            Err(Retcode::FAIL)
        );
        gallery::update_player_score(world, gallery, &caught).unwrap();
        assert_eq!(
            gallery::update_player_score(world, gallery, &caught),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            gallery::update_player_score(world, gallery, &stranger),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            gallery::update_player_score(world, gallery, &no_flag),
            Err(Retcode::FAIL)
        );

        assert!(round(&harness, gallery).visible.is_empty());
        assert_eq!(round(&harness, gallery).hunter_won, None);
        assert_eq!(stage(&harness, play), HideAndSeekStage::Seek);
    }

    #[test]
    fn an_unknown_or_missing_update_type_is_refused() {
        let mut harness = Harness::new();
        let (_, gallery) = seeking(&mut harness);

        let world = &mut harness.world;
        let unknown = typed("updateScore");
        assert_eq!(
            gallery::update_player_score(world, gallery, &unknown),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            gallery::update_player_score(world, gallery, &ScoreUpdate::default()),
            Err(Retcode::FAIL)
        );
    }
}
