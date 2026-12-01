//! Official `AsterActivity` without its little stages, credit, token and special reward.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_quest::event::TalkFinished;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    AsterActivityDetailInfo, AsterLargeDetailInfo, AsterLargeInfoNotify, AsterLittleDetailInfo,
    AsterLittleInfoNotify, AsterMidDetailInfo, AsterMidInfoNotify,
};
use open_shen_resources::{ActivityCondItem, NewActivityCondType, NewActivityType, TypeName};
use open_shen_types::{GadgetId, GroupId, Retcode, Uid};
use tracing::debug;

use crate::cond_exec::{CondAction, met_actions};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::AsterDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::{send_to, vintage};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_settle,
    on_login,
    on_general_reward_taken,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::Aster)
};

const LITTLE: u32 = 1;
const MID: u32 = 2;
const LARGE: u32 = 3;
const MID_NPC_TALK: &str = "CONST_VALUE_ASTER_MIDDLE_NPC_TALK_ID";

/// Official `execAction`'s Aster actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AsterExec {
    OpenPhase(u32),
    CloseContent,
}

/// Official `AsterMidCampBattleInfo`, kept in memory only: a login starts without one.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AsterMidBattle {
    camp_id: u32,
    difficulty_id: u32,
}

/// The mid camps changed; the seam sends their positions to the owner's world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsterMidCampsChanged {
    pub uid: Uid,
}

impl Event for AsterMidCampsChanged {}

pub(crate) fn run_exec(world: &mut World, player: Entity, activity: ActivityId, exec: AsterExec) {
    let Some(mut detail) = read_detail::<AsterDetailBin>(world, player, activity) else {
        return debug!("aster {activity:?}: no record for {exec:?}");
    };
    if detail.is_content_closed {
        return;
    }

    match exec {
        AsterExec::OpenPhase(phase) => open_phase(world, player, activity, detail, phase),
        AsterExec::CloseContent => {
            clear_mid_groups(world, player, detail.mid_refresh_id);
            world.entity_mut(player).remove::<AsterMidBattle>();
            detail.is_content_closed = true;
            write_detail(world, player, activity, &detail);
            camps_changed(world, player);
            send_info(world, player, activity);
        }
    }
}

/// Official `onSettle`'s `closeAsterContent`.
fn on_settle(world: &mut World, player: Entity, activity: ActivityId) {
    run_exec(world, player, activity, AsterExec::CloseContent);
}

/// Official `onOpenPhase`; its phase watchers are not built.
fn open_phase(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    mut detail: AsterDetailBin,
    phase: u32,
) {
    let open = match phase {
        LITTLE => &mut detail.is_little_open,
        MID => &mut detail.is_mid_open,
        LARGE => &mut detail.is_large_open,
        _ => return debug!("aster {activity:?}: no phase {phase}"),
    };
    if *open {
        return;
    }
    *open = true;
    write_detail(world, player, activity, &detail);

    match phase {
        LITTLE => {
            let info = little_info(world, player, activity, &detail);
            send_to(
                world,
                player,
                AsterLittleInfoNotify {
                    info: Some(info),
                    ..Default::default()
                },
            );
        }
        MID => send_mid_info(world, player, activity, &detail),
        _ => {
            let info = large_info(world, player, activity, &detail);
            send_to(
                world,
                player,
                AsterLargeInfoNotify {
                    info: Some(info),
                    ..Default::default()
                },
            );
        }
    }
}

/// Official `onLogin`: a battle never survives it, and the mid camps' groups load again.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    world.entity_mut(player).remove::<AsterMidBattle>();
    let Some(mut detail) = read_detail::<AsterDetailBin>(world, player, activity) else {
        return;
    };
    let mut changed = false;
    for action in met_actions(world, player, activity) {
        let CondAction::Aster(exec) = action else {
            continue;
        };
        changed |= catch_up(&mut detail, exec);
    }
    if changed {
        write_detail(world, player, activity, &detail);
    }
    if detail.is_content_closed {
        return;
    }

    if detail.is_mid_open && detail.mid_refresh_id != 0 {
        start_mid_groups(world, player, detail.mid_refresh_id);
    }
}

