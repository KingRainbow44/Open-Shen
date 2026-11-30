//! Contents on the player: level, nickname, skills, team wipe, unlocked points and areas.

use std::collections::BTreeSet;

use open_shen_player_core::basic::props;
use open_shen_player_core::scene_progress::{is_area_unlocked, is_point_unlocked, scene_points};
use open_shen_resources::{
    QuestContent, ResourcePack, ScenePointKind, TransPointType, WorldAreaType,
};
use open_shen_types::{PointId, SceneId};
use tracing::warn;

use super::{ContentCx, ContentEvent, MAIN_WORLD_SCENE, Step, city_of_area, first_is};
use crate::reads::WorldReads;
use crate::tables;
use crate::trigger::QuestTrigger;

/// The counter is the level itself, so `count` is the level asked for.
pub(super) fn player_level_up(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::LevelUp { level } = *event else {
        return None;
    };
    first_is(content, 0).then_some(Step::Set(level))
}

pub(super) fn player_level_up_now(cx: &ContentCx, _: &QuestContent) -> Option<u32> {
    Some(props::level(cx.world, cx.player))
}

pub(super) fn nick_name(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    (*event == ContentEvent::Nickname && first_is(content, 0)).then_some(Step::Add(1))
}

pub(super) fn skill(_: &ContentCx, content: &QuestContent, event: &ContentEvent) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::Skill { skill_id }) = *event else {
        return None;
    };
    first_is(content, skill_id.0).then_some(Step::Add(1))
}

pub(super) fn team_dead(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let team_dead = *event == ContentEvent::World(QuestTrigger::TeamDead);
    (team_dead && first_is(content, 0)).then_some(Step::Add(1))
}

/// Assumed: `[2, 0]`, the rename kind.
pub(super) fn misc_rename_complete(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::MiscRenamed { kind }) = *event else {
        return None;
    };
    first_is(content, kind).then_some(Step::Set(1))
}

/// Assumed: `[1103, 1]`, a `ShopGoodsExcelConfigData` shop type sold out.
pub(super) fn shop_sell_out(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::ShopSoldOut { shop_type }) = *event else {
        return None;
    };
    let [shop, sold_out, ..] = content.params[..] else {
        return None;
    };
    (shop == i64::from(shop_type) && sold_out == 1).then_some(Step::Set(1))
}

/// Assumed: `[81230, 1]`, the achievement finished (1) or not (0).
pub(super) fn achievement_isachieved(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (id, want, status) = achievement_moved(content, event)?;
    let achieved = matches!(status, FINISHED | REWARD_TAKEN);
    (id && achieved == (want == 1)).then_some(Step::Set(1))
}

/// Assumed: `[81233, 1]`, the achievement at that wire `Achievement.Status` code.
pub(super) fn achievement_state_equal(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let (id, want, status) = achievement_moved(content, event)?;
    (id && want == i64::from(status)).then_some(Step::Set(1))
}

pub(super) fn shop_sell_out_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let [shop, sold_out, ..] = content.params[..] else {
        return None;
    };
    let shop_type = u32::try_from(shop).ok()?;
    let sold = (WorldReads::of(cx.world).shop_sold_out)(cx.world, cx.player, shop_type)?;
    Some(u32::from(sold && sold_out == 1))
}

pub(super) fn achievement_isachieved_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (want, status) = achievement_now(cx, content)?;
    let achieved = matches!(status, FINISHED | REWARD_TAKEN);
    Some(u32::from(achieved == (want == 1)))
}

pub(super) fn achievement_state_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (want, status) = achievement_now(cx, content)?;
    Some(u32::from(want == i64::from(status)))
}

/// `params[1]`, then the status `params[0]`'s achievement holds now.
fn achievement_now(cx: &ContentCx, content: &QuestContent) -> Option<(i64, u32)> {
    let [id, want, ..] = content.params[..] else {
        return None;
    };
    let id = u32::try_from(id).ok()?;
    let status = (WorldReads::of(cx.world).achievement_status)(cx.world, cx.player, id)?;
    Some((want, status))
}

/// Wire `Achievement.Status` codes.
const FINISHED: u32 = 2;
const REWARD_TAKEN: u32 = 3;

/// Whether the moved achievement is `params[0]`, then `params[1]` and the status it moved to.
fn achievement_moved(content: &QuestContent, event: &ContentEvent) -> Option<(bool, i64, u32)> {
    let ContentEvent::World(QuestTrigger::AchievementStatus {
        achievement_id,
        status,
    }) = *event
    else {
        return None;
    };
    let [id, want, ..] = content.params[..] else {
        return None;
    };
    Some((id == i64::from(achievement_id), want, status))
}

