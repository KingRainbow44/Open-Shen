//! Official `HideAndSeekActivity`'s play counter and default skills, the parts scripts read.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    HideAndSeekCamp, HideAndSeekSlot, HideAndSeekTables, NewActivityType, ResourcePack,
};
use open_shen_types::{Retcode, Uid};

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::proto::HideAndSeekDetailBin;
use crate::record::{read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: forget,
    on_settle: forget,
    ..ActivityKind::base(NewActivityType::Hideandseek)
};

/// Official `play_index_`, `cur_map_id_` and `is_in_play_`: runtime only, as official.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HideAndSeekState {
    pub play_index: u32,
    pub cur_map_id: u32,
    pub in_play: bool,
}

#[derive(Component, Clone, Debug, Default)]
pub struct HideAndSeekStates(BTreeMap<ActivityId, HideAndSeekState>);

/// Official `findOpenningActivity<HideAndSeekActivity>`.
pub fn opening_hide_and_seek(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::Hideandseek).map(|(activity, _)| activity)
}

pub fn state(world: &World, player: Entity, activity: ActivityId) -> HideAndSeekState {
    let states = world.get::<HideAndSeekStates>(player);
    states
        .and_then(|states| states.0.get(&activity).copied())
        .unwrap_or_default()
}

/// Runs `f` on the activity's state, made on first use; none without the player.
fn update<R>(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    f: impl FnOnce(&mut HideAndSeekState) -> R,
) -> Option<R> {
    let mut entity = world.get_entity_mut(player).ok()?;
    let mut states = entity.entry::<HideAndSeekStates>().or_default();
    Some(f(states.get_mut().0.entry(activity).or_default()))
}

/// Official `initHideAndSeekPlay`'s counter: refused in play, else the next play index.
pub fn next_play_index(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
) -> Result<u32, Retcode> {
    let counted = update(world, player, activity, |state| {
        if state.in_play || state.cur_map_id != 0 {
            return Err(Retcode::FAIL);
        }
        state.play_index += 1;
        Ok(state.play_index)
    });
    counted.unwrap_or(Err(Retcode::FAIL))
}

pub fn set_in_play(world: &mut World, player: Entity, activity: ActivityId, map_id: u32) {
    update(world, player, activity, |state| {
        state.cur_map_id = map_id;
        state.in_play = true;
    });
}

/// Official `onHideAndSeekEnd` on the opening activity.
pub fn end_play(world: &mut World, player: Entity) {
    let Some(activity) = opening_hide_and_seek(world, player) else {
        return;
    };
    update(world, player, activity, |state| {
        state.cur_map_id = 0;
        state.in_play = false;
    });
}

/// Official `getPersonal{Hunter,Hider}SkillGalleryIndexVec` over the camp's v4 `picked` slots.
pub fn skill_gallery_indexes(
    data: &ResourcePack,
    activity: ActivityId,
    camp: HideAndSeekCamp,
    picked: &[Option<u32>; 3],
) -> Option<Vec<u32>> {
    if !matches!(camp, HideAndSeekCamp::Hunter | HideAndSeekCamp::Prey) {
        return None;
    }

    let tables = &data.activity().hide_and_seek;
    let index = |(slot, picked): (HideAndSeekSlot, &Option<u32>)| {
        let picked = picked.and_then(|v4_id| picked_index(tables, camp, v4_id));
        let default = || {
            let skill = tables.default_skill(activity.0, camp, slot)?;
            tables.skills.get(skill)?.gallery_ability_group_index
        };
        picked.or_else(default)
    };

    HideAndSeekSlot::PERSONAL
        .into_iter()
        .zip(picked)
        .map(index)
        .collect()
}

/// A v4 pick's index is the 3.4 row's of the same camp and `skillID`; v4 rows carry none.
fn picked_index(tables: &HideAndSeekTables, camp: HideAndSeekCamp, v4_id: u32) -> Option<u32> {
    let skill_id = tables.v4_skills.get(v4_id)?.skill_id;
    let named = tables
        .skills
        .iter()
        .find(|skill| skill.skill_category == camp && skill.skill_id == skill_id)?;
    named.gallery_ability_group_index
}

/// Official `getPlayerHiderCount`: the player's opening activity's count, 0 without one.
pub fn hider_count(world: &World, player: Entity) -> u32 {
    let Some(activity) = opening_hide_and_seek(world, player) else {
        return 0;
    };
    let detail = read_detail::<HideAndSeekDetailBin>(world, player, activity);
    detail.map_or(0, |detail| detail.hider_count)
}

/// Official `addAndLogPlayerIndentity`: the hunter's count starts over, a hider's grows by one.
pub fn count_identity(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    camp: HideAndSeekCamp,
) {
    let Some(mut detail) = read_detail::<HideAndSeekDetailBin>(world, player, activity) else {
        return;
    };
    detail.hider_count = match camp {
        HideAndSeekCamp::Hunter => 0,
        _ => detail.hider_count.saturating_add(1),
    };
    write_detail(world, player, activity, &detail);
}

