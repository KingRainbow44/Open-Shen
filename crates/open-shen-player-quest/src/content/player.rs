//! Contents on the player: level, nickname, skills, team wipe, unlocked points and areas.

use open_shen_player_core::basic::props;
use open_shen_player_core::scene_progress::{is_area_unlocked, is_point_unlocked};
use open_shen_resources::QuestContent;
use open_shen_types::{PointId, SceneId};

use super::{ContentCx, ContentEvent, Step, first_is};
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

#[cfg(test)]
mod tests {
    use open_shen_resources::QuestContentType;
    use open_shen_types::SkillId;

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST, content};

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
}
