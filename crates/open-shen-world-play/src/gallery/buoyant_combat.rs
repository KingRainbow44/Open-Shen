//! Official `BuoyantCombatGallery`: kill scores from the row's `param`, scaled by the level.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    BuoyantCombatGallerySettleInfo, SceneGalleryBuoyantCombatInfo, SceneGalleryInfo,
    scene_gallery_info,
};
use open_shen_types::{MonsterId, Retcode, Uid};
use open_shen_world_combat::all_avatars_dead;
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::records::GroupRecords;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, SettleDetail, StopReason, mark_info, recipients, stop};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::BuoyantCombat,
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

/// Official `BuoyantCombaLevelParam`: one start level's monster revise level and score ratio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuoyantLevel {
    pub revise_level: u32,
    pub multiple: u32,
}

/// Official's level param when the gallery's level has none.
const NO_LEVEL: BuoyantLevel = BuoyantLevel {
    revise_level: 0,
    multiple: 1,
};

/// On the gallery entity.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct BuoyantCombat {
    normal: BTreeMap<MonsterId, u32>,
    special: BTreeMap<MonsterId, u32>,
    levels: Vec<BuoyantLevel>,
    /// Official `difficult_level_`, an index into `levels`, set before the start.
    pub level: u32,
    pub kill_monster_count: u32,
    pub kill_special_monster_count: u32,
    pub kill_target_count: u32,
    pub score: u32,
}

impl BuoyantCombat {
    /// `["7:15,9:15", "8:50", "44,64,84", "1,2,3"]`: normal and special scores, then the levels.
    pub fn from_param(param: &[String]) -> Option<Self> {
        let [normal, special, revise, multiples, ..] = param else {
            return None;
        };
        let revise = list(revise)?;
        let multiples = list(multiples)?;
        if revise.len() != multiples.len() {
            return None;
        }
        let level = |(&revise_level, &multiple)| BuoyantLevel {
            revise_level,
            multiple,
        };

        Some(Self {
            normal: scores(normal)?,
            special: scores(special)?,
            levels: revise.iter().zip(&multiples).map(level).collect(),
            ..Self::default()
        })
    }

    /// Official `getCurDifficultLevelParam`.
    pub fn level_param(&self) -> BuoyantLevel {
        let at = usize::try_from(self.level).ok();
        let param = at.and_then(|at| self.levels.get(at));

        param.copied().unwrap_or(NO_LEVEL)
    }

    /// Official `trySetDifficultLevel`: only a level the row lists.
    pub fn set_level(&mut self, level: u32) -> Result<(), Retcode> {
        let listed = usize::try_from(level).is_ok_and(|at| at < self.levels.len());
        if !listed {
            return Err(Retcode::FAIL);
        }

        self.level = level;
        Ok(())
    }

    /// Official `onKillMonster`: a monster in neither list scores nothing.
    pub fn kill(&mut self, monster: MonsterId) {
        let multiple = self.level_param().multiple;
        let score = if let Some(score) = self.normal.get(&monster) {
            self.kill_monster_count += 1;
            *score
        } else if let Some(score) = self.special.get(&monster) {
            self.kill_special_monster_count += 1;
            *score
        } else {
            return;
        };

        self.score = self.score.saturating_add(score.saturating_mul(multiple));
    }

    fn clear(&mut self) {
        self.kill_monster_count = 0;
        self.kill_special_monster_count = 0;
        self.kill_target_count = 0;
        self.score = 0;
    }
}

/// `"7:15,9:15"`; an empty list scores nothing, a malformed entry fails the row.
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

fn list(items: &str) -> Option<Vec<u32>> {
    let items = items.split(',').filter(|item| !item.trim().is_empty());
    items.map(|item| item.trim().parse().ok()).collect()
}

