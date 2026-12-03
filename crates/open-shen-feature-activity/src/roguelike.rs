//! Official `RoguelikeDungeonActivity`: stages, runes, shikigami, coins and the detail.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_core::item::{self, ActionReason, Cost, RoguelikeCoin};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, EquipRoguelikeRuneReq, EquipRoguelikeRuneRsp, RogueAvatarInfo,
    RogueShowAvatarTeamInfo, RogueStageInfo, RoguelikeDungeonActivityDetailInfo,
    RoguelikeRuneRecord, RoguelikeShikigamiRecord, UpgradeRoguelikeShikigamiReq,
    UpgradeRoguelikeShikigamiRsp,
};
use open_shen_resources::{
    NewActivityActionType, NewActivityType, RogueStageRow, ShikigamiUnlockCond,
    ShikigamiUnlockType, WatcherTriggerType, reward,
};
use open_shen_types::{Guid, ItemCount, ItemId, ItemLimitType, LifeState, Retcode, RewardId};
use tracing::{debug, warn};

use crate::calendar::schedule_day_index;
use crate::cond_exec::{CondAction, met_actions};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::{send_coin_info, send_info};
use crate::kind::ActivityKind;
use crate::proto::{RoguelikeDetailBin, RoguelikeStageBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::roguelike_run::{InRoguelikeLevel, SNAPSHOT, revise_level};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_login,
    on_exec,
    detail,
    coins,
    lends: Some(SNAPSHOT),
    ..ActivityKind::base(NewActivityType::RoguelikeDungeon)
};

/// Official `MAX_EQUIPPED_RUNE_SIZE`.
const MAX_EQUIPPED_RUNES: usize = 3;

/// Official `ITEM_VIRTUAL_ROGUELIKE_COIN_A` to `_C`; B pays the shikigami, C is capped per stage.
pub(crate) const COIN_A: u32 = 132;
const COIN_B: u32 = 133;
const COIN_C: u32 = 134;

fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    unlock_default_runes(world, player, activity);
    send_info(world, player, activity);
}

fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    unlock_default_runes(world, player, activity);
    catch_up(world, player, activity);
}

/// A record whose conds were met before their execs were known opens and closes what they name.
fn catch_up(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let stages = &data.activity().roguelike.stages;

    let mut changed = false;
    for action in met_actions(world, player, activity) {
        match action {
            CondAction::OpenRoguelikeStage(stage_id) if stages.contains(stage_id) => {
                if let Err(at) = detail.open_stages.binary_search(&stage_id) {
                    detail.open_stages.insert(at, stage_id);
                    changed = true;
                }
            }
            CondAction::Kind(NewActivityActionType::CloseRoguelikeDungeonContent) => {
                changed |= !detail.is_content_closed;
                detail.is_content_closed = true;
            }
            _ => {}
        }
    }

    if changed {
        write_detail(world, player, activity, &detail);
    }
}

/// Official `execAction`'s `CLOSE_ROGUELIKE_DUNGEON_CONTENT`: its own flag, the info every time.
fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    if action != NewActivityActionType::CloseRoguelikeDungeonContent {
        return false;
    }

    if let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) {
        detail.is_content_closed = true;
        write_detail(world, player, activity, &detail);
        send_info(world, player, activity);
    }
    true
}

/// Official `updateUnlockRuneVec` with `getDefaultUnlockRuneVec`, at the start and each login.
fn unlock_default_runes(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let defaults = data.activity().roguelike.default_runes().into_iter();
    let locked: Vec<u32> = defaults
        .filter(|rune| detail.runes.binary_search(rune).is_err())
        .collect();
    if locked.is_empty() {
        return;
    }

    detail.runes.extend(locked);
    detail.runes.sort_unstable();
    write_detail(world, player, activity, &detail);
}

/// Official `execAction`'s `OPEN_ROGUELIKE_DUNGEON_STAGE`: a stage with a row, then the info.
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage_id: u32) {
    let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if !data.activity().roguelike.stages.contains(stage_id) {
        return debug!("roguelike {activity:?}: no stage {stage_id} to open");
    }
    let Err(at) = detail.open_stages.binary_search(&stage_id) else {
        return;
    };

    detail.open_stages.insert(at, stage_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `equipRoguelikeRune`, refused inside a level but not for a left run (agent pick).
pub fn equip_runes(world: &mut World, player: Entity, runes: &[u32]) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::RoguelikeDungeon)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED);
    }
    if world.get::<InRoguelikeLevel>(player).is_some() {
        return Err(Retcode::ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS);
    }
    if runes.len() > MAX_EQUIPPED_RUNES {
        return Err(Retcode::FAIL);
    }
    let mut picked = BTreeSet::new();
    let unlocked = |rune: &u32| detail.runes.binary_search(rune).is_ok();
    if !runes
        .iter()
        .all(|&rune| unlocked(&rune) && picked.insert(rune))
    {
        return Err(Retcode::FAIL);
    }

    detail.equipped_runes = runes.to_vec();
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Ok(())
}