/// `params[0]` a scene, `params[1]` a point or area of it.
fn scene_and(content: &QuestContent) -> Option<(SceneId, u32)> {
    let [scene, id, ..] = content.params[..] else {
        return None;
    };
    Some((SceneId(u32::try_from(scene).ok()?), u32::try_from(id).ok()?))
}

pub(super) fn unlock_trans_point(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::PointUnlocked { scene_id, point_id } = *event else {
        return None;
    };
    (scene_and(content)? == (scene_id, point_id.0)).then_some(Step::Add(1))
}

pub(super) fn unlock_trans_point_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (scene, point) = scene_and(content)?;
    is_point_unlocked(cx.world, cx.player, scene, PointId(point)).then_some(1)
}

/// Assumed: `[3, 0]` and `"2021,2022"`, set to how many listed points of the scene are unlocked.
pub(super) fn unlock_any_trans_point(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::PointUnlocked { scene_id, point_id } = *event else {
        return None;
    };
    let (scene, points) = listed_points(content)?;
    let listed = scene == scene_id && points.contains(&point_id);
    listed.then(|| Step::Set(unlocked_of(cx, scene, &points)))
}

pub(super) fn unlock_any_trans_point_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (scene, points) = listed_points(content)?;
    Some(unlocked_of(cx, scene, &points))
}

/// `params[0]` a scene, `param_str` a `,` list of its points.
fn listed_points(content: &QuestContent) -> Option<(SceneId, Vec<PointId>)> {
    let scene = SceneId(u32::try_from(*content.params.first()?).ok()?);
    let mut points = Vec::new();
    for point in content.param_str.split(',') {
        points.push(PointId(point.trim().parse().ok()?));
    }

    Some((scene, points))
}

fn unlocked_of(cx: &ContentCx, scene: SceneId, points: &[PointId]) -> u32 {
    let unlocked = points
        .iter()
        .filter(|&&point| is_point_unlocked(cx.world, cx.player, scene, point))
        .count();
    u32::try_from(unlocked).unwrap_or(u32::MAX)
}

/// Official `isParamMatch`: scene 3, `params[0]` the point type code, `params[1]` a city (0 any).
pub(super) fn unlock_trans_point_with_type(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::PointUnlocked { scene_id, point_id } = *event else {
        return None;
    };
    if scene_id != MAIN_WORLD_SCENE {
        return None;
    }
    let [code, city, ..] = content.params[..] else {
        return None;
    };
    let data = tables(cx.world);
    let (point_code, point_city) = plain_trans_point(&data, scene_id, point_id)?;
    let in_city = city == 0 || point_city.map(i64::from) == Some(city);

    (in_city && i64::from(point_code) == code).then_some(Step::Add(1))
}

/// Official `refreshProgress`: the saved unlocks of that type over the city's scenes.
pub(super) fn unlock_trans_point_with_type_now(
    cx: &ContentCx,
    content: &QuestContent,
) -> Option<u32> {
    let [code, city] = content.params[..] else {
        return None;
    };
    let (code, city) = (u32::try_from(code).ok()?, u32::try_from(city).ok()?);
    let data = tables(cx.world);
    let Some(scenes) = city_scenes(&data, city) else {
        warn!("quest {}: invalid city_id {city}", cx.quest);
        return None;
    };

    let mut count = 0;
    for scene in scenes {
        let Some(recorded) = scene_points(cx.world, cx.player, scene) else {
            continue;
        };
        for &point in &recorded.points {
            let found = plain_trans_point(&data, scene, point);
            count += u32::from(found == Some((code, Some(city))));
        }
    }

    Some(count)
}

/// A plain `SceneTransPoint`'s 3.4 `ScenePointType` code and its area's city.
fn plain_trans_point(
    data: &ResourcePack,
    scene: SceneId,
    point: PointId,
) -> Option<(u32, Option<u32>)> {
    let found = data.scene().points.get(&scene)?.get(point)?;
    if found.kind != ScenePointKind::SceneTransPoint {
        return None;
    }
    let code = match found.trans_type {
        TransPointType::Normal => 0,
        TransPointType::Tower => 1,
        TransPointType::Portal => 2,
        TransPointType::Other => 3,
    };
    Some((code, city_of_area(data, found.area_id)))
}