/// Official `startBuoyantCombatGallery`'s level, set on the prepared gallery before its start.
pub fn set_level(world: &mut World, gallery: Entity, level: u32) -> Result<(), Retcode> {
    let mut combat = world
        .get_mut::<BuoyantCombat>(gallery)
        .ok_or(Retcode::FAIL)?;
    combat.set_level(level)
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    let id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id;
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().galleries.get(id.0).ok_or(Retcode::FAIL)?;
    let combat = BuoyantCombat::from_param(&row.param).ok_or(Retcode::FAIL)?;
    world.entity_mut(gallery).insert(combat);

    Ok(())
}

/// Official also sets the control group's revise level; its monsters created after take it.
fn on_start(world: &mut World, gallery: Entity) {
    let Some(mut combat) = world.get_mut::<BuoyantCombat>(gallery) else {
        return;
    };
    combat.clear();
    let revise_level = combat.level_param().revise_level;
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };
    let (scene, control_group) = (held.scene, held.control_group);
    if control_group.0 == 0 {
        return;
    }

    let group = find_or_load_group(world, scene, control_group);
    let records = group.and_then(|group| world.get_mut::<GroupRecords>(group));
    if let Some(mut records) = records {
        records.revise_level = revise_level;
    }
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(combat) = world.get::<BuoyantCombat>(gallery) else {
        return;
    };
    let combat_info = SceneGalleryBuoyantCombatInfo {
        kill_monster_count: combat.kill_monster_count,
        kill_special_monster_count: combat.kill_special_monster_count,
        score: combat.score,
        ..SceneGalleryBuoyantCombatInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::BuoyantCombatInfo(combat_info));
}

/// Official `onStop` settles every stop, whatever its reason.
fn settle_detail(world: &World, gallery: Entity, _: StopReason) -> SettleDetail {
    let (Some(held), Some(combat)) = (
        world.get::<Gallery>(gallery),
        world.get::<BuoyantCombat>(gallery),
    ) else {
        return SettleDetail::None;
    };

    SettleDetail::BuoyantCombat(BuoyantCombatGallerySettleInfo {
        gallery_id: held.id.0,
        kill_monster_count: combat.kill_monster_count,
        kill_special_monster_count: combat.kill_special_monster_count,
        kill_target_count: combat.kill_target_count,
        final_score: combat.score,
        gallery_level: combat.level,
        gallery_multiple: combat.level_param().multiple,
        ..BuoyantCombatGallerySettleInfo::default()
    })
}

/// Table keys `uid` (a player of the gallery), `monster_id` and `target_id`.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let uid = u32::try_from(update.get("uid")).map_err(|_| Retcode::FAIL)?;
    if uid == 0 || !recipients(world, gallery).contains(&Uid(uid)) {
        return Err(Retcode::FAIL);
    }
    let monster_id = u32::try_from(update.get("monster_id")).unwrap_or_default();
    let target_id = u32::try_from(update.get("target_id")).unwrap_or_default();

    let mut combat = world
        .get_mut::<BuoyantCombat>(gallery)
        .ok_or(Retcode::FAIL)?;
    if monster_id != 0 {
        combat.kill(MonsterId(monster_id));
    }
    if target_id != 0 {
        combat.kill_target_count += 1;
    }
    mark_info(world, gallery);

    Ok(())
}