/// Official `ActivityHideandSeekData`'s disappear punish columns: seconds of the seek missed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisappearRule {
    pub first_s: u32,
    pub repeat_s: u32,
}

/// Official 3.4 rows that set `is_punish_disappear`; the 7.2 rows lack the columns (079).
const DISAPPEAR_RULES: [(u32, DisappearRule); 1] = [(
    5111,
    DisappearRule {
        first_s: 180,
        repeat_s: 120,
    },
)];

/// Official `doPlayerDisappearPunish` stops after the fourth ban and forgets the rest.
const MAX_DISAPPEAR_PUNISHES: u32 = 4;

/// Official `is_punish_disappear`: the activity's rule, none when it never bans.
pub fn disappear_rule(activity: ActivityId) -> Option<DisappearRule> {
    let mut rules = DISAPPEAR_RULES.iter();
    rules
        .find(|(id, _)| *id == activity.0)
        .map(|(_, rule)| *rule)
}

/// Official `doPlayerDisappearPunish` on a returned player: the bans its saved time now earns.
pub fn count_away(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    away_s: u32,
    rule: DisappearRule,
) -> u32 {
    let Some(mut detail) = read_detail::<HideAndSeekDetailBin>(world, player, activity) else {
        return 0;
    };
    let total_s = detail.disappear_time.saturating_add(away_s);
    let (times, rest_s) = punish_count(total_s, rule);
    detail.disappear_time = rest_s;
    write_detail(world, player, activity, &detail);

    times
}

/// The bans `total_s` earns and the seconds left over.
fn punish_count(total_s: u32, rule: DisappearRule) -> (u32, u32) {
    let (mut times, mut rest_s) = (0, total_s);
    while rest_s > rule.first_s {
        times += 1;
        rest_s = rest_s.saturating_sub(rule.repeat_s);
        if times == MAX_DISAPPEAR_PUNISHES {
            return (times, 0);
        }
    }

    (times, rest_s)
}

/// Official `startHideAndSeekByGm`'s pick: the highest hider count, the lowest uid on a tie.
pub fn choose_hunter(counts: &BTreeMap<Uid, u32>) -> Option<Uid> {
    let mut hunter: Option<(Uid, u32)> = None;
    for (&uid, &count) in counts {
        if hunter.is_none_or(|(_, most)| most < count) {
            hunter = Some((uid, count));
        }
    }

    hunter.map(|(uid, _)| uid)
}

