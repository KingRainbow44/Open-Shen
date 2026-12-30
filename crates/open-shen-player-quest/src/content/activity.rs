//! Activity contents over feature-activity's per-record counters, read through `WorldReads`.

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestContent, QuestContentType};
use open_shen_types::{ItemId, QuestId};

use super::{ContentCx, ContentEvent, ItemChange, Step, first_is};
use crate::reads::WorldReads;
use crate::state::QuestBook;
use crate::tables;
use crate::trigger::{IrodoriKind, QuestTrigger};

/// `params` is exactly the activity and the key, and the counter adds 1.
pub(super) fn activity_trigger_update(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::ActivityTriggerUpdate { activity_id, key }) = *event
    else {
        return None;
    };
    (activity_and_key(content)? == (activity_id, key)).then_some(Step::Add(1))
}

/// The record's count, untouched while the activity is not opening.
pub(super) fn activity_trigger_update_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (activity_id, key) = activity_and_key(content)?;
    (WorldReads::of(cx.world).activity_quest_content)(cx.world, cx.player, activity_id, key)
}

/// Matches the activity id by the default param rule, set to 1.
pub(super) fn activity_trigger_failed(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::ActivityTriggerFailed { activity_id }) = *event else {
        return None;
    };
    first_is(content, activity_id).then_some(Step::Set(1))
}

/// Recovered: cond `ACTIVITY_END` as a state, `params[0]` a schedule past its end.
pub(super) fn activity_end(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::ActivityEnded) = event else {
        return None;
    };
    schedule_ended(cx, content).then_some(Step::Set(1))
}

pub(super) fn activity_end_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    schedule_ended(cx, content).then_some(1)
}

fn schedule_ended(cx: &ContentCx, content: &QuestContent) -> bool {
    let Some(&schedule) = content.params.first() else {
        return false;
    };

    let Ok(schedule) = u32::try_from(schedule) else {
        return false;
    };

    (WorldReads::of(cx.world).activity_schedule_ended)(cx.world, schedule)
}

/// Assumed: `params[0]` an exhibition, progress its accumulable value, so `count` is the bar.
///
/// One that counts an item's gains does so in the step itself, from the step's start on.
pub(super) fn exhibition_accumulate_gt_eq(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    match *event {
        ContentEvent::World(QuestTrigger::ExhibitionAccumulated { exhibition_id, accumulable }) => {
            first_is(content, exhibition_id).then_some(Step::Set(accumulable))
        }
        ContentEvent::Item { item, change: ItemChange::Obtained(count), .. } => {
            (gained_item(cx.world, content) == Some(item)).then_some(Step::Add(count))
        }
        _ => None,
    }
}

fn gained_item(world: &World, content: &QuestContent) -> Option<ItemId> {
    let exhibition_id = u32::try_from(*content.params.first()?).ok()?;
    let data = tables(world);

    data.try_activity()?.exhibition.gained_item(exhibition_id)
}

/// What the item gain contents of a step in the book counted, each with its place in the list.
pub(crate) fn gained_counts(world: &World, player: Entity, quest: QuestId) -> Vec<(usize, u32)> {
    let data = tables(world);
    let row = data.quest().subs.get(quest);
    let live = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest));
    let (Some(row), Some(live)) = (row, live) else {
        return Vec::new();
    };

    let mut counts = Vec::new();
    let counters = row.finish_cond.iter().zip(&live.finish_progress);
    for (index, (content, &count)) in counters.enumerate() {
        let is_exhibition =
            content.kind.known() == Some(QuestContentType::ExhibitionAccumulateGtEq);
        if is_exhibition && gained_item(world, content).is_some() {
            counts.push((index, count));
        }
    }

    counts
}

pub(super) fn exhibition_accumulate_gt_eq_now(
    cx: &ContentCx,
    content: &QuestContent,
) -> Option<u32> {
    // A login must not write over what the step counted.
    if gained_item(cx.world, content).is_some() {
        return None;
    }

    let exhibition_id = u32::try_from(*content.params.first()?).ok()?;
    (WorldReads::of(cx.world).exhibition_accumulable)(cx.world, cx.player, exhibition_id)
}

pub(super) fn irodori_finish_flower_combination(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    irodori(content, event, IrodoriKind::FlowerCombination)
}

pub(super) fn irodori_poetry_reach_min_progress(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    irodori(content, event, IrodoriKind::PoetryMinProgress)
}

pub(super) fn irodori_poetry_finish_fill_poetry(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    irodori(content, event, IrodoriKind::PoetryFilled)
}