/// A met cond's exec skipped before it was known; the login sends no notify for it.
fn catch_up(detail: &mut AsterDetailBin, exec: AsterExec) -> bool {
    if detail.is_content_closed {
        return false;
    }
    let flag = match exec {
        AsterExec::OpenPhase(LITTLE) => &mut detail.is_little_open,
        AsterExec::OpenPhase(MID) => &mut detail.is_mid_open,
        AsterExec::OpenPhase(LARGE) => &mut detail.is_large_open,
        AsterExec::OpenPhase(_) => return false,
        AsterExec::CloseContent => &mut detail.is_content_closed,
    };

    !std::mem::replace(flag, true)
}

/// Official `checkCondIsMeet`'s `ASTER_MID_CAMP_REFRESHABLE`.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    let refreshable = NewActivityCondType::AsterMidCampRefreshable;
    if item.cond_type != TypeName::Known(refreshable) {
        return None;
    }
    let detail = read_detail::<AsterDetailBin>(world, player, activity).unwrap_or_default();

    Some(is_refreshable(world, &detail))
}

/// Official `isAsterMidCampRefreshable`: the mid open and every camp of its refresh finished.
fn is_refreshable(world: &World, detail: &AsterDetailBin) -> bool {
    if detail.is_content_closed || !detail.is_mid_open {
        return false;
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().aster.mids.get(detail.mid_refresh_id) else {
        return true;
    };

    row.camp_vec
        .iter()
        .all(|camp| detail.mid_finished_camps.contains(camp))
}

/// Official `onCompleteTalk`: the mid NPC's talk lays out a new set of camps when it may.
pub(crate) fn on_talk_finished(world: &mut World, event: &TalkFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if data.item().const_values.u32(MID_NPC_TALK) != Some(event.talk_id.0) {
        return;
    }
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Aster) else {
        return;
    };

    refresh_camps(world, player, activity);
}

/// Official `refreshAsterMidCamp`; a refusal still resends the camps.
fn refresh_camps(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<AsterDetailBin>(world, player, activity) else {
        return;
    };
    if !is_refreshable(world, &detail) {
        return camps_changed(world, player);
    }
    let data = world.resource::<GameData>().0.clone();
    let refresh_ids: Vec<u32> = data
        .activity()
        .aster
        .mids
        .iter()
        .map(|row| row.id)
        .collect();
    let Ok(count) = u32::try_from(refresh_ids.len()) else {
        return;
    };
    if count == 0 {
        return;
    }
    let at = world.resource_mut::<WorldRng>().below(count);
    let Some(&refresh_id) = usize::try_from(at).ok().and_then(|at| refresh_ids.get(at)) else {
        return;
    };

    let old = std::mem::replace(&mut detail.mid_refresh_id, refresh_id);
    detail.mid_refresh_time = now_secs(world);
    detail.mid_finished_camps.clear();
    clear_mid_groups(world, player, old);
    world.entity_mut(player).remove::<AsterMidBattle>();
    write_detail(world, player, activity, &detail);
    start_mid_groups(world, player, refresh_id);
    camps_changed(world, player);
}

fn now_secs(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.0 / 1000).unwrap_or(u32::MAX)
}

/// Official `startAsterMidGroups`: each camp's group and its battle groups.
fn start_mid_groups(world: &mut World, player: Entity, refresh_id: u32) {
    for group in mid_groups(world, refresh_id) {
        vintage::register(world, player, group);
    }
}

fn clear_mid_groups(world: &mut World, player: Entity, refresh_id: u32) {
    let groups = mid_groups(world, refresh_id);
    if !groups.is_empty() {
        vintage::unregister(world, player, groups, GroupUnload::Now);
    }
}

fn mid_groups(world: &World, refresh_id: u32) -> Vec<GroupId> {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().aster;
    let Some(row) = tables.mids.get(refresh_id) else {
        return Vec::new();
    };
    let camps = row
        .camp_vec
        .iter()
        .filter_map(|&camp| tables.mid_groups.get(camp));
    let groups = camps.flat_map(|camp| {
        let battle = camp.battle_group_vec.iter().copied();
        std::iter::once(camp.group_id).chain(battle)
    });

    groups.map(GroupId).collect()
}

