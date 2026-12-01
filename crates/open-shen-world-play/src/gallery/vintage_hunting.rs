//! Official `VintageHuntingGallery`: one Vintage hunting stage's counts, settled for 062.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    SceneGalleryInfo, SceneGalleryVintageHuntingInfo, VintageHuntingFirstStageInfo,
    VintageHuntingSecondStageInfo, VintageHuntingThirdStageInfo, scene_gallery_info,
    scene_gallery_vintage_hunting_info,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{MonsterId, Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, SettleDetail, StopReason, mark_info, scene_s, stop};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::VintageHunting,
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

/// Official `VintageHuntingFirstStageInfo`: boars by kind and their score.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirstStage {
    pub score: u32,
    pub timid_cnt: u32,
    pub brutal_cnt: u32,
    pub elite_cnt: u32,
}

/// Official `VintageHuntingSecondStageInfo`: captures by monster id, typed by the monster table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondStage {
    pub capture_animal_num: u32,
    pub capture_no_battle_num: u32,
    pub animal_count_map: BTreeMap<u32, u32>,
    pub no_battle_count_map: BTreeMap<u32, u32>,
    pub capture_types: BTreeSet<u32>,
    pub left_num: u32,
    pub total_num: u32,
}

/// Official `VintageHuntingThirdStageInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThirdStage {
    pub boss_weak_times: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HuntingStage {
    First(FirstStage),
    Second(SecondStage),
    Third(ThirdStage),
}

/// On the gallery entity, from `init` on.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct VintageHunting {
    pub stage_id: u32,
    pub stage: HuntingStage,
    /// Official `end_time_`, kept here as `stop` drops the stage before the settle reads it.
    end_s: u32,
}

/// Official `GalleryVintageHuntingStage*SettleEvent`'s counts, for the owner's activity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HuntingSettle {
    First(FirstStage),
    Second {
        capture_animal_num: u32,
        total_num: u32,
        animal_count_map: BTreeMap<u32, u32>,
        capture_no_battle_num: u32,
        capture_type_num: u32,
    },
    Third {
        left_time_s: u32,
        boss_weak_times: u32,
        is_success: bool,
    },
}

/// The stage whose row names this gallery; official stages past 3 are unsupported.
fn stage_of(data: &ResourcePack, gallery_id: u32) -> Option<(u32, HuntingStage)> {
    let mut rows = data.activity().vintage_hunts.iter();
    let stage_id = rows.find(|row| row.gallery_id == gallery_id)?.id;
    let stage = match stage_id {
        1 => HuntingStage::First(FirstStage::default()),
        2 => HuntingStage::Second(SecondStage::default()),
        3 => HuntingStage::Third(ThirdStage::default()),
        _ => return None,
    };

    Some((stage_id, stage))
}

/// Official `getTypeIdByMonsterId`: the row listing the monster, 0 for none.
fn type_of(data: &ResourcePack, monster_id: u32) -> u32 {
    let mut rows = data.activity().vintage_hunting_monsters.iter();
    let row = rows.find(|row| row.monster_id_list.contains(&MonsterId(monster_id)));
    row.map_or(0, |row| row.id)
}

/// Official `getTimidScore`, `getBrutalScore` and `getEliteScore`, read off stage 1's row.
fn boar_scores(data: &ResourcePack) -> [u32; 3] {
    let row = data.activity().vintage_hunts.get(1);
    let list = row
        .map(|row| row.boar_score_list.as_slice())
        .unwrap_or_default();
    let score = |index: usize| list.get(index).copied().unwrap_or(0);
    [score(0), score(1), score(2)]
}

/// A key the script sent as a whole number that fits, official `getTableValue<uint32_t>`.
fn count(update: &ScoreUpdate, key: &str) -> Option<u32> {
    update
        .numbers
        .get(key)
        .and_then(|value| u32::try_from(*value).ok())
}

/// Official `onStart` without a stage refuses here: official starts, then stops `INIT_FAILED`.
fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    let id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id;
    let data = world.resource::<GameData>().0.clone();
    let (stage_id, stage) = stage_of(&data, id.0).ok_or(Retcode::FAIL)?;
    let hunting = VintageHunting {
        stage_id,
        stage,
        end_s: 0,
    };
    world.entity_mut(gallery).insert(hunting);
    Ok(())
}