/// Official stops it with no reason once its player's whole team is down.
fn on_avatar_died(world: &mut World, gallery: Entity, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if all_avatars_dead(world, player) {
        stop(world, gallery, StopReason::None, false);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{find, prepare_for, start_for, update_player_score};
    use crate::testing::*;

    fn param(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_owned()).collect()
    }

    fn kill(harness: &mut Harness, gallery: Entity, key: &str, id: i64) -> Result<(), Retcode> {
        let update = ScoreUpdate {
            numbers: [("uid".to_owned(), 1), (key.to_owned(), id)]
                .into_iter()
                .collect(),
            ..ScoreUpdate::default()
        };
        update_player_score(&mut harness.world, gallery, &update)
    }

    #[test]
    fn a_row_needs_two_score_lists_and_level_lists_of_one_length() {
        let parsed = |entries: &[&str]| BuoyantCombat::from_param(&param(entries));

        assert!(parsed(&["7:55", "8:125", "44,64", "1,2"]).is_some());
        assert!(parsed(&["7:55", "8:125", "44,64,84", "1,2"]).is_none());
        assert!(parsed(&["7:x", "8:125", "44", "1"]).is_none());
        assert!(parsed(&["7:55", "8:125", "44"]).is_none());
    }

    #[test]
    fn kills_score_by_the_row_times_the_level_multiple() {
        let mut combat =
            BuoyantCombat::from_param(&param(&["7:55", "8:125", "44,64", "1,3"])).unwrap();

        assert_eq!(combat.set_level(2), Err(Retcode::FAIL));
        assert_eq!(combat.set_level(1), Ok(()));
        combat.kill(MonsterId(7));
        combat.kill(MonsterId(8));
        combat.kill(MonsterId(42));

        assert_eq!(combat.score, 3 * (55 + 125));
        assert_eq!(combat.kill_monster_count, 1);
        assert_eq!(combat.kill_special_monster_count, 1);
        let level = BuoyantLevel {
            revise_level: 64,
            multiple: 3,
        };
        assert_eq!(combat.level_param(), level);
    }

    #[test]
    fn a_levelled_run_fills_its_info_and_settles_its_score_on_any_stop() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = prepare_for(&mut harness.world, scene, BUOYANT_COMBAT, vec![OWNER]);
        let gallery = gallery.unwrap();
        set_level(&mut harness.world, gallery, 2).unwrap();
        start_for(&mut harness.world, scene, BUOYANT_COMBAT, vec![OWNER]).unwrap();
        harness.settle();
        harness.drain();

        kill(&mut harness, gallery, "monster_id", 7).unwrap();
        kill(&mut harness, gallery, "target_id", 70_360_001).unwrap();
        harness.settle();
        let infos = harness.sent::<SceneGalleryInfoNotify>();
        harness.wipe_team(OWNER);

        let info = infos.last().unwrap().1.gallery_info.clone().unwrap().info;
        let Some(scene_gallery_info::Info::BuoyantCombatInfo(info)) = info else {
            panic!("{info:?}");
        };
        assert_eq!((info.score, info.kill_monster_count), (3 * 55, 1));
        assert!(find(&harness.world, scene, BUOYANT_COMBAT).is_none());
        let settled = harness.events::<GallerySettled>();
        assert_eq!(settled[0].result.reason, StopReason::None);
        assert_eq!(settled[0].result.score, 3 * 55);
        let SettleDetail::BuoyantCombat(detail) = &settled[0].result.detail else {
            panic!("{:?}", settled[0].result.detail);
        };
        assert_eq!((detail.gallery_level, detail.gallery_multiple), (2, 3));
        assert_eq!(
            (detail.kill_target_count, detail.gallery_id),
            (1, BUOYANT_COMBAT.0)
        );
    }

    #[test]
    fn a_start_sets_the_control_groups_revise_level_to_its_levels() {
        let mut harness = Harness::new();
        let group = harness.load_control_group();
        let scene = harness.scene();
        let gallery = prepare_for(&mut harness.world, scene, BUOYANT_COMBAT, vec![OWNER]);
        set_level(&mut harness.world, gallery.unwrap(), 1).unwrap();

        start_for(&mut harness.world, scene, BUOYANT_COMBAT, vec![OWNER]).unwrap();

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 64);
    }

    #[test]
    fn a_level_the_row_lacks_is_refused_and_a_score_for_a_stranger_too() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = prepare_for(&mut harness.world, scene, BUOYANT_COMBAT, vec![OWNER]);
        let gallery = gallery.unwrap();

        let refused = set_level(&mut harness.world, gallery, 3);
        start_for(&mut harness.world, scene, BUOYANT_COMBAT, vec![OWNER]).unwrap();
        let update = ScoreUpdate {
            numbers: [("uid".to_owned(), 99)].into_iter().collect(),
            ..ScoreUpdate::default()
        };
        let stranger = update_player_score(&mut harness.world, gallery, &update);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert_eq!(stranger, Err(Retcode::FAIL));
    }
}