/// Official `city_to_scene_ids_map`: the scenes of the city's level 1 areas.
fn city_scenes(data: &ResourcePack, city: u32) -> Option<BTreeSet<SceneId>> {
    let scene = data.scene();
    let areas = &scene.cities.get(city)?.area_id_vec;
    let level1 = scene
        .world_areas
        .iter()
        .filter(|row| row.area_type == WorldAreaType::Level1 && areas.contains(&row.area_id1));
    Some(level1.map(|row| row.scene_id).collect())
}

pub(super) fn unlock_area(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::AreaUnlocked { scene_id, area_id } = *event else {
        return None;
    };
    (scene_and(content)? == (scene_id, area_id)).then_some(Step::Add(1))
}

pub(super) fn unlock_area_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (scene, area) = scene_and(content)?;
    is_area_unlocked(cx.world, cx.player, scene, area).then_some(1)
}

/// Official `isParamMatch`: `params[0]` the city, `params[1]` the level this step crossed.
pub(super) fn city_level_up(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::CityLevelUp {
        city_id,
        last_level,
        level,
    }) = *event
    else {
        return None;
    };
    let (city, target) = city_and_level(content)?;
    let crossed = city == city_id && last_level < target && target <= level;
    crossed.then_some(Step::Add(1))
}

/// Official `refreshProgress`: 1 once the city has the level, untouched before.
pub(super) fn city_level_up_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (city, target) = city_and_level(content)?;
    let reached = (WorldReads::of(cx.world).city_level)(cx.world, cx.player, city)?;
    (reached >= target).then_some(1)
}

