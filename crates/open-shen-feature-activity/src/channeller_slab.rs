//! Official `ChannellerSlabActivity`'s camp groups and camp rotation, without buffs or tokens.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_resources::{NewActivityType, SlabCampRow, SlabTables};
use open_shen_types::{GadgetId, GroupId};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::proto::{ChannellerSlabDetailBin, SlabRoundBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::{register, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_open_camps,
    on_settle: unregister_camps,
    on_login: register_open_camps,
    on_daily_refresh: register_open_camps,
    on_general_reward_taken: take_camp_reward,
    ..ActivityKind::base(NewActivityType::ChannelerSlab)
};

/// Official opens stages by server-only execs; the stage's chapter `openDay` stands in.
fn register_open_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(schedule) = record.map(|record| record.schedule_id) else {
        return;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let detail =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();

    for group in active_camp_groups(&data.activity().slab, &detail, day) {
        register(world, player, group);
    }
}

/// Every stage's active camp, open or not, since the schedule may already be gone.
fn unregister_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let detail =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let groups = active_camp_groups(&data.activity().slab, &detail, u32::MAX);
    unregister(world, player, groups, GroupUnload::Now);
}

/// Official `onTakeGeneralRewardEvent`: the round's next camp replaces the taken one.
fn take_camp_reward(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group_id: GroupId,
    gadget_id: GadgetId,
) {
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let Some(camp) = slab.camp_of_group(group_id) else {
        return;
    };
    let reward_gadget = slab.previews.get(activity.0);
    let reward_gadget = reward_gadget.map(|preview| preview.level_reward_gadget_id);
    if camp.stage_id == 0 || camp.wave_id == 0 || reward_gadget != Some(gadget_id) {
        return;
    }
    let Some(mut detail) = read_detail::<ChannellerSlabDetailBin>(world, player, activity) else {
        return;
    };

    // Official passes no force, so the taken camp stays loaded until the player walks off.
    unregister(world, player, vec![group_id], GroupUnload::WhenOutOfRange);
    let next = take_camp(slab, &mut detail, camp);
    write_detail(world, player, activity, &detail);
    match next {
        Some(next) => register(world, player, next),
        None => debug!(
            "channeller slab {activity:?}: stage {} round {} has every camp done",
            camp.stage_id, camp.wave_id
        ),
    }
}

/// Official `getStageActiveCampGroups` of each open stage: a round past its camps gives none.
fn active_camp_groups(
    slab: &SlabTables,
    detail: &ChannellerSlabDetailBin,
    day: u32,
) -> Vec<GroupId> {
    let rounds: BTreeSet<(u32, u32)> = slab
        .camps
        .iter()
        .filter(|camp| camp.wave_id != 0)
        .map(|camp| (camp.stage_id, camp.wave_id))
        .collect();

    let mut groups = Vec::new();
    for (stage_id, round_id) in rounds {
        let chapter = slab.chapters.get(stage_id);
        if !chapter.is_some_and(|chapter| chapter.open_day <= day) {
            continue;
        }
        let index = active_index(detail, stage_id, round_id);
        if let Some(camp) = camp_at(slab, stage_id, round_id, index) {
            groups.push(camp.group_id);
        }
    }

    groups
}

/// Official moves the round's index one on, whichever of its camps was taken.
fn take_camp(
    slab: &SlabTables,
    detail: &mut ChannellerSlabDetailBin,
    camp: &SlabCampRow,
) -> Option<GroupId> {
    let (stage_id, round_id) = (camp.stage_id, camp.wave_id);
    let held = detail
        .rounds
        .iter_mut()
        .find(|round| round.stage_id == stage_id && round.round_id == round_id);
    let index = match held {
        Some(round) => {
            round.active_camp_index = round.active_camp_index.saturating_add(1);
            round.active_camp_index
        }
        None => {
            let round = SlabRoundBin {
                stage_id,
                round_id,
                active_camp_index: 1,
                ..SlabRoundBin::default()
            };
            detail.rounds.push(round);
            1
        }
    };

    camp_at(slab, stage_id, round_id, index).map(|camp| camp.group_id)
}

fn active_index(detail: &ChannellerSlabDetailBin, stage_id: u32, round_id: u32) -> u32 {
    let mut rounds = detail.rounds.iter();
    let round = rounds.find(|round| round.stage_id == stage_id && round.round_id == round_id);
    round.map_or(0, |round| round.active_camp_index)
}