/// Official `onEquipRoguelikeRuneReq`; the 7.2 client has no command id for it.
pub(crate) fn on_equip_rune(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EquipRoguelikeRuneReq,
) -> EquipRoguelikeRuneRsp {
    let equipped = equip_runes(world, ctx.player, &req.rune_list);
    if let Err(retcode) = equipped {
        debug!("{} cannot equip roguelike runes: {retcode:?}", ctx.uid);
    }

    EquipRoguelikeRuneRsp {
        retcode: equipped.err().unwrap_or(Retcode::SUCC).0,
        rune_list: if equipped.is_ok() {
            req.rune_list
        } else {
            Vec::new()
        },
        ..EquipRoguelikeRuneRsp::default()
    }
}

/// Official `upgradeRoguelikeShikigami` by one level; the reply carries the new level.
pub fn upgrade_shikigami(
    world: &mut World,
    player: Entity,
    group_id: u32,
    level: u32,
) -> Result<u32, Retcode> {
    let (activity, schedule) = opening_of_type(world, player, NewActivityType::RoguelikeDungeon)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED);
    }
    if world.get::<InRoguelikeLevel>(player).is_some() {
        return Err(Retcode::ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let held = detail.shikigami.get(&group_id).copied().unwrap_or(0);
    if level == 0 || level > tables.shikigami_max_level(group_id) || level != held + 1 {
        return Err(Retcode::FAIL);
    }
    let row = tables
        .shikigami_level(group_id, level)
        .ok_or(Retcode::FAIL)?;
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let met = |cond: &ShikigamiUnlockCond| unlock_cond_met(&detail, day, cond);
    if !row.unlock_cond.iter().all(met) || row.cost_item_count == 0 {
        return Err(Retcode::FAIL);
    }

    pay_shikigami(world, player, row.cost_item_id, row.cost_item_count)?;
    // The coin spend wrote the detail; the copy from before it would undo the payment.
    let mut detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    detail.shikigami.insert(group_id, level);
    write_detail(world, player, activity, &detail);

    let kind = WatcherTriggerType::RogueShikigamiUpgrade;
    watcher::report_with(world, player, kind, &(group_id, level), shikigami_step);
    send_info(world, player, activity);
    Ok(level)
}

/// Official `RogueShikigamiUpgradeWatcher`: `tryCorrectProgress` to the level of group p0.
fn shikigami_step(config: &WatcherConfig, &(group_id, level): &(u32, u32)) -> Option<Step> {
    (config.param(0) == Some(group_id)).then_some(Step::Set(level))
}

/// Official `onUpgradeRoguelikeShikigamiReq`: group and level only on success; 7.2 has no id.
pub(crate) fn on_upgrade_shikigami(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UpgradeRoguelikeShikigamiReq,
) -> UpgradeRoguelikeShikigamiRsp {
    let group_id = req.shikigami_group_id;
    match upgrade_shikigami(world, ctx.player, group_id, req.upgrade_level) {
        Ok(cur_level) => UpgradeRoguelikeShikigamiRsp {
            cur_level,
            shikigami_group_id: group_id,
            ..UpgradeRoguelikeShikigamiRsp::default()
        },
        Err(retcode) => {
            debug!(
                "{} cannot upgrade shikigami {group_id}: {retcode:?}",
                ctx.uid
            );
            UpgradeRoguelikeShikigamiRsp {
                retcode: retcode.0,
                ..UpgradeRoguelikeShikigamiRsp::default()
            }
        }
    }
}

/// Official `checkShikigamiUnlockCondMeet` for one cond; a padding entry always holds.
fn unlock_cond_met(detail: &RoguelikeDetailBin, day: u32, cond: &ShikigamiUnlockCond) -> bool {
    let number = |param: &str| param.trim().parse::<u32>().ok();
    match cond.cond_type {
        ShikigamiUnlockType::None => true,
        ShikigamiUnlockType::ActivityDay => number(&cond.param).is_some_and(|need| day >= need),
        ShikigamiUnlockType::RoguelikeStage => number(&cond.param).is_some_and(|stage_id| {
            let mut stages = detail.stages.iter();
            stages.any(|stage| stage.stage_id == stage_id && stage.is_passed)
        }),
        ShikigamiUnlockType::Shikigami => {
            let parts: Option<Vec<u32>> = cond.param.split(',').map(number).collect();
            let Some([group_id, level, ..]) = parts.as_deref() else {
                return false;
            };
            detail
                .shikigami
                .get(group_id)
                .is_some_and(|held| held >= level)
        }
    }
}

/// Official `checkSubItem` and `subItem` of the level's cost.
fn pay_shikigami(
    world: &mut World,
    player: Entity,
    item_id: u32,
    count: u32,
) -> Result<(), Retcode> {
    let cost = Cost(vec![ItemCount {
        item: ItemId(item_id),
        count,
    }]);
    let reason = ActionReasonType::ROGUE_UPGRADE_SHIKIGAMI;
    let token = item::check_cost(world, player, &cost, reason).map_err(|code| Retcode(code.0))?;
    item::pay(world, token);
    Ok(())
}

/// Official `takeStageFirstPassReward`: an open, passed stage's reward, once; 7.2 has no id.
pub fn take_first_pass_reward(
    world: &mut World,
    player: Entity,
    stage_id: u32,
) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::RoguelikeDungeon)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    if detail.open_stages.binary_search(&stage_id).is_err() {
        return Err(Retcode::FAIL);
    }
    let stage = detail
        .stages
        .iter_mut()
        .find(|bin| bin.stage_id == stage_id);
    let stage = stage.filter(|bin| bin.is_passed);
    let stage = stage.ok_or(Retcode::ROGUELIKE_STAGE_NOT_FINISHED)?;
    if stage.is_taken_reward {
        return Err(Retcode::ROGUELIKE_STAGE_FIRST_PASS_REWARD_HAS_TAKEN);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().roguelike.stages.get(stage_id);
    let row = row.ok_or(Retcode::FAIL)?;

    let items = reward::items(&data, RewardId(row.first_pass_reward_id)).map_err(|error| {
        warn!("roguelike stage {stage_id} reward refused, it does not resolve: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::ROGUE_TAKE_FIRST_PASS_REWARD,
        ItemLimitType::ACTIVITY_ROGUELIKE_DUNGEON,
    );
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    stage.is_taken_reward = true;
    // Written before the grant, whose coins write the detail on their own.
    write_detail(world, player, activity, &detail);
    item::grant(world, player, &items, reason);
    send_info(world, player, activity);

    Ok(())
}

/// Official `checkSubActivityCoin`; `ACTIVITY_CLOSE` with none open, as `checkSubItemBatch`.
pub(crate) fn check_coin(
    world: &World,
    player: Entity,
    coin: RoguelikeCoin,
    count: u32,
) -> Result<(), Retcode> {
    let held = held_coin(world, player, coin).ok_or(Retcode::ACTIVITY_CLOSE)?;
    if held < count {
        return Err(match coin {
            RoguelikeCoin::A => Retcode::ROGUELIKE_COIN_A_NOT_ENOUGH,
            RoguelikeCoin::B => Retcode::ROGUELIKE_COIN_B_NOT_ENOUGH,
            RoguelikeCoin::C => Retcode::ROGUELIKE_COIN_C_NOT_ENOUGH,
        });
    }

    Ok(())
}

/// Official `getActivityCoin`, `None` while no roguelike is open.
pub(crate) fn held_coin(world: &World, player: Entity, coin: RoguelikeCoin) -> Option<u32> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::RoguelikeDungeon)?;
    let mut saved = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();

    Some(*coin_field(&mut saved, coin))
}