fn on_start(world: &mut World, gallery: Entity) {
    let end_s = world
        .get::<Gallery>(gallery)
        .map_or(0, |held| held.stage.end_s());
    if let Some(mut hunting) = world.get_mut::<VintageHunting>(gallery) {
        hunting.end_s = end_s;
    }
}

/// Official `updatePlayerScore`: the stage's keys, then the info, then a set `is_finish` stops it.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut hunting = world
        .get_mut::<VintageHunting>(gallery)
        .ok_or(Retcode::FAIL)?;
    match &mut hunting.stage {
        HuntingStage::First(first) => score_boars(first, boar_scores(&data), update),
        HuntingStage::Second(second) => count_capture(second, &data, update),
        HuntingStage::Third(third) => {
            let weak = count(update, "go_weak").unwrap_or(0);
            third.boss_weak_times = third.boss_weak_times.saturating_add(weak);
        }
    }

    mark_info(world, gallery);
    if count(update, "is_finish").is_some_and(|finish| finish != 0) {
        stop(world, gallery, StopReason::Finished, false);
    }
    Ok(())
}

fn score_boars(first: &mut FirstStage, [timid, brutal, elite]: [u32; 3], update: &ScoreUpdate) {
    let kinds = [
        ("add_timid_cnt", timid, &mut first.timid_cnt),
        ("add_brutal_cnt", brutal, &mut first.brutal_cnt),
        ("add_elite_cnt", elite, &mut first.elite_cnt),
    ];
    for (key, each, counted) in kinds {
        let added = count(update, key).unwrap_or(0);
        if added == 0 {
            continue;
        }
        first.score = first.score.saturating_add(added.saturating_mul(each));
        *counted = counted.saturating_add(added);
    }
}

/// A capture's `monster_id`, its `sneak_count` without a fight, then the counts the script keeps.
fn count_capture(second: &mut SecondStage, data: &ResourcePack, update: &ScoreUpdate) {
    let monster_id = count(update, "monster_id").unwrap_or(0);
    if monster_id != 0 {
        let captured = second.animal_count_map.entry(monster_id).or_insert(0);
        if *captured == 0 {
            let kind = type_of(data, monster_id);
            if kind != 0 {
                second.capture_types.insert(kind);
            }
        }
        *captured += 1;
        second.capture_animal_num += 1;

        if let Some(sneak) = count(update, "sneak_count") {
            second.capture_no_battle_num += sneak;
            *second.no_battle_count_map.entry(monster_id).or_insert(0) += sneak;
        }
    }
    if let Some(left_num) = count(update, "left_num") {
        second.left_num = left_num;
    }
    if let Some(total_num) = count(update, "total_num") {
        second.total_num = total_num;
    }
}

/// Official stops for any gallery player, whose only player is its owner.
fn on_avatar_died(world: &mut World, gallery: Entity, _: Uid) {
    stop(world, gallery, StopReason::AvatarDie, false);
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(hunting) = world.get::<VintageHunting>(gallery) else {
        return;
    };
    let stage = match &hunting.stage {
        HuntingStage::First(first) => {
            let first = VintageHuntingFirstStageInfo {
                score: first.score,
                timid_cnt: first.timid_cnt,
                brutal_cnt: first.brutal_cnt,
                elite_cnt: first.elite_cnt,
                ..VintageHuntingFirstStageInfo::default()
            };
            scene_gallery_vintage_hunting_info::Info::FirstStageInfo(first)
        }
        HuntingStage::Second(second) => {
            let second = VintageHuntingSecondStageInfo {
                capture_animal_num: second.capture_animal_num,
                left_num: second.left_num,
                total_num: second.total_num,
                ..VintageHuntingSecondStageInfo::default()
            };
            scene_gallery_vintage_hunting_info::Info::SecondStageInfo(second)
        }
        HuntingStage::Third(_) => {
            let third = VintageHuntingThirdStageInfo::default();
            scene_gallery_vintage_hunting_info::Info::ThirdStageInfo(third)
        }
    };
    let hunting_info = SceneGalleryVintageHuntingInfo {
        stage_id: hunting.stage_id,
        info: Some(stage),
        ..SceneGalleryVintageHuntingInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::VintageHuntingInfo(hunting_info));
}