fn city_and_level(content: &QuestContent) -> Option<(u32, u32)> {
    let [city, level, ..] = content.params[..] else {
        return None;
    };
    Some((u32::try_from(city).ok()?, u32::try_from(level).ok()?))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::scene_progress::unlock_point;
    use open_shen_resources::QuestContentType;
    use open_shen_types::SkillId;

    use super::*;
    use crate::testing::{
        CITY, CITY_STATUE, CITY_VIRTUAL_STATUE, CITY_WAYPOINT, Harness, MAIN, QUEST, content,
    };

    const TOWER: i64 = 1;
    const NORMAL: i64 = 0;

    fn typed(code: i64, city: u32) -> QuestContent {
        let city = i64::from(city);
        content(QuestContentType::UnlockTransPointWithType, &[code, city])
    }

    #[test]
    fn player_level_up_counts_the_level_itself() {
        let mut harness = Harness::new();
        harness.set_level(27);
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let rank = QuestContent {
            count: 25,
            ..content(QuestContentType::PlayerLevelUp, &[0, 0])
        };

        assert_eq!(player_level_up_now(&cx, &rank), Some(27));
        let up = ContentEvent::LevelUp { level: 28 };
        assert_eq!(player_level_up(&cx, &rank, &up), Some(Step::Set(28)));
        let team = content(QuestContentType::TeamDead, &[0, 0]);
        let dead = ContentEvent::World(QuestTrigger::TeamDead);
        assert_eq!(team_dead(&cx, &team, &dead), Some(Step::Add(1)));
        assert_eq!(team_dead(&cx, &team, &up), None);
    }

    #[test]
    fn city_level_up_counts_the_step_that_crosses_its_level() {
        let harness = Harness::new();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let statue = content(QuestContentType::CityLevelUp, &[1, 3]);
        let up = |city_id, last_level, level| {
            ContentEvent::World(QuestTrigger::CityLevelUp {
                city_id,
                last_level,
                level,
            })
        };

        assert_eq!(
            city_level_up(&cx, &statue, &up(1, 2, 3)),
            Some(Step::Add(1))
        );
        assert_eq!(
            city_level_up(&cx, &statue, &up(1, 1, 4)),
            Some(Step::Add(1))
        );
        assert_eq!(city_level_up(&cx, &statue, &up(1, 3, 4)), None);
        assert_eq!(city_level_up(&cx, &statue, &up(1, 1, 2)), None);
        assert_eq!(city_level_up(&cx, &statue, &up(2, 2, 3)), None);
        let short = content(QuestContentType::CityLevelUp, &[1]);
        assert_eq!(city_level_up(&cx, &short, &up(1, 2, 3)), None);
    }

    #[test]
    fn city_level_up_refreshes_to_1_only_once_the_level_is_reached() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            city_level: |_, _, city| (city == 1).then_some(3),
            ..WorldReads::default()
        });
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let at = |city, level| content(QuestContentType::CityLevelUp, &[city, level]);

        assert_eq!(city_level_up_now(&cx, &at(1, 3)), Some(1));
        assert_eq!(city_level_up_now(&cx, &at(1, 4)), None);
        assert_eq!(city_level_up_now(&cx, &at(2, 1)), None);
    }

    #[test]
    fn skill_counts_each_cast_of_its_skill() {
        let harness = Harness::new();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let palm_vortex = content(QuestContentType::Skill, &[10067, 0]);
        let cast = |id| {
            ContentEvent::World(QuestTrigger::Skill {
                skill_id: SkillId(id),
            })
        };

        assert_eq!(skill(&cx, &palm_vortex, &cast(10067)), Some(Step::Add(1)));
        assert_eq!(skill(&cx, &palm_vortex, &cast(10068)), None);
        assert_eq!(skill(&cx, &palm_vortex, &ContentEvent::Nickname), None);
    }

    #[test]
    fn unlock_trans_point_with_type_counts_a_plain_point_of_its_type_and_city() {
        let harness = Harness::new();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let unlocked = |point| ContentEvent::PointUnlocked {
            scene_id: SceneId(3),
            point_id: point,
        };
        let step = |content: &QuestContent, point| {
            unlock_trans_point_with_type(&cx, content, &unlocked(point))
        };

        assert_eq!(step(&typed(TOWER, 0), CITY_STATUE), Some(Step::Add(1)));
        assert_eq!(step(&typed(TOWER, CITY), CITY_STATUE), Some(Step::Add(1)));
        assert_eq!(
            step(&typed(NORMAL, CITY), CITY_WAYPOINT),
            Some(Step::Add(1))
        );
        assert_eq!(step(&typed(TOWER, CITY + 1), CITY_STATUE), None);
        assert_eq!(step(&typed(NORMAL, CITY), CITY_STATUE), None);
        assert_eq!(step(&typed(TOWER, CITY), CITY_VIRTUAL_STATUE), None);
        let one_param = content(QuestContentType::UnlockTransPointWithType, &[TOWER]);
        assert_eq!(step(&one_param, CITY_STATUE), None);
    }

    #[test]
    fn unlock_trans_point_with_type_refreshes_to_the_city_s_saved_unlocks_of_its_type() {
        let mut harness = Harness::new();
        let before = {
            let cx = ContentCx {
                world: &harness.world,
                player: harness.player,
                quest: QUEST,
                main: MAIN,
                start_game_minutes: 0,
            };
            unlock_trans_point_with_type_now(&cx, &typed(TOWER, CITY))
        };
        for point in [CITY_STATUE, CITY_WAYPOINT, CITY_VIRTUAL_STATUE] {
            unlock_point(&mut harness.world, harness.player, SceneId(3), point);
        }
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let now = |content: &QuestContent| unlock_trans_point_with_type_now(&cx, content);
        let three_params = content(
            QuestContentType::UnlockTransPointWithType,
            &[TOWER, i64::from(CITY), 0],
        );

        assert_eq!(before, Some(0));
        assert_eq!(now(&typed(TOWER, CITY)), Some(1));
        assert_eq!(now(&typed(NORMAL, CITY)), Some(1));
        assert_eq!(now(&typed(2, CITY)), Some(0));
        assert_eq!(now(&typed(TOWER, CITY + 1)), None);
        assert_eq!(now(&three_params), None);
    }

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    #[test]
    fn unlock_any_trans_point_counts_the_listed_points_of_its_scene_unlocked() {
        let mut harness = Harness::new();
        let listed = |list: &str| QuestContent {
            param_str: list.into(),
            ..content(QuestContentType::UnlockAnyTransPoint, &[3, 0])
        };
        let any = listed("20,21,22");
        let unlocked = |scene_id, point| ContentEvent::PointUnlocked {
            scene_id: SceneId(scene_id),
            point_id: PointId(point),
        };
        let before = unlock_any_trans_point_now(&cx(&harness), &any);

        for point in [CITY_STATUE, CITY_VIRTUAL_STATUE] {
            unlock_point(&mut harness.world, harness.player, SceneId(3), point);
        }

        let cx = cx(&harness);
        let step = |event| unlock_any_trans_point(&cx, &any, &event);
        assert_eq!(before, Some(0));
        assert_eq!(unlock_any_trans_point_now(&cx, &any), Some(2));
        assert_eq!(step(unlocked(3, 22)), Some(Step::Set(2)));
        assert_eq!(step(unlocked(4, 21)), None);
        assert_eq!(step(unlocked(3, 23)), None);
        assert_eq!(unlock_any_trans_point_now(&cx, &listed("20,x")), None);
    }

    #[test]
    fn misc_rename_complete_moves_on_a_rename_of_its_kind() {
        let harness = Harness::new();
        let rename = content(QuestContentType::MiscRenameComplete, &[2, 0]);
        let renamed = |kind| ContentEvent::World(QuestTrigger::MiscRenamed { kind });

        let step = |event| misc_rename_complete(&cx(&harness), &rename, &event);
        assert_eq!(step(renamed(2)), Some(Step::Set(1)));
        assert_eq!(step(renamed(1)), None);
        assert_eq!(step(ContentEvent::Nickname), None);
    }

    #[test]
    fn shop_sell_out_moves_once_its_shop_type_sells_out() {
        let harness = Harness::new();
        let sold_out = content(QuestContentType::ShopSellOut, &[1103, 1]);
        let flag_0 = content(QuestContentType::ShopSellOut, &[1103, 0]);
        let sold = |shop_type| ContentEvent::World(QuestTrigger::ShopSoldOut { shop_type });

        let step = |content, event| shop_sell_out(&cx(&harness), content, &event);
        assert_eq!(step(&sold_out, sold(1103)), Some(Step::Set(1)));
        assert_eq!(step(&sold_out, sold(1108)), None);
        assert_eq!(step(&flag_0, sold(1103)), None);
    }

    #[test]
    fn the_achievement_contents_read_the_status_an_achievement_moved_to() {
        let harness = Harness::new();
        let achieved = content(QuestContentType::AchievementIsachieved, &[81230, 1]);
        let not_achieved = content(QuestContentType::AchievementIsachieved, &[81230, 0]);
        let unfinished = content(QuestContentType::AchievementStateEqual, &[81233, 1]);
        let moved = |achievement_id, status| {
            ContentEvent::World(QuestTrigger::AchievementStatus {
                achievement_id,
                status,
            })
        };

        let is = |content, event| achievement_isachieved(&cx(&harness), content, &event);
        let state = |content, event| achievement_state_equal(&cx(&harness), content, &event);
        assert_eq!(is(&achieved, moved(81230, 2)), Some(Step::Set(1)));
        assert_eq!(is(&achieved, moved(81230, 3)), Some(Step::Set(1)));
        assert_eq!(is(&achieved, moved(81230, 1)), None);
        assert_eq!(is(&achieved, moved(81231, 2)), None);
        assert_eq!(is(&not_achieved, moved(81230, 1)), Some(Step::Set(1)));
        assert_eq!(state(&unfinished, moved(81233, 1)), Some(Step::Set(1)));
        assert_eq!(state(&unfinished, moved(81233, 2)), None);
    }

    #[test]
    fn the_achievement_and_sell_out_contents_refresh_to_what_the_world_reads_now() {
        let mut harness = Harness::new();
        let sold_out = |shop| content(QuestContentType::ShopSellOut, &[shop, 1]);
        let achieved = |id, want| content(QuestContentType::AchievementIsachieved, &[id, want]);
        let state = |id, want| content(QuestContentType::AchievementStateEqual, &[id, want]);
        let unread = shop_sell_out_now(&cx(&harness), &sold_out(1103));
        harness.world.insert_resource(WorldReads {
            achievement_status: |_, _, id| match id {
                81230 => Some(2),
                81233 => Some(1),
                _ => None,
            },
            shop_sold_out: |_, _, shop_type| (shop_type != 0).then_some(shop_type == 1103),
            ..WorldReads::default()
        });

        let cx = cx(&harness);
        assert_eq!(unread, None);
        assert_eq!(shop_sell_out_now(&cx, &sold_out(1103)), Some(1));
        assert_eq!(shop_sell_out_now(&cx, &sold_out(1108)), Some(0));
        assert_eq!(shop_sell_out_now(&cx, &sold_out(0)), None);
        assert_eq!(
            achievement_isachieved_now(&cx, &achieved(81230, 1)),
            Some(1)
        );
        assert_eq!(
            achievement_isachieved_now(&cx, &achieved(81230, 0)),
            Some(0)
        );
        assert_eq!(
            achievement_isachieved_now(&cx, &achieved(81233, 0)),
            Some(1)
        );
        assert_eq!(achievement_isachieved_now(&cx, &achieved(9, 1)), None);
        assert_eq!(achievement_state_equal_now(&cx, &state(81233, 1)), Some(1));
        assert_eq!(achievement_state_equal_now(&cx, &state(81230, 1)), Some(0));
    }
}