/// Official `addActivityCoin`, as player-core's `grant` runs it; false when none was added.
pub(crate) fn add_coin(world: &mut World, player: Entity, coin: RoguelikeCoin, count: u32) -> bool {
    let opening = opening_of_type(world, player, NewActivityType::RoguelikeDungeon);
    let Some((activity, _)) = opening else {
        return false;
    };
    let mut saved = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    let held = coin_field(&mut saved, coin);
    let Some(added) = held.checked_add(count) else {
        return false;
    };
    *held = added;
    write_detail(world, player, activity, &saved);

    send_coin_info(world, player, activity);

    true
}

/// Official `subActivityCoin`, run by player-core's `pay` once `check_coin` passed.
pub(crate) fn spend_coin(world: &mut World, player: Entity, coin: RoguelikeCoin, count: u32) {
    let opening = opening_of_type(world, player, NewActivityType::RoguelikeDungeon);
    let Some((activity, _)) = opening else {
        let item = coin.item_id();
        return warn!("{count} of roguelike coin {item} paid with no roguelike open");
    };
    let mut saved = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    let held = coin_field(&mut saved, coin);
    *held = held.saturating_sub(count);
    write_detail(world, player, activity, &saved);

    send_coin_info(world, player, activity);
}

fn coin_field(detail: &mut RoguelikeDetailBin, coin: RoguelikeCoin) -> &mut u32 {
    match coin {
        RoguelikeCoin::A => &mut detail.coin_a,
        RoguelikeCoin::B => &mut detail.coin_b,
        RoguelikeCoin::C => &mut detail.coin_c,
    }
}

