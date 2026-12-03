//! Official `LuminanceStoneChallengeGallery`: kill and mud scores from the row's `param`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GalleryStopReason, LuminanceStoneChallengeGallerySettleInfo, SceneGalleryInfo,
    SceneGalleryLuminanceStoneChallengeInfo, scene_gallery_info,
};
use open_shen_types::{MonsterId, Retcode, Uid};
use open_shen_world_combat::all_avatars_dead;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, SettleDetail, StopReason, mark_info, recipients, stop};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::LuminanceStoneChallenge,
    init,
    can_start: None,
    on_start: Some(on_start),
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: Some(settle_detail),
    update_score: Some(update_score),
    on_avatar_died: Some(on_avatar_died),
};

/// On the gallery entity.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct LuminanceStone {
    normal: BTreeMap<MonsterId, u32>,
    special: BTreeMap<MonsterId, u32>,
    mud_score: u32,
    pub score: u32,
    pub kill_monster_count: u32,
    pub kill_special_monster_count: u32,
    pub clean_mud_count: u32,
}

impl LuminanceStone {
    /// `["7:100,9:100", "8:500", "300", ...]`: normal and special monster scores, then mud.
    pub fn from_param(param: &[String]) -> Option<Self> {
        let [normal, special, mud, ..] = param else {
            return None;
        };

        Some(Self {
            normal: scores(normal)?,
            special: scores(special)?,
            mud_score: mud.trim().parse().ok()?,
            ..Self::default()
        })
    }

    /// A monster in neither list scores nothing.
    pub fn kill(&mut self, monster: MonsterId) {
        if let Some(score) = self.normal.get(&monster) {
            self.kill_monster_count += 1;
            self.score = self.score.saturating_add(*score);
        } else if let Some(score) = self.special.get(&monster) {
            self.kill_special_monster_count += 1;
            self.score = self.score.saturating_add(*score);
        }
    }

    /// One cleaning of `count` mud spots.
    pub fn clean_mud(&mut self, count: u32) {
        self.clean_mud_count += 1;
        let gained = self.mud_score.saturating_mul(count);
        self.score = self.score.saturating_add(gained);
    }

    fn reset(&mut self) {
        self.score = 0;
        self.kill_monster_count = 0;
        self.kill_special_monster_count = 0;
        self.clean_mud_count = 0;
    }
}

/// `"7:100,9:100"`; an empty list scores nothing, a malformed entry fails the row.
fn scores(list: &str) -> Option<BTreeMap<MonsterId, u32>> {
    let mut scores = BTreeMap::new();
    for entry in list.split(',').filter(|entry| !entry.trim().is_empty()) {
        let (monster, score) = entry.split_once(':')?;
        scores.insert(
            MonsterId(monster.trim().parse().ok()?),
            score.trim().parse().ok()?,
        );
    }

    Some(scores)
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    let id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id;
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().galleries.get(id.0).ok_or(Retcode::FAIL)?;
    let stone = LuminanceStone::from_param(&row.param).ok_or(Retcode::FAIL)?;
    world.entity_mut(gallery).insert(stone);

    Ok(())
}

fn on_start(world: &mut World, gallery: Entity) {
    if let Some(mut stone) = world.get_mut::<LuminanceStone>(gallery) {
        stone.reset();
    }
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(stone) = world.get::<LuminanceStone>(gallery) else {
        return;
    };
    let stone_info = SceneGalleryLuminanceStoneChallengeInfo {
        clean_mud_count: stone.clean_mud_count,
        score: stone.score,
        kill_monster_count: stone.kill_monster_count,
        kill_special_monster_count: stone.kill_special_monster_count,
        ..SceneGalleryLuminanceStoneChallengeInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::LuminanceStoneChallengeInfo(
        stone_info,
    ));
}

/// Official settles a time up or a client quit only; a death or a Lua stop gets nothing.
fn settle_detail(world: &World, gallery: Entity, reason: StopReason) -> SettleDetail {
    if !matches!(reason, StopReason::TimeUp | StopReason::ClientInterrupt) {
        return SettleDetail::None;
    }
    let (Some(held), Some(stone)) = (
        world.get::<Gallery>(gallery),
        world.get::<LuminanceStone>(gallery),
    ) else {
        return SettleDetail::None;
    };

    SettleDetail::LuminanceStone(LuminanceStoneChallengeGallerySettleInfo {
        kill_monster_count: stone.kill_monster_count,
        final_score: stone.score,
        kill_special_monster_count: stone.kill_special_monster_count,
        reason: GalleryStopReason(reason.code() as i32),
        clean_mud_count: stone.clean_mud_count,
        gallery_id: held.id.0,
        ..LuminanceStoneChallengeGallerySettleInfo::default()
    })
}