fn camps_changed(world: &mut World, player: Entity) {
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, AsterMidCampsChanged { uid });
    }
}

/// Official `fillAsterMidCampInfoNotify`'s camps: the refresh's unfinished ones and their groups.
pub fn mid_camps(world: &World, player: Entity) -> Vec<(u32, GroupId)> {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Aster) else {
        return Vec::new();
    };
    let detail = read_detail::<AsterDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed || !detail.is_mid_open {
        return Vec::new();
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().aster;
    let Some(row) = tables.mids.get(detail.mid_refresh_id) else {
        return Vec::new();
    };
    let finished = &detail.mid_finished_camps;
    let open = row.camp_vec.iter().filter(|camp| !finished.contains(camp));
    // Official stops at the first camp without a groups row.
    let camps = open.map_while(|&camp| tables.mid_groups.get(camp).map(|row| (camp, row.group_id)));

    camps.map(|(camp, group)| (camp, GroupId(group))).collect()
}

/// Official `isAsterMidCampValid`: an unfinished camp of the current refresh.
fn is_camp_valid(world: &World, detail: &AsterDetailBin, camp_id: u32) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().aster.mids.get(detail.mid_refresh_id) else {
        return false;
    };

    row.camp_vec.contains(&camp_id) && !detail.mid_finished_camps.contains(&camp_id)
}

/// Official `findActivity<AsterActivity>` by the request's schedule.
pub fn holds_schedule(world: &World, player: Entity, schedule_id: u32) -> bool {
    let Some(all) = world.get::<Activities>(player) else {
        return false;
    };
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().activities;
    let aster = TypeName::Known(NewActivityType::Aster);
    let mut held = all
        .iter()
        .filter(|(_, record)| record.schedule_id.0 == schedule_id);

    held.any(|(id, _)| rows.get(id.0).is_some_and(|row| row.activity_type == aster))
}

/// Official `isPhaseOpen(2)`, the pick's first check.
pub fn is_mid_open(world: &World, player: Entity) -> bool {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Aster) else {
        return false;
    };
    let detail = read_detail::<AsterDetailBin>(world, player, activity).unwrap_or_default();

    !detail.is_content_closed && detail.is_mid_open
}

/// Official `selectAsterMidDifficulty` after the gadget lookup: the monster level to raise.
pub fn select_mid_difficulty(
    world: &mut World,
    player: Entity,
    group_id: GroupId,
    difficulty_id: u32,
) -> Result<u32, Retcode> {
    let Some((record, _)) = opening_of_type(world, player, NewActivityType::Aster) else {
        return Err(Retcode::FAIL);
    };
    let detail = read_detail::<AsterDetailBin>(world, player, record).unwrap_or_default();
    if detail.is_content_closed || !detail.is_mid_open {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let activity = data.activity();
    let camp_id = activity.aster.camp_of_group(group_id.0).unwrap_or(0);
    if !is_camp_valid(world, &detail, camp_id) {
        return Err(Retcode::FAIL);
    }
    if world.get::<AsterMidBattle>(player).is_some() {
        return Err(Retcode::ASTER_MID_PREVIOUS_BATTLE_NOT_FINISHED);
    }
    let row = activity
        .aster_mid_difficulties
        .get(difficulty_id)
        .ok_or(Retcode::FAIL)?;
    let world_level = world.get::<WorldLevel>(player).map_or(0, |level| level.0);
    if !row.world_level_vec.contains(&world_level) {
        return Err(Retcode::FAIL);
    }

    let battle = AsterMidBattle {
        camp_id,
        difficulty_id,
    };
    world.entity_mut(player).insert(battle);
    Ok(row.monster_level)
}

/// Official `onSealEnergyChargeBattleEnd`: a seal of the battle's camp ends the battle.
pub fn mid_battle_ended(world: &mut World, player: Entity, group_id: GroupId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(camp_id) = data.activity().aster.camp_of_group(group_id.0) else {
        return;
    };
    let battle = world.get::<AsterMidBattle>(player);
    if battle.is_some_and(|battle| battle.camp_id == camp_id) {
        world.entity_mut(player).remove::<AsterMidBattle>();
    }
}

/// Official `onGeneralRewardDestroy`: a valid camp's reward gone finishes the camp.
pub fn mid_reward_destroyed(world: &mut World, player: Entity, group_id: GroupId) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Aster) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(camp_id) = data.activity().aster.camp_of_group(group_id.0) else {
        return;
    };
    let Some(mut detail) = read_detail::<AsterDetailBin>(world, player, activity) else {
        return;
    };
    let open = !detail.is_content_closed && detail.is_mid_open;
    if !open || !is_camp_valid(world, &detail, camp_id) {
        return debug!("aster mid camp {camp_id} is not valid");
    }

    vintage::insert_sorted(&mut detail.mid_finished_camps, camp_id);
    write_detail(world, player, activity, &detail);
    camps_changed(world, player);
}