/// Matches the stage, adding 1.
///
/// Its roguelike dungeon check is the event's own.
pub(super) fn enter_rogue_dungeon(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::EnterRogueDungeon { stage_id }) = *event else {
        return None;
    };
    first_is(content, stage_id).then_some(Step::Add(1))
}

/// Matches the theme id by the default param rule, set to 1.
fn irodori(content: &QuestContent, event: &ContentEvent, wanted: IrodoriKind) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::Irodori { kind, theme_id }) = *event else {
        return None;
    };
    (kind == wanted && first_is(content, theme_id)).then_some(Step::Set(1))
}

/// Exactly two params are required.
fn activity_and_key(content: &QuestContent) -> Option<(u32, u32)> {
    let [activity_id, key] = content.params[..] else {
        return None;
    };
    Some((u32::try_from(activity_id).ok()?, u32::try_from(key).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Harness, MAIN, QUEST, content};

    #[test]
    fn an_exhibition_content_follows_its_accumulable_value() {
        let mut harness = Harness::new();
        let gallery = content(QuestContentType::ExhibitionAccumulateGtEq, &[11601001, 0]);
        let accumulated = |exhibition_id, accumulable| {
            ContentEvent::World(QuestTrigger::ExhibitionAccumulated { exhibition_id, accumulable })
        };

        let unread = exhibition_accumulate_gt_eq_now(&cx(&harness), &gallery);

        harness.world.insert_resource(WorldReads {
            exhibition_accumulable: |_, _, id| (id == 11601001).then_some(120),
            ..WorldReads::default()
        });

        assert_eq!(unread, None);
        let got = |event| exhibition_accumulate_gt_eq(&cx(&harness), &gallery, &event);
        assert_eq!(got(accumulated(11601001, 300)), Some(Step::Set(300)));
        assert_eq!(got(accumulated(11601002, 300)), None);
        let other = content(QuestContentType::ExhibitionAccumulateGtEq, &[11601002, 0]);
        let now = |content| exhibition_accumulate_gt_eq_now(&cx(&harness), content);
        assert_eq!(now(&gallery), Some(120));
        assert_eq!(now(&other), None);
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

    fn updated(activity_id: u32, key: u32) -> ContentEvent {
        ContentEvent::World(QuestTrigger::ActivityTriggerUpdate { activity_id, key })
    }

    fn counting(harness: &mut Harness, read: fn(&World, Entity, u32, u32) -> Option<u32>) {
        harness.world.insert_resource(WorldReads {
            activity_quest_content: read,
            ..WorldReads::default()
        });
    }

    #[test]
    fn an_update_adds_1_only_for_its_activity_and_key() {
        let harness = Harness::new();
        let camp = content(QuestContentType::ActivityTriggerUpdate, &[2017, 4008106]);
        let cx = cx(&harness);

        let step = |event| activity_trigger_update(&cx, &camp, &event);

        assert_eq!(step(updated(2017, 4008106)), Some(Step::Add(1)));
        assert_eq!(step(updated(2017, 4008108)), None);
        assert_eq!(step(updated(2018, 4008106)), None);
        let failed = ContentEvent::World(QuestTrigger::ActivityTriggerFailed { activity_id: 2017 });
        assert_eq!(step(failed), None);
    }

    #[test]
    fn an_update_content_without_exactly_two_params_never_steps() {
        let harness = Harness::new();
        let cx = cx(&harness);

        for params in [&[2017][..], &[2017, 4008106, 0][..]] {
            let malformed = content(QuestContentType::ActivityTriggerUpdate, params);
            let step = activity_trigger_update(&cx, &malformed, &updated(2017, 4008106));
            assert_eq!(step, None, "{params:?}");
            assert_eq!(activity_trigger_update_now(&cx, &malformed), None);
        }
    }

    #[test]
    fn an_update_content_refreshes_to_the_record_s_count_while_opening() {
        let mut harness = Harness::new();
        let camp = content(QuestContentType::ActivityTriggerUpdate, &[2017, 4008106]);
        assert_eq!(activity_trigger_update_now(&cx(&harness), &camp), None);

        counting(&mut harness, |_, _, activity, key| {
            (activity == 2017).then_some(if key == 4008106 { 2 } else { 0 })
        });

        let other = content(QuestContentType::ActivityTriggerUpdate, &[2017, 4008108]);
        let closed = content(QuestContentType::ActivityTriggerUpdate, &[2018, 4008106]);
        let cx = cx(&harness);

        assert_eq!(activity_trigger_update_now(&cx, &camp), Some(2));
        assert_eq!(activity_trigger_update_now(&cx, &other), Some(0));
        assert_eq!(activity_trigger_update_now(&cx, &closed), None);
    }

    #[test]
    fn each_irodori_content_sets_1_on_its_own_event_and_theme_only() {
        let harness = Harness::new();
        let cx = cx(&harness);
        let irodori =
            |kind, theme_id| ContentEvent::World(QuestTrigger::Irodori { kind, theme_id });
        let contents = [
            (
                QuestContentType::IrodoriFinishFlowerCombination,
                irodori_finish_flower_combination as fn(&_, &_, &_) -> _,
                IrodoriKind::FlowerCombination,
            ),
            (
                QuestContentType::IrodoriPoetryReachMinProgress,
                irodori_poetry_reach_min_progress,
                IrodoriKind::PoetryMinProgress,
            ),
            (
                QuestContentType::IrodoriPoetryFinishFillPoetry,
                irodori_poetry_finish_fill_poetry,
                IrodoriKind::PoetryFilled,
            ),
        ];

        for (kind, update, own) in contents {
            let theme_2 = content(kind, &[2, 0]);
            let step = |event| update(&cx, &theme_2, &event);
            assert_eq!(step(irodori(own, 2)), Some(Step::Set(1)), "{kind:?}");
            assert_eq!(step(irodori(own, 1)), None, "{kind:?}");
            for (_, _, other) in contents.iter().filter(|(_, _, other)| *other != own) {
                assert_eq!(step(irodori(*other, 2)), None, "{kind:?} on {other:?}");
            }

            assert_eq!(step(updated(2, 0)), None, "{kind:?}");
        }
    }

    #[test]
    fn enter_rogue_dungeon_adds_1_on_entering_its_stage_only() {
        let harness = Harness::new();
        let cx = cx(&harness);
        let stage_2 = content(QuestContentType::EnterRogueDungeon, &[2]);
        let bare = content(QuestContentType::EnterRogueDungeon, &[]);
        let entered = |stage_id| ContentEvent::World(QuestTrigger::EnterRogueDungeon { stage_id });

        assert_eq!(
            enter_rogue_dungeon(&cx, &stage_2, &entered(2)),
            Some(Step::Add(1))
        );
        assert_eq!(enter_rogue_dungeon(&cx, &stage_2, &entered(3)), None);
        assert_eq!(enter_rogue_dungeon(&cx, &bare, &entered(0)), None);
        assert_eq!(enter_rogue_dungeon(&cx, &stage_2, &updated(2, 0)), None);
    }

    #[test]
    fn activity_end_sets_once_its_schedule_has_ended() {
        let mut harness = Harness::new();
        let ended = content(QuestContentType::ActivityEnd, &[5328001, 0]);
        let running = content(QuestContentType::ActivityEnd, &[2045001, 0]);
        let bare = content(QuestContentType::ActivityEnd, &[]);
        let settled = ContentEvent::World(QuestTrigger::ActivityEnded);
        assert_eq!(activity_end_now(&cx(&harness), &ended), None);

        harness.world.insert_resource(WorldReads {
            activity_schedule_ended: |_, schedule| schedule == 5328001,
            ..WorldReads::default()
        });

        let cx = cx(&harness);

        assert_eq!(activity_end_now(&cx, &ended), Some(1));
        assert_eq!(activity_end_now(&cx, &running), None);
        assert_eq!(activity_end_now(&cx, &bare), None);
        assert_eq!(activity_end(&cx, &ended, &settled), Some(Step::Set(1)));
        assert_eq!(activity_end(&cx, &running, &settled), None);
        assert_eq!(activity_end(&cx, &ended, &updated(5328, 0)), None);
    }

    #[test]
    fn a_failed_trigger_sets_1_on_its_activity_only() {
        let harness = Harness::new();
        let delivery = content(QuestContentType::ActivityTriggerFailed, &[5006, 0]);
        let cx = cx(&harness);
        let failed =
            |activity_id| ContentEvent::World(QuestTrigger::ActivityTriggerFailed { activity_id });

        let own = activity_trigger_failed(&cx, &delivery, &failed(5006));
        let other = activity_trigger_failed(&cx, &delivery, &failed(5007));
        let update = activity_trigger_failed(&cx, &delivery, &updated(5006, 0));

        assert_eq!(own, Some(Step::Set(1)));
        assert_eq!((other, update), (None, None));
    }
}