/// Official `fillActivityCoinInfo`: coins A, B and C, A emptied when a run starts or ends.
fn coins(world: &World, player: Entity, activity: ActivityId) -> BTreeMap<u32, u32> {
    let saved = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    BTreeMap::from([
        (COIN_A, saved.coin_a),
        (COIN_B, saved.coin_b),
        (COIN_C, saved.coin_c),
    ])
}

/// Official `toClient`; a stage in combat adds its team, level and rune counts.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<RoguelikeDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = |row: &RogueStageRow| {
        let bin = saved.stages.iter().find(|bin| bin.stage_id == row.stage_id);
        let mut info = bin.map(stage_info).unwrap_or_default();
        if let Some(bin) = bin.filter(|bin| bin.is_in_combat) {
            info.avatar_team = Some(team_info(world, player, bin));
        }
        info.stage_id = row.stage_id;
        info.is_open = saved.open_stages.binary_search(&row.stage_id).is_ok();
        let level = revise_level(&data, row.revise_level_id, record.start_world_level);
        info.revise_monster_level = level.unwrap_or(0);
        info
    };
    let shikigami = |(&id, &level): (&u32, &u32)| RoguelikeShikigamiRecord {
        id,
        level,
        ..RoguelikeShikigamiRecord::default()
    };
    let close_day = tables.content_days(activity.0) + 1;
    let rules = *world.resource::<DailyRules>();

    Some(Detail::RoguelikeDungeonInfo(
        RoguelikeDungeonActivityDetailInfo {
            stage_list: tables.stages.iter().map(stage).collect(),
            shikigami_list: saved.shikigami.iter().map(shikigami).collect(),
            is_content_closed: saved.is_content_closed,
            content_close_time: begin_secs_by_open_day(close_day, record.begin, rules),
            rune_list: saved.runes,
            equipped_rune_list: saved.equipped_runes,
            ..RoguelikeDungeonActivityDetailInfo::default()
        },
    ))
}

/// Official `RogueStageData::toClient`, with the level and rune counts of a run.
fn stage_info(bin: &RoguelikeStageBin) -> RogueStageInfo {
    let rune = |rune: &crate::proto::RoguelikeRuneCountBin| RoguelikeRuneRecord {
        rune_id: rune.rune_id,
        left_count: rune.left_count,
        max_count: rune.max_count,
        ..RoguelikeRuneRecord::default()
    };
    let mut info = RogueStageInfo {
        coin_c_num: bin.coin_c_num,
        max_passed_level: bin.max_passed_level,
        is_in_combat: bin.is_in_combat,
        is_passed: bin.is_passed,
        is_explored: bin.is_explored,
        cached_coin_b_num: bin.cached_coin_b_num,
        cached_coin_c_num: bin.cached_coin_c_num,
        is_taken_reward: bin.is_taken_reward,
        ..RogueStageInfo::default()
    };
    if bin.is_in_combat {
        info.cur_level = bin.cur_level;
        info.rune_record_list = bin.runes.iter().map(rune).collect();
    }

    info
}