/// Official `onTakeGeneralReward`: a camp's reward taken counts toward the mid's collect count.
fn on_general_reward_taken(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group_id: GroupId,
    _: GadgetId,
) {
    let Some(mut detail) = read_detail::<AsterDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let camp = data.activity().aster.camp_of_group(group_id.0);
    if detail.is_content_closed || !detail.is_mid_open || camp.is_none() {
        return;
    }

    detail.mid_collect_count += 1;
    write_detail(world, player, activity, &detail);
    send_mid_info(world, player, activity, &detail);
}

fn send_mid_info(world: &mut World, player: Entity, activity: ActivityId, detail: &AsterDetailBin) {
    let info = mid_info(world, player, activity, detail);
    send_to(
        world,
        player,
        AsterMidInfoNotify {
            info: Some(info),
            ..Default::default()
        },
    );
}

fn phase_begin(world: &World, player: Entity, activity: ActivityId, phase: u32) -> u32 {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return 0;
    };
    let data = world.resource::<GameData>().0.clone();
    let open_day = data.activity().aster.phase_open_day(activity.0, phase);

    begin_secs_by_open_day(open_day, record.begin, *world.resource::<DailyRules>())
}

/// Official `AsterLittleInfo::toClient`; no stage is ever accepted here.
fn little_info(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &AsterDetailBin,
) -> AsterLittleDetailInfo {
    AsterLittleDetailInfo {
        is_open: detail.is_little_open,
        begin_time: phase_begin(world, player, activity, LITTLE),
        ..AsterLittleDetailInfo::default()
    }
}

/// Official `AsterMidInfo::toClient`: its camps go out in their own notify.
fn mid_info(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &AsterDetailBin,
) -> AsterMidDetailInfo {
    AsterMidDetailInfo {
        is_open: detail.is_mid_open,
        collect_count: detail.mid_collect_count,
        begin_time: phase_begin(world, player, activity, MID),
        ..AsterMidDetailInfo::default()
    }
}

fn large_info(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &AsterDetailBin,
) -> AsterLargeDetailInfo {
    AsterLargeDetailInfo {
        is_open: detail.is_large_open,
        begin_time: phase_begin(world, player, activity, LARGE),
        ..AsterLargeDetailInfo::default()
    }
}