/// Official `onStop`'s settle events; a third stage succeeds only `FINISHED`.
fn settle_detail(world: &World, gallery: Entity, reason: StopReason) -> SettleDetail {
    let (Some(held), Some(hunting)) = (
        world.get::<Gallery>(gallery),
        world.get::<VintageHunting>(gallery),
    ) else {
        return SettleDetail::None;
    };
    let settle = match &hunting.stage {
        HuntingStage::First(first) => HuntingSettle::First(first.clone()),
        HuntingStage::Second(second) => HuntingSettle::Second {
            capture_animal_num: second.capture_animal_num,
            total_num: second.total_num,
            animal_count_map: second.animal_count_map.clone(),
            capture_no_battle_num: second.capture_no_battle_num,
            capture_type_num: u32::try_from(second.capture_types.len()).unwrap_or(u32::MAX),
        },
        HuntingStage::Third(third) => HuntingSettle::Third {
            left_time_s: hunting.end_s.saturating_sub(scene_s(world, held.scene)),
            boss_weak_times: third.boss_weak_times,
            is_success: reason == StopReason::Finished,
        },
    };

    SettleDetail::VintageHunting {
        stage_id: hunting.stage_id,
        settle,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{GalleryId, find, start, update_player_score};
    use crate::testing::*;

    fn update(entries: &[(&str, i64)]) -> ScoreUpdate {
        let numbers = entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), *value));
        ScoreUpdate {
            numbers: numbers.collect(),
            uid: Some(OWNER),
            ..ScoreUpdate::default()
        }
    }

    fn started(id: GalleryId) -> (Harness, Entity) {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, id).unwrap();
        harness.settle();
        harness.drain();
        (harness, gallery)
    }

    fn stage(harness: &Harness, gallery: Entity) -> HuntingStage {
        harness
            .world
            .get::<VintageHunting>(gallery)
            .unwrap()
            .stage
            .clone()
    }

    fn last_info(harness: &mut Harness) -> SceneGalleryVintageHuntingInfo {
        let infos = harness.sent::<SceneGalleryInfoNotify>();
        let info = infos.last().unwrap().1.gallery_info.clone().unwrap();
        let Some(scene_gallery_info::Info::VintageHuntingInfo(hunting)) = info.info else {
            panic!("{info:?}");
        };
        hunting
    }

    fn settled(harness: &Harness) -> (StopReason, SettleDetail) {
        let settled = harness.events::<GallerySettled>();
        let [one] = settled.as_slice() else {
            panic!("one settle expected, got {settled:?}");
        };
        (one.result.reason, one.result.detail.clone())
    }

    #[test]
    fn the_first_stage_scores_each_boar_kind() {
        let (mut harness, gallery) = started(HUNT_FIRST);

        let counts = [("add_timid_cnt", 2), ("add_elite_cnt", 1)];
        update_player_score(&mut harness.world, gallery, &update(&counts)).unwrap();
        update_player_score(
            &mut harness.world,
            gallery,
            &update(&[("add_brutal_cnt", 3)]),
        )
        .unwrap();
        harness.settle();

        let expected = FirstStage {
            score: 2 * 50 + 300 + 3 * 100,
            timid_cnt: 2,
            brutal_cnt: 3,
            elite_cnt: 1,
        };
        assert_eq!(stage(&harness, gallery), HuntingStage::First(expected));
        let info = last_info(&mut harness);
        assert_eq!(info.stage_id, 1);
        let Some(scene_gallery_vintage_hunting_info::Info::FirstStageInfo(first)) = info.info
        else {
            panic!("{info:?}");
        };
        assert_eq!((first.score, first.brutal_cnt), (700, 3));
    }

    #[test]
    fn the_second_stage_counts_captures_types_and_sneaks() {
        let (mut harness, gallery) = started(HUNT_SECOND);
        let capture = |monster_id, sneak: Option<i64>| {
            let mut entries = vec![("monster_id", monster_id)];
            entries.extend(sneak.map(|sneak| ("sneak_count", sneak)));
            update(&entries)
        };

        for scored in [
            capture(i64::from(FOX), Some(1)),
            capture(i64::from(FOX), None),
            capture(i64::from(FOX_KIT), Some(2)),
            capture(i64::from(UNTYPED_MONSTER), None),
            update(&[("left_num", 4), ("total_num", 9)]),
        ] {
            update_player_score(&mut harness.world, gallery, &scored).unwrap();
        }
        harness.settle();

        let HuntingStage::Second(second) = stage(&harness, gallery) else {
            panic!("not the second stage");
        };
        assert_eq!(second.capture_animal_num, 4);
        let counts = BTreeMap::from([(FOX, 2), (FOX_KIT, 1), (UNTYPED_MONSTER, 1)]);
        assert_eq!(second.animal_count_map, counts);
        assert_eq!(second.capture_no_battle_num, 3);
        assert_eq!(
            second.no_battle_count_map,
            BTreeMap::from([(FOX, 1), (FOX_KIT, 2)])
        );
        assert_eq!(second.capture_types, BTreeSet::from([FOX_TYPE]));
        assert_eq!((second.left_num, second.total_num), (4, 9));
        let Some(scene_gallery_vintage_hunting_info::Info::SecondStageInfo(shown)) =
            last_info(&mut harness).info
        else {
            panic!("no second stage info");
        };
        assert_eq!(
            (shown.capture_animal_num, shown.left_num, shown.total_num),
            (4, 4, 9)
        );
        stop(&mut harness.world, gallery, StopReason::TimeUp, false);
        harness.settle();
        let settle = HuntingSettle::Second {
            capture_animal_num: 4,
            total_num: 9,
            animal_count_map: counts,
            capture_no_battle_num: 3,
            capture_type_num: 1,
        };
        let detail = SettleDetail::VintageHunting {
            stage_id: 2,
            settle,
        };
        assert_eq!(settled(&harness), (StopReason::TimeUp, detail));
    }

    #[test]
    fn the_third_stage_adds_weak_times() {
        let (mut harness, gallery) = started(HUNT_THIRD);

        update_player_score(&mut harness.world, gallery, &update(&[("go_weak", 2)])).unwrap();
        update_player_score(&mut harness.world, gallery, &update(&[("go_weak", 1)])).unwrap();

        let expected = ThirdStage { boss_weak_times: 3 };
        assert_eq!(stage(&harness, gallery), HuntingStage::Third(expected));
    }

    #[test]
    fn is_finish_stops_the_gallery_finished_with_its_settle() {
        let (mut harness, gallery) = started(HUNT_THIRD);
        let scene = harness.scene();
        update_player_score(&mut harness.world, gallery, &update(&[("go_weak", 2)])).unwrap();
        harness.advance(std::time::Duration::from_secs(100));

        update_player_score(&mut harness.world, gallery, &update(&[("is_finish", 1)])).unwrap();
        harness.settle();

        assert!(find(&harness.world, scene, HUNT_THIRD).is_none());
        let expected = SettleDetail::VintageHunting {
            stage_id: 3,
            settle: HuntingSettle::Third {
                left_time_s: 200,
                boss_weak_times: 2,
                is_success: true,
            },
        };
        assert_eq!(settled(&harness), (StopReason::Finished, expected));
    }

    #[test]
    fn an_avatar_death_stops_it_and_settles_the_counts() {
        let (mut harness, gallery) = started(HUNT_FIRST);
        update_player_score(
            &mut harness.world,
            gallery,
            &update(&[("add_timid_cnt", 1)]),
        )
        .unwrap();

        harness.wipe_team(OWNER);

        let expected = FirstStage {
            score: 50,
            timid_cnt: 1,
            ..FirstStage::default()
        };
        let detail = SettleDetail::VintageHunting {
            stage_id: 1,
            settle: HuntingSettle::First(expected),
        };
        assert_eq!(settled(&harness), (StopReason::AvatarDie, detail));
    }

    #[test]
    fn a_hunting_gallery_without_a_stage_row_does_not_start() {
        let mut harness = Harness::new();
        let scene = harness.scene();

        let refused = start(&mut harness.world, scene, HUNT_NO_STAGE);

        assert!(refused.is_err());
        assert!(find(&harness.world, scene, HUNT_NO_STAGE).is_none());
    }
}