/// Official `teamToClient`; a mirror not yet made reads as alive.
fn team_info(world: &World, player: Entity, bin: &RoguelikeStageBin) -> RogueShowAvatarTeamInfo {
    let member = |guid: u64, is_onstage: bool| {
        let formal = avatar::by_guid(world, player, Guid(guid))?;
        let avatar_id = world.get::<Avatar>(formal)?.avatar_id;
        let mirror =
            avatar::mirror::mirror_of(world, player, Guid(guid), crate::roguelike_run::SNAPSHOT);
        let mirror = mirror.and_then(|mirror| avatar::mirror::by_guid(world, player, mirror));
        let is_alive =
            mirror.is_none_or(|mirror| avatar::life_state(world, mirror) == LifeState::Alive);
        Some(RogueAvatarInfo {
            avatar_id: avatar_id.0,
            is_alive,
            is_onstage,
            ..RogueAvatarInfo::default()
        })
    };
    let onstage = bin
        .onstage_guids
        .iter()
        .filter_map(|&guid| member(guid, true));
    let backstage = bin
        .backstage_guids
        .iter()
        .filter_map(|&guid| member(guid, false));

    RogueShowAvatarTeamInfo {
        avatar_list: onstage.chain(backstage).collect(),
        ..RogueShowAvatarTeamInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::mirror::{self, MirrorAvatar};
    use open_shen_player_core::basic::guid::next_guid;
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityEntryRow, ActivityTables, DropTables, NewActivityRow, ResourcePack, RewardRow,
        RogueStageRow, RoguelikeRuneRow, RoguelikeShikigamiRow, RoguelikeTables, Table,
        TriggerConfig, TypeName,
    };

    use open_shen_types::UnixMillis;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const ROGUELIKE: u32 = 2008;
    const CONTENT_DAYS: u32 = 18;

    fn pack() -> ResourcePack {
        pack_with(|_| {})
    }

    fn pack_with(edit: impl FnOnce(&mut ActivityTables)) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ROGUELIKE,
            activity_type: TypeName::Known(NewActivityType::RoguelikeDungeon),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let rune = |id, is_default_unlock| RoguelikeRuneRow {
            id,
            is_default_unlock,
            default_use_count: 3,
        };
        let stage = |stage_id| RogueStageRow {
            stage_id,
            first_pass_reward_id: FIVE_GEMS.0,
            ..RogueStageRow::default()
        };
        let stages = vec![stage(1), stage(2)];
        let runes = vec![
            rune(101, true),
            rune(102, true),
            rune(103, true),
            rune(104, true),
            rune(201, false),
        ];
        let entry = ActivityEntryRow {
            id: ROGUELIKE,
            duration: CONTENT_DAYS,
        };
        tables.roguelike = RoguelikeTables {
            stages: Table::from_rows("stages", stages).unwrap(),
            runes: Table::from_rows("runes", runes).unwrap(),
            entries: Table::from_rows("entries", vec![entry]).unwrap(),
            ..RoguelikeTables::default()
        };
        edit(&mut tables);

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn roguelike_detail(harness: &Harness) -> RoguelikeDungeonActivityDetailInfo {
        let info = activity_info(&harness.world, harness.player, ActivityId(ROGUELIKE));
        let Some(Detail::RoguelikeDungeonInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no roguelike detail");
        };
        detail
    }

    fn open(harness: &mut Harness, stage_id: u32) {
        let player = harness.player;
        open_stage(&mut harness.world, player, ActivityId(ROGUELIKE), stage_id);
    }

    fn equip(harness: &mut Harness, runes: &[u32]) -> Result<(), Retcode> {
        let player = harness.player;
        equip_runes(&mut harness.world, player, runes)
    }

    fn close_content(harness: &mut Harness) -> bool {
        let player = harness.player;
        let close = NewActivityActionType::CloseRoguelikeDungeonContent;
        on_exec(&mut harness.world, player, ActivityId(ROGUELIKE), close)
    }

    #[test]
    fn the_start_unlocks_the_default_runes_and_the_detail_lists_every_stage() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        let detail = roguelike_detail(&harness);
        assert_eq!(detail.rune_list, [101, 102, 103, 104]);
        assert!(detail.equipped_rune_list.is_empty());
        assert!(detail.shikigami_list.is_empty());
        let stages: Vec<(u32, bool)> = detail
            .stage_list
            .iter()
            .map(|s| (s.stage_id, s.is_open))
            .collect();
        assert_eq!(stages, [(1, false), (2, false)]);
        assert!(!detail.is_content_closed);
        let rules = *harness.world.resource::<DailyRules>();
        let close = begin_secs_by_open_day(CONTENT_DAYS + 1, BEGIN, rules);
        assert_eq!(detail.content_close_time, close);

        harness.relog();
        assert_eq!(roguelike_detail(&harness).rune_list, [101, 102, 103, 104]);
    }

    #[test]
    fn the_open_exec_opens_a_stage_with_a_row_and_sends_the_info() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        open(&mut harness, 404);
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        open(&mut harness, 2);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);

        let detail = roguelike_detail(&harness);
        let open: Vec<bool> = detail.stage_list.iter().map(|s| s.is_open).collect();
        assert_eq!(open, [false, true]);
    }

    #[test]
    fn up_to_three_unlocked_distinct_runes_are_equipped_in_order() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        assert_eq!(equip(&mut harness, &[103, 101]), Ok(()));
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        assert_eq!(roguelike_detail(&harness).equipped_rune_list, [103, 101]);

        assert_eq!(
            equip(&mut harness, &[101, 102, 103, 104]),
            Err(Retcode::FAIL)
        );
        assert_eq!(equip(&mut harness, &[101, 201]), Err(Retcode::FAIL));
        assert_eq!(equip(&mut harness, &[102, 102]), Err(Retcode::FAIL));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert_eq!(roguelike_detail(&harness).equipped_rune_list, [103, 101]);

        assert_eq!(equip(&mut harness, &[]), Ok(()));
        assert!(roguelike_detail(&harness).equipped_rune_list.is_empty());
    }

    #[test]
    fn equipping_needs_the_opening_activity_and_its_open_content() {
        let mut closed = Harness::new();
        assert_eq!(equip(&mut closed, &[101]), Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::open_in(ROGUELIKE, pack());
        assert!(close_content(&mut harness));
        let refused = equip(&mut harness, &[101]);
        assert_eq!(refused, Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED));
        assert!(roguelike_detail(&harness).is_content_closed);
    }

    #[test]
    fn the_close_exec_sets_its_own_flag_and_resends_the_info_each_time() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        assert!(close_content(&mut harness));
        assert!(close_content(&mut harness));

        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 2);
        let info = activity_info(&harness.world, harness.player, ActivityId(ROGUELIKE)).unwrap();
        assert!(!info.is_common_content_closed);
        assert!(roguelike_detail(&harness).is_content_closed);
        let other = NewActivityActionType::CloseChessContent;
        let player = harness.player;
        assert!(!on_exec(
            &mut harness.world,
            player,
            ActivityId(ROGUELIKE),
            other
        ));
    }

    #[test]
    fn a_record_whose_stage_and_close_execs_were_skipped_catches_up_on_login() {
        let stage_two = cond_exec(NewActivityActionType::OpenRoguelikeDungeonStage, 2, None);
        let close = kind_exec(NewActivityActionType::CloseRoguelikeDungeonContent);
        let pack = pack_with(|tables| {
            add_day_one_cond(tables, ROGUELIKE, 2_008_001, vec![stage_two, close]);
        });
        let mut harness = Harness::open_in(ROGUELIKE, pack);
        let live = roguelike_detail(&harness);
        let as_skipped_execs = |world: &mut World, player: Entity| {
            let activity = ActivityId(ROGUELIKE);
            let mut detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap();
            detail.open_stages.clear();
            detail.is_content_closed = false;
            write_detail(world, player, activity, &detail);
        };

        harness.relog_with(as_skipped_execs);

        let caught_up = roguelike_detail(&harness);
        for detail in [live, caught_up] {
            let open: Vec<bool> = detail.stage_list.iter().map(|s| s.is_open).collect();
            assert_eq!(open, [false, true]);
            assert!(detail.is_content_closed);
        }
    }

    fn shikigami_pack() -> ResourcePack {
        shikigami_pack_costing(COIN_B)
    }

    fn shikigami_pack_costing(cost_item_id: u32) -> ResourcePack {
        let cond = |cond_type, param: &str| ShikigamiUnlockCond {
            cond_type,
            param: param.into(),
        };
        let row = |sequence_id, group_id, level, unlock_cond| RoguelikeShikigamiRow {
            sequence_id,
            group_id,
            level,
            cost_item_id,
            cost_item_count: 100,
            unlock_cond,
        };
        let day_one = || cond(ShikigamiUnlockType::ActivityDay, "1");
        let padding = || cond(ShikigamiUnlockType::None, "");
        let rows = vec![
            row(1, 1, 0, vec![day_one(), padding()]),
            row(2, 1, 1, vec![day_one(), padding()]),
            row(
                3,
                1,
                2,
                vec![day_one(), cond(ShikigamiUnlockType::RoguelikeStage, "1")],
            ),
            row(4, 2, 1, vec![cond(ShikigamiUnlockType::Shikigami, "1,2")]),
            row(5, 3, 1, vec![cond(ShikigamiUnlockType::ActivityDay, "2")]),
        ];
        pack_with(|tables| {
            tables.roguelike.shikigami = Table::from_rows("shikigami", rows).unwrap()
        })
    }

    fn edit_detail(harness: &mut Harness, edit: impl FnOnce(&mut RoguelikeDetailBin)) {
        let (player, activity) = (harness.player, ActivityId(ROGUELIKE));
        let mut detail =
            read_detail::<RoguelikeDetailBin>(&harness.world, player, activity).unwrap();
        edit(&mut detail);
        write_detail(&mut harness.world, player, activity, &detail);
    }

    fn upgrade(harness: &mut Harness, group_id: u32, level: u32) -> Result<u32, Retcode> {
        let player = harness.player;
        upgrade_shikigami(&mut harness.world, player, group_id, level)
    }

    fn passed_stage_one(detail: &mut RoguelikeDetailBin) {
        detail.stages = vec![RoguelikeStageBin {
            stage_id: 1,
            is_passed: true,
            ..RoguelikeStageBin::default()
        }];
    }

    #[test]
    fn a_shikigami_levels_up_one_level_at_a_time_paying_coin_b() {
        let mut harness = Harness::open_in(ROGUELIKE, shikigami_pack());

        assert_eq!(upgrade(&mut harness, 1, 2), Err(Retcode::FAIL));
        assert_eq!(upgrade(&mut harness, 1, 0), Err(Retcode::FAIL));
        assert_eq!(
            upgrade(&mut harness, 1, 1),
            Err(Retcode::ROGUELIKE_COIN_B_NOT_ENOUGH)
        );
        edit_detail(&mut harness, |detail| detail.coin_b = 150);
        assert_eq!(upgrade(&mut harness, 1, 1), Ok(1));
        let sent = harness.sent();
        let of = |kind| sent.iter().filter(|packet| packet.kind() == kind).count();
        assert_eq!(of(MessageKind::ActivityInfoNotify), 1);
        assert_eq!(of(MessageKind::ActivityCoinInfoNotify), 1);

        let detail = roguelike_detail(&harness);
        let levels: Vec<(u32, u32)> = detail
            .shikigami_list
            .iter()
            .map(|s| (s.id, s.level))
            .collect();
        assert_eq!(levels, [(1, 1)]);
        let held = coins(&harness.world, harness.player, ActivityId(ROGUELIKE));
        assert_eq!(
            held,
            BTreeMap::from([(COIN_A, 0), (COIN_B, 50), (COIN_C, 0)])
        );
    }

    #[test]
    fn a_shikigami_upgrade_costing_coin_a_pays_it() {
        let mut harness = Harness::open_in(ROGUELIKE, shikigami_pack_costing(COIN_A));
        edit_detail(&mut harness, |detail| detail.coin_a = 150);

        assert_eq!(upgrade(&mut harness, 1, 1), Ok(1));

        let held = coins(&harness.world, harness.player, ActivityId(ROGUELIKE));
        assert_eq!(
            held,
            BTreeMap::from([(COIN_A, 50), (COIN_B, 0), (COIN_C, 0)])
        );
    }

    #[test]
    fn a_shikigami_upgrade_sets_its_groups_watchers_to_the_new_level() {
        let mut harness = Harness::open_in(ROGUELIKE, shikigami_pack());
        edit_detail(&mut harness, |detail| {
            detail.coin_b = 1000;
            detail.shikigami.insert(1, 1);
        });
        edit_detail(&mut harness, passed_stage_one);
        let watch = |harness: &mut Harness, id: u32, group: &str| {
            let mut trigger = TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::RogueShikigamiUpgrade),
                params: Default::default(),
            };
            trigger.params[0] = group.into();
            let id = WatcherId::new(WatcherKind::Activity, id);
            let config = WatcherConfig::new(&trigger, 10);
            watcher::add(&mut harness.world, harness.player, id, &config);
            id
        };
        let own = watch(&mut harness, 1, "1");
        let other = watch(&mut harness, 2, "2");

        assert_eq!(upgrade(&mut harness, 1, 2), Ok(2));

        let cur = |id| watcher::progress(&harness.world, harness.player, id).map(|p| p.cur);
        assert_eq!((cur(own), cur(other)), (Some(2), Some(0)));
    }

    #[test]
    fn a_shikigami_level_waits_on_its_stage_group_and_day_conds() {
        let mut harness = Harness::open_in(ROGUELIKE, shikigami_pack());
        edit_detail(&mut harness, |detail| {
            detail.coin_b = 1000;
            detail.shikigami.insert(1, 1);
        });

        assert_eq!(upgrade(&mut harness, 1, 2), Err(Retcode::FAIL));
        assert_eq!(upgrade(&mut harness, 2, 1), Err(Retcode::FAIL));
        assert_eq!(upgrade(&mut harness, 3, 1), Err(Retcode::FAIL));
        edit_detail(&mut harness, passed_stage_one);
        assert_eq!(upgrade(&mut harness, 1, 2), Ok(2));
        assert_eq!(upgrade(&mut harness, 1, 3), Err(Retcode::FAIL));
        assert_eq!(upgrade(&mut harness, 2, 1), Ok(1));
        harness.advance_to(UnixMillis(NOW.0 + DAY_MS));
        assert_eq!(upgrade(&mut harness, 3, 1), Ok(1));
    }

    #[test]
    fn only_a_player_inside_a_level_is_refused_the_shikigami_and_the_rune_equip() {
        let mut harness = Harness::open_in(ROGUELIKE, shikigami_pack());
        edit_detail(&mut harness, |detail| {
            detail.coin_b = 1000;
            detail.stages = vec![RoguelikeStageBin {
                stage_id: 1,
                is_in_combat: true,
                has_temp_leaved: true,
                cur_level: 1,
                ..RoguelikeStageBin::default()
            }];
        });

        assert_eq!(upgrade(&mut harness, 1, 1), Ok(1));
        assert_eq!(equip(&mut harness, &[101]), Ok(()));
        let player = harness.player;
        harness.world.entity_mut(player).insert(InRoguelikeLevel);

        let busy = Err(Retcode::ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS);
        assert_eq!(upgrade(&mut harness, 1, 2), busy);
        assert_eq!(
            equip(&mut harness, &[102]),
            Err(Retcode::ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS)
        );
        let stage = &roguelike_detail(&harness).stage_list[0];
        assert!(stage.is_in_combat);
        assert_eq!(stage.cur_level, 1);
        assert!(
            stage
                .avatar_team
                .as_ref()
                .is_some_and(|team| team.avatar_list.is_empty())
        );
    }

    fn take_reward(harness: &mut Harness, stage_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        take_first_pass_reward(&mut harness.world, player, stage_id)
    }

    #[test]
    fn a_passed_stages_first_pass_reward_pays_once() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());
        open(&mut harness, 1);
        edit_detail(&mut harness, passed_stage_one);
        harness.sent_of::<ActivityInfoNotify>();

        assert_eq!(take_reward(&mut harness, 1), Ok(()));
        assert_eq!(harness.count(GEM), 5);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        assert!(roguelike_detail(&harness).stage_list[0].is_taken_reward);

        let again = take_reward(&mut harness, 1);
        assert_eq!(
            again,
            Err(Retcode::ROGUELIKE_STAGE_FIRST_PASS_REWARD_HAS_TAKEN)
        );
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn a_first_pass_reward_holding_coin_b_adds_it_to_the_roguelike() {
        const COIN_B_REWARD: RewardId = RewardId(60_001);
        let mut pack = pack_with(|tables| {
            let stage = RogueStageRow {
                stage_id: 1,
                first_pass_reward_id: COIN_B_REWARD.0,
                ..RogueStageRow::default()
            };
            tables.roguelike.stages = Table::from_rows("stages", vec![stage]).unwrap();
        });
        let coin_b = RewardRow {
            reward_id: COIN_B_REWARD,
            reward_item_list: vec![ItemCount {
                item: ItemId(COIN_B),
                count: 30,
            }],
        };
        pack.set_drops(DropTables {
            rewards: Table::from_rows("rewards", vec![coin_b]).unwrap(),
            ..DropTables::default()
        });
        let mut harness = Harness::open_in(ROGUELIKE, pack);
        open(&mut harness, 1);
        edit_detail(&mut harness, passed_stage_one);

        assert_eq!(take_reward(&mut harness, 1), Ok(()));

        let held = coins(&harness.world, harness.player, ActivityId(ROGUELIKE));
        assert_eq!(held[&COIN_B], 30);
        assert!(roguelike_detail(&harness).stage_list[0].is_taken_reward);
    }

    #[test]
    fn a_first_pass_reward_needs_the_stage_open_and_passed() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());
        edit_detail(&mut harness, passed_stage_one);
        assert_eq!(take_reward(&mut harness, 1), Err(Retcode::FAIL));

        open(&mut harness, 2);
        let not_passed = take_reward(&mut harness, 2);
        assert_eq!(not_passed, Err(Retcode::ROGUELIKE_STAGE_NOT_FINISHED));
        assert_eq!(harness.count(GEM), 0);

        let mut closed = Harness::new();
        assert_eq!(take_reward(&mut closed, 1), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn the_activitys_settle_takes_back_its_runs_team_copies() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());
        let player = harness.player;
        let guid = next_guid(&mut harness.world, player).unwrap();
        let lent = spawn_object(&mut harness.world, player, guid).unwrap();
        let copy = MirrorAvatar {
            kind: SNAPSHOT,
            source: Guid(1),
        };
        harness.world.entity_mut(lent).insert(copy);

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));

        assert!(mirror::mirrors(&harness.world, player).is_empty());
    }
}