/// Official `findLevelConfigByStageRoundCampIndex`: the round's camps in id order.
fn camp_at(slab: &SlabTables, stage_id: u32, round_id: u32, index: u32) -> Option<&SlabCampRow> {
    let index = usize::try_from(index).ok()?;
    let camps = slab.camps.iter();
    let mut round = camps.filter(|camp| camp.stage_id == stage_id && camp.wave_id == round_id);
    round.nth(index)
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::lifecycle::on_general_reward_taken;
    use crate::testing::*;

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    fn unregistered(harness: &Harness) -> Vec<(Vec<GroupId>, GroupUnload)> {
        let unregistered = harness.caught().unregistered.iter();
        unregistered
            .map(|intent| (intent.groups.clone(), intent.unload))
            .collect()
    }

    fn clear(harness: &mut Harness) {
        let mut caught = harness.world.resource_mut::<Caught>();
        caught.registered.clear();
        caught.unregistered.clear();
    }

    fn take(harness: &mut Harness, group: GroupId, gadget: GadgetId) {
        on_general_reward_taken(&mut harness.world, UID, group, gadget);
        harness.settle();
    }

    fn rounds(harness: &Harness) -> Vec<SlabRoundBin> {
        let detail = read_detail::<ChannellerSlabDetailBin>(
            &harness.world,
            harness.player,
            ActivityId(SLAB),
        );
        detail.unwrap().rounds
    }

    #[test]
    fn active_camp_groups_take_each_open_rounds_active_camp() {
        let tables = activity_tables();
        let slab = &tables.slab;
        let fresh = ChannellerSlabDetailBin::default();
        let at = |active_camp_index| ChannellerSlabDetailBin {
            rounds: vec![SlabRoundBin {
                stage_id: 1,
                round_id: 1,
                active_camp_index,
                ..SlabRoundBin::default()
            }],
            ..ChannellerSlabDetailBin::default()
        };

        assert_eq!(active_camp_groups(slab, &fresh, 0), []);
        assert_eq!(active_camp_groups(slab, &fresh, 1), [FIRST_CAMP_GROUP]);
        assert_eq!(
            active_camp_groups(slab, &fresh, 3),
            [FIRST_CAMP_GROUP, CAMP_GROUP]
        );
        assert_eq!(
            active_camp_groups(slab, &at(1), 3),
            [SECOND_CAMP_GROUP, CAMP_GROUP]
        );
        assert_eq!(active_camp_groups(slab, &at(2), 3), [CAMP_GROUP]);
    }

    #[test]
    fn the_open_stages_register_their_first_camps_until_settle() {
        let mut harness = Harness::open(SLAB);
        assert_eq!(registered_groups(&harness), [FIRST_CAMP_GROUP]);

        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        let groups = registered_groups(&harness);
        assert_eq!(groups.last(), Some(&CAMP_GROUP));
        assert!(!groups.contains(&SECOND_CAMP_GROUP));

        harness.world.resource_mut::<Caught>().registered.clear();
        harness.relog();
        assert_eq!(registered_groups(&harness), [FIRST_CAMP_GROUP, CAMP_GROUP]);

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, [FIRST_CAMP_GROUP, CAMP_GROUP]);
    }

    #[test]
    fn taking_a_camp_reward_moves_the_round_to_its_next_camp() {
        let mut harness = Harness::open(SLAB);
        clear(&mut harness);

        take(&mut harness, FIRST_CAMP_GROUP, CAMP_REWARD_GADGET);

        let out_of_range = GroupUnload::WhenOutOfRange;
        assert_eq!(
            unregistered(&harness),
            [(vec![FIRST_CAMP_GROUP], out_of_range)]
        );
        assert_eq!(registered_groups(&harness), [SECOND_CAMP_GROUP]);
        clear(&mut harness);
        harness.relog();
        assert_eq!(registered_groups(&harness), [SECOND_CAMP_GROUP]);
    }

    #[test]
    fn the_last_camp_of_a_round_registers_nothing_and_stays_done_after_a_relog() {
        let mut harness = Harness::open(SLAB);
        take(&mut harness, FIRST_CAMP_GROUP, CAMP_REWARD_GADGET);
        clear(&mut harness);

        take(&mut harness, SECOND_CAMP_GROUP, CAMP_REWARD_GADGET);

        assert_eq!(unregistered(&harness).len(), 1);
        assert!(registered_groups(&harness).is_empty());
        assert_eq!(rounds(&harness)[0].active_camp_index, 2);
        harness.relog();
        assert!(registered_groups(&harness).is_empty());
    }

    #[test]
    fn another_gadget_or_a_group_that_is_no_camp_moves_nothing() {
        let mut harness = Harness::open(SLAB);
        clear(&mut harness);

        take(&mut harness, FIRST_CAMP_GROUP, GadgetId(70_210_114));
        take(&mut harness, GroupId(1), CAMP_REWARD_GADGET);

        assert!(unregistered(&harness).is_empty());
        assert!(registered_groups(&harness).is_empty());
        assert!(rounds(&harness).is_empty());
    }
}