/// Table keys `uid` (a player of the gallery), `monster_id` and `clean_mud_num`.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let uid = u32::try_from(update.get("uid")).map_err(|_| Retcode::FAIL)?;
    if uid == 0 || !recipients(world, gallery).contains(&Uid(uid)) {
        return Err(Retcode::FAIL);
    }
    let monster_id = u32::try_from(update.get("monster_id")).unwrap_or_default();
    let mud = u32::try_from(update.get("clean_mud_num")).unwrap_or_default();

    let mut stone = world
        .get_mut::<LuminanceStone>(gallery)
        .ok_or(Retcode::FAIL)?;
    if monster_id != 0 {
        stone.kill(MonsterId(monster_id));
    }
    if mud != 0 {
        stone.clean_mud(mud);
    }
    mark_info(world, gallery);

    Ok(())
}

fn on_avatar_died(world: &mut World, gallery: Entity, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if all_avatars_dead(world, player) {
        stop(world, gallery, StopReason::AvatarDie, false);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{find, start, update_player_score};
    use crate::testing::*;

    fn param(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_owned()).collect()
    }

    #[test]
    fn a_row_needs_three_params_to_init() {
        assert!(LuminanceStone::from_param(&param(&["7:100", "8:500"])).is_none());
        assert!(LuminanceStone::from_param(&param(&["7:x", "8:500", "300"])).is_none());
        assert!(LuminanceStone::from_param(&param(&["7:100", "8:500", "300", ""])).is_some());
    }

    #[test]
    fn kills_and_mud_score_by_the_row() {
        let mut stone =
            LuminanceStone::from_param(&param(&["7:100,9:100", "8:500", "300"])).unwrap();

        stone.kill(MonsterId(7));
        stone.kill(MonsterId(8));
        stone.kill(MonsterId(42));
        stone.clean_mud(2);

        assert_eq!(stone.score, 100 + 500 + 600);
        assert_eq!(stone.kill_monster_count, 1);
        assert_eq!(stone.kill_special_monster_count, 1);
        assert_eq!(stone.clean_mud_count, 1);
    }

    #[test]
    fn a_score_update_fills_the_info_and_a_time_up_settles_it() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, LUMINANCE).unwrap();
        harness.settle();
        harness.drain();
        let update = ScoreUpdate {
            numbers: [("uid".to_owned(), 1), ("monster_id".to_owned(), 8)]
                .into_iter()
                .collect(),
            ..ScoreUpdate::default()
        };

        update_player_score(&mut harness.world, gallery, &update).unwrap();
        harness.settle();

        let infos = harness.sent::<SceneGalleryInfoNotify>();
        let info = infos[0].1.gallery_info.clone().unwrap().info;
        let Some(scene_gallery_info::Info::LuminanceStoneChallengeInfo(info)) = info else {
            panic!("{info:?}");
        };
        assert_eq!((info.score, info.kill_special_monster_count), (500, 1));

        harness.advance(std::time::Duration::from_secs(150));

        assert!(find(&harness.world, scene, LUMINANCE).is_none());
        let settled = harness.events::<GallerySettled>();
        assert_eq!(settled[0].result.score, 500);
        let SettleDetail::LuminanceStone(detail) = &settled[0].result.detail else {
            panic!("{:?}", settled[0].result.detail);
        };
        assert_eq!(detail.reason.0, StopReason::TimeUp.code() as i32);
    }

    #[test]
    fn a_team_wipe_stops_it_as_avatar_die_without_the_interrupt_flag() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        start(&mut harness.world, scene, LUMINANCE).unwrap();
        harness.settle();
        harness.sequence();

        harness.wipe_team(OWNER);

        assert!(find(&harness.world, scene, LUMINANCE).is_none());
        assert_eq!(harness.sequence(), ["9 71 19001 0"]);
        let settled = harness.events::<GallerySettled>();
        assert_eq!(settled[0].result.reason, StopReason::AvatarDie);
    }

    #[test]
    fn a_team_wipe_during_the_prepare_stops_it_too() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        start(&mut harness.world, scene, PREPARED_LUMINANCE).unwrap();
        harness.settle();

        harness.wipe_team(OWNER);

        assert!(find(&harness.world, scene, PREPARED_LUMINANCE).is_none());
    }

    #[test]
    fn a_score_for_a_player_outside_the_gallery_is_refused() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, LUMINANCE).unwrap();
        let update = ScoreUpdate {
            numbers: [("uid".to_owned(), 99)].into_iter().collect(),
            ..ScoreUpdate::default()
        };

        let refused = update_player_score(&mut harness.world, gallery, &update);

        assert_eq!(refused, Err(Retcode::FAIL));
    }
}