/// Official `onClear`.
fn forget(world: &mut World, player: Entity, activity: ActivityId) {
    if let Some(mut states) = world.get_mut::<HideAndSeekStates>(player) {
        states.0.remove(&activity);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_protobuf::Message;
    use open_shen_resources::ActivityTables;

    use super::*;
    use crate::testing::*;

    fn id() -> ActivityId {
        ActivityId(HIDE_AND_SEEK)
    }

    #[test]
    fn the_counter_counts_each_play_and_refuses_while_one_runs() {
        let mut harness = Harness::open(HIDE_AND_SEEK);
        let player = harness.player;
        let world = &mut harness.world;
        assert_eq!(opening_hide_and_seek(world, player), Some(id()));
        assert_eq!(state(world, player, id()), HideAndSeekState::default());

        assert_eq!(next_play_index(world, player, id()), Ok(1));
        assert_eq!(next_play_index(world, player, id()), Ok(2));
        set_in_play(world, player, id(), 1_001_039);
        assert_eq!(next_play_index(world, player, id()), Err(Retcode::FAIL));
        let held = state(world, player, id());
        assert_eq!(
            (held.play_index, held.cur_map_id, held.in_play),
            (2, 1_001_039, true)
        );

        end_play(world, player);
        assert_eq!(next_play_index(world, player, id()), Ok(3));
    }

    #[test]
    fn a_new_schedule_starts_the_counter_over() {
        let mut harness = Harness::open(HIDE_AND_SEEK);
        let player = harness.player;
        next_play_index(&mut harness.world, player, id()).unwrap();

        harness.apply_next(vec![month(2, HIDE_AND_SEEK)]);

        let player = harness.player;
        assert_eq!(state(&harness.world, player, id()).play_index, 0);
        let banner = Harness::open(BANNER);
        assert_eq!(opening_hide_and_seek(&banner.world, banner.player), None);
    }

    #[test]
    fn the_hunter_has_the_most_plays_as_a_hider_and_the_lowest_uid_breaks_a_tie() {
        let pick = |pairs: &[(u32, u32)]| {
            let counts = pairs.iter().map(|(uid, count)| (Uid(*uid), *count));
            choose_hunter(&counts.collect())
        };

        assert_eq!(pick(&[(1, 0), (2, 0), (3, 0)]), Some(Uid(1)));
        assert_eq!(pick(&[(1, 0), (2, 3), (3, 1)]), Some(Uid(2)));
        assert_eq!(pick(&[(1, 2), (2, 1), (3, 2)]), Some(Uid(1)));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn a_hider_entry_counts_up_and_a_hunter_entry_starts_the_count_over() {
        let mut harness = Harness::open(HIDE_AND_SEEK);
        let player = harness.player;
        let world = &mut harness.world;
        assert_eq!(hider_count(world, player), 0);

        count_identity(world, player, id(), HideAndSeekCamp::Prey);
        count_identity(world, player, id(), HideAndSeekCamp::Prey);
        assert_eq!(hider_count(world, player), 2);
        let detail = HideAndSeekDetailBin::decode(&harness.record(HIDE_AND_SEEK).detail[..]);
        assert_eq!(detail.unwrap().hider_count, 2);

        let world = &mut harness.world;
        count_identity(world, player, id(), HideAndSeekCamp::Hunter);
        assert_eq!(hider_count(world, player), 0);
    }

    #[test]
    fn missed_seek_time_bans_past_the_first_and_each_repeat_threshold_at_most_four_times() {
        let rule = DisappearRule {
            first_s: 180,
            repeat_s: 120,
        };

        assert_eq!(punish_count(0, rule), (0, 0));
        assert_eq!(punish_count(180, rule), (0, 180));
        assert_eq!(punish_count(181, rule), (1, 61));
        assert_eq!(punish_count(300, rule), (1, 180));
        assert_eq!(punish_count(301, rule), (2, 61));
        assert_eq!(punish_count(1000, rule), (4, 0));
    }

    #[test]
    fn only_the_official_3_4_activity_bans_a_disappearance() {
        let rule = DisappearRule {
            first_s: 180,
            repeat_s: 120,
        };

        assert_eq!(disappear_rule(id()), Some(rule));
        assert_eq!(disappear_rule(ActivityId(5023)), None);
    }

    #[test]
    fn the_time_left_after_a_ban_is_saved_for_the_next_play() {
        let mut harness = Harness::open(HIDE_AND_SEEK);
        let rule = disappear_rule(id()).unwrap();
        let player = harness.player;
        assert_eq!(count_away(&mut harness.world, player, id(), 200, rule), 1);
        harness.relog();

        let player = harness.player;
        let detail = HideAndSeekDetailBin::decode(&harness.record(HIDE_AND_SEEK).detail[..]);
        assert_eq!(detail.unwrap().disappear_time, 80);
        assert_eq!(count_away(&mut harness.world, player, id(), 100, rule), 0);
        assert_eq!(count_away(&mut harness.world, player, id(), 1, rule), 1);
        let banner = Harness::open(BANNER);
        let mut world = banner.world;
        assert_eq!(count_away(&mut world, banner.player, id(), 900, rule), 0);
    }

    #[test]
    fn the_count_reads_0_without_an_opening_activity() {
        let mut banner = Harness::open(BANNER);
        let player = banner.player;

        count_identity(&mut banner.world, player, id(), HideAndSeekCamp::Prey);

        assert_eq!(hider_count(&banner.world, player), 0);
    }

    #[test]
    fn the_indexes_follow_each_slot_default_and_none_without_one() {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_activity(ActivityTables {
            hide_and_seek: hide_and_seek_tables(),
            ..ActivityTables::default()
        });

        let indexes =
            |activity, camp| skill_gallery_indexes(&pack, ActivityId(activity), camp, &[None; 3]);
        assert_eq!(
            indexes(HIDE_AND_SEEK, HideAndSeekCamp::Hunter),
            Some(vec![111, 103, 105])
        );
        assert_eq!(indexes(HIDE_AND_SEEK, HideAndSeekCamp::Prey), None);
        assert_eq!(indexes(HIDE_AND_SEEK, HideAndSeekCamp::Ghost), None);
        assert_eq!(indexes(BANNER, HideAndSeekCamp::Hunter), None);
    }

    #[test]
    fn a_picked_v4_skill_takes_the_index_of_the_3_4_skill_it_names() {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_activity(ActivityTables {
            hide_and_seek: hide_and_seek_tables(),
            ..ActivityTables::default()
        });
        let indexes = |picked| {
            skill_gallery_indexes(
                &pack,
                ActivityId(HIDE_AND_SEEK),
                HideAndSeekCamp::Hunter,
                &picked,
            )
        };

        assert_eq!(indexes([Some(31), None, None]), Some(vec![102, 103, 105]));
        assert_eq!(indexes([None, None, Some(32)]), Some(vec![111, 103, 105]));
    }
}