/// Official `toClient`; credit and token stay 0, as nothing here adds them.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<AsterDetailBin>(world, player, activity).unwrap_or_default();
    let record = world.get::<Activities>(player)?.get(activity)?;
    let data = world.resource::<GameData>().0.clone();
    let preview = data.activity().aster.previews.get(activity.0);
    let rules = *world.resource::<DailyRules>();
    let close_day = preview.map(|row| row.activity_stay_time + 1);

    Some(Detail::AsterInfo(AsterActivityDetailInfo {
        aster_little: Some(little_info(world, player, activity, &saved)),
        aster_mid: Some(mid_info(world, player, activity, &saved)),
        aster_large: Some(large_info(world, player, activity, &saved)),
        is_content_closed: saved.is_content_closed,
        content_close_time: close_day
            .map_or(0, |day| begin_secs_by_open_day(day, record.begin, rules)),
        ..AsterActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AsterMidDifficultyRow, AsterMidGroupsRow, AsterMidRow, AsterPreviewRow, AsterStageRow,
        AsterTables, ConstValueRow, ConstValues, NewActivityRow, ResourcePack, Table,
    };
    use open_shen_types::{TalkId, UnixMillis};

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const ASTER: u32 = 2001;
    const TALK: u32 = 4_111_502;
    const CAMP_GROUP: u32 = 302_001_020;
    const BATTLE_GROUP: u32 = 302_001_058;
    const OTHER_CAMP_GROUP: u32 = 302_001_021;
    const DIFFICULTY: u32 = 2;

    fn pack() -> ResourcePack {
        pack_with(vec![1011, 1012])
    }

    /// The refresh's camps are `camp_vec`.
    fn pack_with(camp_vec: Vec<u32>) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ASTER,
            activity_type: TypeName::Known(NewActivityType::Aster),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let camp = |id, group_id, battle_group_vec| AsterMidGroupsRow {
            id,
            group_id,
            battle_group_vec,
        };
        let stage = |id, chapter_id, openday| AsterStageRow {
            id,
            activity_id: ASTER,
            chapter_id,
            openday,
        };
        tables.aster = AsterTables {
            mids: Table::from_rows("mids", vec![AsterMidRow { id: 1, camp_vec }]).unwrap(),
            mid_groups: Table::from_rows(
                "mid groups",
                vec![
                    camp(1011, CAMP_GROUP, vec![BATTLE_GROUP]),
                    camp(1012, OTHER_CAMP_GROUP, vec![]),
                ],
            )
            .unwrap(),
            previews: Table::from_rows(
                "previews",
                vec![AsterPreviewRow {
                    activity_id: ASTER,
                    activity_stay_time: 14,
                }],
            )
            .unwrap(),
            stages: Table::from_rows("stages", vec![stage(1, 1, 1), stage(2, 2, 3)]).unwrap(),
        };
        tables.aster_mid_difficulties = Table::from_rows(
            "difficulties",
            vec![AsterMidDifficultyRow {
                id: DIFFICULTY,
                monster_level: 24,
                world_level_vec: vec![1, 2],
                ..AsterMidDifficultyRow::default()
            }],
        )
        .unwrap();

        let mut items = item_tables();
        let talk = ConstValueRow {
            name: MID_NPC_TALK.to_owned(),
            value: vec![TALK.to_string()],
        };
        items.const_values = ConstValues::from_rows("const", vec![talk]).unwrap();
        let mut pack = test_pack();
        pack.set_activity(tables);
        pack.set_item(items);
        pack
    }

    fn exec(harness: &mut Harness, exec: AsterExec) {
        let player = harness.player;
        run_exec(&mut harness.world, player, ActivityId(ASTER), exec);
        harness.settle();
    }

    fn talk(harness: &mut Harness, talk_id: u32) {
        let event = TalkFinished {
            uid: UID,
            talk_id: TalkId(talk_id),
        };
        on_talk_finished(&mut harness.world, &event);
        harness.settle();
    }

    fn info(harness: &Harness) -> AsterActivityDetailInfo {
        let info = activity_info(&harness.world, harness.player, ActivityId(ASTER));
        let Some(Detail::AsterInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no aster detail");
        };
        detail
    }

    fn camps(harness: &Harness) -> Vec<u32> {
        let camps = mid_camps(&harness.world, harness.player).into_iter();
        camps.map(|(camp, _)| camp).collect()
    }

    fn registered(harness: &Harness) -> Vec<u32> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id.0).collect()
    }

    fn open_mid_with_camps() -> Harness {
        let mut harness = Harness::open_in(ASTER, pack());
        exec(&mut harness, AsterExec::OpenPhase(MID));
        talk(&mut harness, TALK);
        harness
    }

    fn select(harness: &mut Harness, group: u32, difficulty: u32) -> Result<u32, Retcode> {
        let player = harness.player;
        select_mid_difficulty(&mut harness.world, player, GroupId(group), difficulty)
    }

    #[test]
    fn the_request_schedule_must_be_an_aster_the_player_holds() {
        let harness = Harness::open_in(ASTER, pack());
        let record = harness.world.get::<Activities>(harness.player).unwrap();
        let schedule = record.get(ActivityId(ASTER)).unwrap().schedule_id.0;

        assert!(holds_schedule(&harness.world, harness.player, schedule));
        assert!(!holds_schedule(
            &harness.world,
            harness.player,
            schedule + 1
        ));
    }

    #[test]
    fn a_phase_opens_once_with_its_own_notify_and_shows_its_begin() {
        let mut harness = Harness::open_in(ASTER, pack());

        exec(&mut harness, AsterExec::OpenPhase(MID));
        exec(&mut harness, AsterExec::OpenPhase(MID));
        exec(&mut harness, AsterExec::OpenPhase(4));

        let notifies = harness.sent_of::<AsterMidInfoNotify>();
        assert_eq!(notifies.len(), 1);
        let detail = info(&harness);
        let mid = detail.aster_mid.unwrap();
        assert!(mid.is_open);
        assert!(!detail.aster_little.unwrap().is_open);
        let record = harness.world.get::<Activities>(harness.player).unwrap();
        let begin = record.get(ActivityId(ASTER)).unwrap().begin;
        let rules = *harness.world.resource::<DailyRules>();
        assert_eq!(mid.begin_time, begin_secs_by_open_day(3, begin, rules));
        assert_eq!(
            detail.content_close_time,
            begin_secs_by_open_day(15, begin, rules)
        );
    }

    #[test]
    fn the_mid_npc_talk_lays_out_camps_once_until_they_are_all_finished() {
        let mut harness = open_mid_with_camps();

        assert_eq!(camps(&harness), [1011, 1012]);
        assert_eq!(
            registered(&harness),
            [CAMP_GROUP, BATTLE_GROUP, OTHER_CAMP_GROUP]
        );
        talk(&mut harness, TALK);
        assert_eq!(registered(&harness).len(), 3);

        let player = harness.player;
        mid_reward_destroyed(&mut harness.world, player, GroupId(BATTLE_GROUP));
        assert_eq!(camps(&harness), [1012]);
        mid_reward_destroyed(&mut harness.world, player, GroupId(OTHER_CAMP_GROUP));
        assert!(camps(&harness).is_empty());
        talk(&mut harness, TALK);
        assert_eq!(camps(&harness), [1011, 1012]);
        assert_eq!(harness.caught().unregistered.len(), 1);
    }

    #[test]
    fn another_talk_or_a_closed_mid_lays_out_nothing() {
        let mut harness = Harness::open_in(ASTER, pack());

        talk(&mut harness, TALK);
        exec(&mut harness, AsterExec::OpenPhase(MID));
        talk(&mut harness, TALK + 1);

        assert!(camps(&harness).is_empty());
        assert!(registered(&harness).is_empty());
    }

    #[test]
    fn a_pick_of_an_open_camp_holds_the_battle_until_its_seal_ends() {
        let mut harness = open_mid_with_camps();
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldLevel(2));

        assert_eq!(select(&mut harness, CAMP_GROUP, DIFFICULTY), Ok(24));
        let busy = Err(Retcode::ASTER_MID_PREVIOUS_BATTLE_NOT_FINISHED);
        assert_eq!(select(&mut harness, OTHER_CAMP_GROUP, DIFFICULTY), busy);
        mid_battle_ended(&mut harness.world, player, GroupId(OTHER_CAMP_GROUP));
        assert_eq!(select(&mut harness, OTHER_CAMP_GROUP, DIFFICULTY), busy);
        mid_battle_ended(&mut harness.world, player, GroupId(BATTLE_GROUP));
        assert_eq!(select(&mut harness, OTHER_CAMP_GROUP, DIFFICULTY), Ok(24));
    }

    #[test]
    fn a_pick_needs_the_open_mid_a_valid_camp_a_row_and_the_world_level() {
        let mut harness = Harness::open_in(ASTER, pack());
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldLevel(3));
        assert_eq!(
            select(&mut harness, CAMP_GROUP, DIFFICULTY),
            Err(Retcode::FAIL)
        );

        exec(&mut harness, AsterExec::OpenPhase(MID));
        talk(&mut harness, TALK);
        assert_eq!(
            select(&mut harness, 302_001_099, DIFFICULTY),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            select(&mut harness, CAMP_GROUP, DIFFICULTY + 1),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            select(&mut harness, CAMP_GROUP, DIFFICULTY),
            Err(Retcode::FAIL)
        );
        mid_reward_destroyed(&mut harness.world, player, GroupId(CAMP_GROUP));
        harness.world.entity_mut(player).insert(WorldLevel(1));
        assert_eq!(
            select(&mut harness, CAMP_GROUP, DIFFICULTY),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_camp_listed_after_one_without_groups_is_still_valid() {
        let mut harness = Harness::open_in(ASTER, pack_with(vec![1010, 1011, 1012]));
        exec(&mut harness, AsterExec::OpenPhase(MID));
        talk(&mut harness, TALK);
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldLevel(2));

        let picked = select(&mut harness, CAMP_GROUP, DIFFICULTY);

        assert!(camps(&harness).is_empty());
        assert_eq!(picked, Ok(24));
    }

    #[test]
    fn a_settle_closes_the_content_unloading_the_camps_and_the_battle() {
        let mut harness = open_mid_with_camps();
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldLevel(2));
        select(&mut harness, CAMP_GROUP, DIFFICULTY).unwrap();

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));

        let unloaded = &harness.caught().unregistered;
        assert_eq!(unloaded.len(), 1);
        assert_eq!(unloaded[0].groups.len(), 3);
        assert!(harness.world.get::<AsterMidBattle>(player).is_none());
        let saved = read_detail::<AsterDetailBin>(&harness.world, player, ActivityId(ASTER));
        assert!(saved.unwrap().is_content_closed);
    }

    #[test]
    fn a_camp_reward_taken_counts_toward_the_collect_count() {
        let mut harness = open_mid_with_camps();
        let player = harness.player;

        let take = |harness: &mut Harness, group| {
            let activity = ActivityId(ASTER);
            on_general_reward_taken(
                &mut harness.world,
                player,
                activity,
                GroupId(group),
                GadgetId(70_360_001),
            );
        };
        take(&mut harness, CAMP_GROUP);
        take(&mut harness, 133_001_001);

        assert_eq!(info(&harness).aster_mid.unwrap().collect_count, 1);
        assert_eq!(harness.sent_of::<AsterMidInfoNotify>().len(), 2);
    }

    #[test]
    fn the_content_close_unloads_the_camps_and_keeps_every_phase_shut() {
        let mut harness = open_mid_with_camps();

        exec(&mut harness, AsterExec::CloseContent);
        exec(&mut harness, AsterExec::OpenPhase(LARGE));

        let unloaded = &harness.caught().unregistered;
        assert_eq!(unloaded.len(), 1);
        assert_eq!(unloaded[0].groups.len(), 3);
        assert!(camps(&harness).is_empty());
        let detail = info(&harness);
        assert!(detail.is_content_closed);
        assert!(!detail.aster_large.unwrap().is_open);
        assert!(!is_mid_open(&harness.world, harness.player));
    }

    #[test]
    fn a_login_drops_the_battle_and_loads_the_camps_again() {
        let mut harness = open_mid_with_camps();
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldLevel(1));
        select(&mut harness, CAMP_GROUP, DIFFICULTY).unwrap();

        on_login(&mut harness.world, player, ActivityId(ASTER));
        harness.settle();

        assert!(harness.world.get::<AsterMidBattle>(player).is_none());
        assert_eq!(registered(&harness).len(), 6);
    }

    #[test]
    fn the_refreshable_cond_holds_before_any_camp_and_once_all_are_finished() {
        let mut harness = Harness::open_in(ASTER, pack());
        let player = harness.player;
        let refreshable = |harness: &Harness| {
            let saved = read_detail::<AsterDetailBin>(&harness.world, player, ActivityId(ASTER));
            is_refreshable(&harness.world, &saved.unwrap_or_default())
        };
        assert!(!refreshable(&harness));

        exec(&mut harness, AsterExec::OpenPhase(MID));
        assert!(refreshable(&harness));
        talk(&mut harness, TALK);
        assert!(!refreshable(&harness));
        mid_reward_destroyed(&mut harness.world, player, GroupId(CAMP_GROUP));
        mid_reward_destroyed(&mut harness.world, player, GroupId(OTHER_CAMP_GROUP));
        assert!(refreshable(&harness));
    }
}
