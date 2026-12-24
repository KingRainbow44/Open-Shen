//! Offering trees and shrines: offered items raise a level.

pub mod pari;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{prop, set_prop};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_player_core::scene_progress::{ChainNotify, set_chain_level, unlock_point};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_quest::intent::{SetSceneTag, TagOp};
use open_shen_player_quest::set_global_var;
use open_shen_proto::game::player_offering_data::Detail;
use open_shen_proto::game::{
    ActionReasonType, CutSceneBeginNotify, GetOfferingDataReq, GetOfferingDataRsp, ItemParam,
    OfferingInteractReq, OfferingInteractRsp, OfferingPariDetailData, PlayerOfferingData,
    PlayerOfferingDataNotify, PlayerOfferingReq, PlayerOfferingRsp, TakeOfferingLevelRewardReq,
    TakeOfferingLevelRewardRsp,
};
use open_shen_resources::{
    ExplorationTables, OfferingAction, OfferingActionType, OfferingLevelRow, OfferingMaxLevelLimit,
    OfferingOpenStateRow, ResourcePack,
};
use open_shen_types::{ConfigId, GroupId, ItemCount, ItemId, PointId, Retcode, SceneId, Uid};
use tracing::{debug, warn};

use crate::city::STAMINA_SCALE;
use crate::events::groups::GroupRequest;
use crate::events::{NotifyOfferingGroup, OfferingLevelChanged};
use crate::{city::explore, conds::open_state as names, open_world::routine, reward, send_to};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Offerings(pub BTreeMap<u32, OfferingRecord>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfferingRecord {
    pub level: u32,
    pub taken_level_rewards: BTreeSet<u32>,
    /// A newer version raised the cap since the last look.
    pub new_max_level: bool,
    pub last_version_max_level: u32,
    pub first_interact: bool,
    pub pari_finish_taken: bool,
    /// Pari hint gadgets got, a gather point respawning out of its group's dead list.
    pub pari_got: BTreeSet<(GroupId, ConfigId)>,
}

fn tables(world: &World) -> Arc<ResourcePack> {
    world.resource::<GameData>().0.clone()
}

fn levels(tables: &ExplorationTables, offering_id: u32) -> impl Iterator<Item = &OfferingLevelRow> {
    tables
        .offering_levels
        .iter()
        .filter(move |row| row.offering_id == offering_id)
}

/// The highest version cap, else the last level row.
fn max_level(tables: &ExplorationTables, offering_id: u32) -> u32 {
    let capped = tables
        .offering_versions
        .iter()
        .filter(|row| row.offering_id == offering_id)
        .map(|row| row.level_limit)
        .max();

    capped.unwrap_or_else(|| {
        levels(tables, offering_id)
            .map(|row| row.level)
            .max()
            .unwrap_or(0)
    })
}

/// Whether `level` is past the cap.
///
/// With no activity built, an activity cap stops every level.
fn exceeds_limit(tables: &ExplorationTables, row: &OfferingOpenStateRow, level: u32) -> bool {
    match row.max_level_limit_type {
        OfferingMaxLevelLimit::Normal => level > max_level(tables, row.offering_id),
        OfferingMaxLevelLimit::Michiae | OfferingMaxLevelLimit::Unknown => true,
    }
}

/// Gives every offering with level rows a record at its first row's level.
///
/// A record kept from before flags a raised cap.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let data = tables(world);
    let tables = data.exploration();
    let ids: BTreeSet<u32> = tables
        .offering_levels
        .iter()
        .map(|row| row.offering_id)
        .collect();

    let mut entity = world.entity_mut(player);
    let mut offerings = entity.entry::<Offerings>().or_default().into_mut();
    for id in ids {
        let cap = max_level(tables, id);
        match offerings.0.get_mut(&id) {
            Some(record) => {
                if record.last_version_max_level < cap {
                    record.new_max_level = true;
                }
                record.last_version_max_level = cap;
            }
            None => {
                let first = levels(tables, id).map(|row| row.level).min().unwrap_or(0);
                let record = OfferingRecord {
                    level: first,
                    last_version_max_level: cap,
                    ..OfferingRecord::default()
                };
                offerings.0.insert(id, record);
            }
        }
    }
}

/// 0 for an offering the player has no record of.
pub fn level(world: &World, player: Entity, offering_id: u32) -> u32 {
    record(world, player, offering_id).map_or(0, |record| record.level)
}

pub(crate) fn record(world: &World, player: Entity, offering_id: u32) -> Option<OfferingRecord> {
    world.get::<Offerings>(player)?.0.get(&offering_id).cloned()
}

pub(crate) fn update(
    world: &mut World,
    player: Entity,
    offering_id: u32,
    change: impl FnOnce(&mut OfferingRecord),
) {
    let mut entity = world.entity_mut(player);
    let mut offerings = entity.entry::<Offerings>().or_default().into_mut();
    change(offerings.0.entry(offering_id).or_default());
}

/// The gate every offering request shares.
///
/// The open state row is the result.
pub(crate) fn check_access(
    world: &World,
    player: Entity,
    offering_id: u32,
) -> Result<OfferingOpenStateRow, Retcode> {
    let data = tables(world);
    let row = data
        .exploration()
        .offering_open_states
        .get(offering_id)
        .ok_or(Retcode::FAIL)?
        .clone();

    let facts = WorldFacts::of(world, player);
    if !row.is_allow_host_in_mp_mode && facts.in_mp() {
        return Err(Retcode::MP_IN_MP_MODE);
    }
    if row.is_allow_host_in_mp_mode && !facts.in_own_world {
        return Err(Retcode::MP_IN_MP_MODE);
    }
    if !names::is_open(world, player, &row.open_state) {
        return Err(Retcode::OFFERING_NOT_OPEN);
    }
    // No activity is built, so an activity's offering always reads closed.
    if row.activity_id != 0 {
        return Err(Retcode::ACTIVITY_CLOSE);
    }

    Ok(row)
}

pub(crate) fn on_offering(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerOfferingReq,
) -> PlayerOfferingRsp {
    let mut rsp = PlayerOfferingRsp {
        offering_data: Some(PlayerOfferingData {
            offering_id: req.offering_id,
            ..PlayerOfferingData::default()
        }),
        ..PlayerOfferingRsp::default()
    };

    match offer(world, ctx.player, req.offering_id) {
        Ok(outcome) => {
            rsp.retcode = outcome.retcode.0;
            rsp.item_list = item_list(&outcome.items);

            let record = record(world, ctx.player, req.offering_id).unwrap_or_default();
            let data = tables(world);
            let got = pari::hint_gadgets_got(world, ctx.player, req.offering_id);
            let offering_data = client_data(data.exploration(), req.offering_id, &record, got);
            rsp.offering_data = Some(offering_data);

            // Sent before the reply, it hides the level rise from the 7.2 client's reply handler.
            if outcome.retcode == Retcode::SUCC {
                notify_after_reply(world, ctx.player);
            }
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

/// A reply past the access checks.
///
/// The client gets its data even on a refusal.
struct Outcome {
    retcode: Retcode,
    items: Vec<ItemCount>,
}

/// One offering request: `Err` leaves the reply's data bare, `Ok` fills it.
fn offer(world: &mut World, player: Entity, offering_id: u32) -> Result<Outcome, Retcode> {
    let row = check_access(world, player, offering_id)?;
    let current = level(world, player, offering_id);
    if row.is_continuous_level_up {
        let retcode = offer_continuous(world, player, &row);
        return Ok(Outcome { retcode, items: Vec::new() });
    }

    let data = tables(world);
    let next = data
        .exploration()
        .offering_levels
        .get((offering_id, current + 1))
        .ok_or(Retcode::OFFERING_LEVEL_LIMIT)?;
    if !next.is_auto_take_reward {
        let retcode = offer_step(world, player, &row)
            .err()
            .unwrap_or(Retcode::SUCC);
        return Ok(Outcome { retcode, items: Vec::new() });
    }

    if next.reward_id.0 != 0 {
        reward::check(world, player, next.reward_id, level_reason(&row))?;
    }

    if let Err(retcode) = offer_step(world, player, &row) {
        return Ok(Outcome { retcode, items: Vec::new() });
    }

    let outcome = match take_level_reward(world, player, offering_id, current + 1) {
        Ok(items) => Outcome { retcode: Retcode::SUCC, items },
        Err(retcode) => Outcome { retcode, items: Vec::new() },
    };

    Ok(outcome)
}

/// Raises one level, paid in full or refused.
fn offer_step(
    world: &mut World,
    player: Entity,
    row: &OfferingOpenStateRow,
) -> Result<(), Retcode> {
    let data = tables(world);
    let tables = data.exploration();
    let next = level(world, player, row.offering_id) + 1;
    if exceeds_limit(tables, row, next) {
        return Err(Retcode::OFFERING_LEVEL_LIMIT);
    }

    let level_row = tables
        .offering_levels
        .get((row.offering_id, next))
        .ok_or(Retcode::FAIL)?;
    let cost = Cost(level_row.consume_item_config_vec.clone());
    let token = item::check_cost(world, player, &cost, ActionReasonType::OFFERING_ITEM)
        .map_err(|code| Retcode(code.0))?;

    item::pay(world, token);
    upgrade(world, player, level_row);

    Ok(())
}

/// Whether a post-3.4 row's areas, pooled, reach each of its percents.
///
/// 3.4 rows have no gate.
fn explored_enough(world: &World, player: Entity, row: &OfferingLevelRow) -> bool {
    let percent = explore::pooled_areas_percent(world, player, &row.explore_area_list);
    row.explore_percent_list.iter().all(|&need| percent >= need)
}

/// Raises levels while the items last.
///
/// Running out is still a success.
fn offer_continuous(world: &mut World, player: Entity, row: &OfferingOpenStateRow) -> Retcode {
    let data = tables(world);
    let tables = data.exploration();
    let first = level(world, player, row.offering_id) + 1;
    let unexplored = tables
        .offering_levels
        .get((row.offering_id, first))
        .is_some_and(|level_row| !explored_enough(world, player, level_row));

    if exceeds_limit(tables, row, first) || unexplored {
        return Retcode::OFFERING_LEVEL_LIMIT;
    }

    loop {
        let next = level(world, player, row.offering_id) + 1;
        if exceeds_limit(tables, row, next) {
            break;
        }

        let Some(level_row) = tables.offering_levels.get((row.offering_id, next)) else {
            warn!("offering {} has no level {next} row", row.offering_id);
            break;
        };

        if !explored_enough(world, player, level_row) {
            break;
        }

        let cost = Cost(level_row.consume_item_config_vec.clone());
        let Ok(token) = item::check_cost(world, player, &cost, ActionReasonType::OFFERING_ITEM)
        else {
            break;
        };

        item::pay(world, token);
        upgrade(world, player, level_row);
    }

    Retcode::SUCC
}

/// Stores the new level, then runs its row's actions and raises the level event.
fn upgrade(world: &mut World, player: Entity, row: &OfferingLevelRow) {
    update(world, player, row.offering_id, |record| {
        record.level = row.level;
        record.new_max_level = false;
    });

    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    for action in &row.action_vec {
        run_level_action(world, player, uid, row, action);
    }

    open_state::recheck(world, player, CondKind::OfferingLevel);

    if let Some(uid) = uid {
        let changed = OfferingLevelChanged {
            uid,
            offering_id: row.offering_id,
            level: row.level,
        };
        emit(world, changed);
    }
}

fn run_level_action(
    world: &mut World,
    player: Entity,
    uid: Option<Uid>,
    row: &OfferingLevelRow,
    action: &OfferingAction,
) {
    match action.action_type {
        OfferingActionType::NotifyGroup => {
            let (Some(uid), Ok(group)) = (uid, action.param.trim().parse()) else {
                warn!(
                    "offering {}: bad notify group {:?}",
                    row.offering_id, action.param
                );
                return;
            };

            let notify = NotifyOfferingGroup {
                uid,
                group_id: GroupId(group),
                offering_id: row.offering_id,
                level: row.level,
            };
            request(world, notify);
        }
        OfferingActionType::OpenRoutine | OfferingActionType::CloseRoutine => {
            let opens = action.action_type == OfferingActionType::OpenRoutine;
            let done = routine::type_by_name(&action.param).is_some_and(|kind| {
                if opens {
                    routine::open(world, player, kind)
                } else {
                    routine::close(world, player, kind)
                }
            });

            if !done {
                warn!(
                    "offering {}: routine action on {:?} failed",
                    row.offering_id, action.param
                );
            }
        }
        OfferingActionType::SetGadgetChainLevel => {
            let Some((chain_id, level)) = chain_param(&action.param) else {
                warn!(
                    "offering {}: bad gadget chain {:?}",
                    row.offering_id, action.param
                );
                return;
            };

            set_chain_level(world, player, chain_id, level, ChainNotify::Send);
        }
        OfferingActionType::SetQuestGlobalVar => {
            set_quest_global_var(world, player, row.offering_id, &action.param);
        }
        OfferingActionType::GrantUniqueItem => {
            grant_unique_item(world, player, row.offering_id, &action.param);
        }
        OfferingActionType::ImproveTpsStamina => {
            improve_tps_stamina(world, player, row.offering_id, &action.param);
        }
        kind => debug!("offering {} action {kind:?} is not built", row.offering_id),
    }
}

/// `"<key>,<value>"`, as the quest exec of that name.
fn set_quest_global_var(world: &mut World, player: Entity, offering_id: u32, param: &str) {
    let pair = numbers(param).and_then(|values| match values[..] {
        [key, value] => Some((key, i32::try_from(value).ok()?)),
        _ => None,
    });
    let Some((key, value)) = pair else {
        warn!("offering {offering_id}: bad quest global var {param:?}");
        return;
    };

    set_global_var(world, player, key, value);
}

/// `"<item>"`, granted only while none is held.
///
/// The 7.2 rows grant the same widget on several levels.
fn grant_unique_item(world: &mut World, player: Entity, offering_id: u32, param: &str) {
    let Ok(item_id) = param.trim().parse().map(ItemId) else {
        warn!("offering {offering_id}: bad unique item {param:?}");
        return;
    };
    if item::count(world, player, item_id) > 0 {
        return;
    }

    let line = ItemCount { item: item_id, count: 1 };
    let reason = ActionReason::new(ActionReasonType::OFFERING_LEVEL);
    item::grant_with_stack_limit(world, player, &[line], reason);
}

/// `"<points>"` onto the TPS stamina limit.
///
/// The current value stays as it is.
fn improve_tps_stamina(world: &mut World, player: Entity, offering_id: u32, param: &str) {
    let Ok(points) = param.trim().parse::<u32>() else {
        warn!("offering {offering_id}: bad tps stamina {param:?}");
        return;
    };

    let add = i64::from(points.saturating_mul(STAMINA_SCALE));
    let limit = prop(world, player, PlayerProp::MaxTpsStamina);
    set_prop(
        world,
        player,
        PlayerProp::MaxTpsStamina,
        limit.saturating_add(add),
    );
}

/// An offering's open state opening runs its row's `actionVec`.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::OpenStateChanged { id, value } = event.kind else {
        return;
    };
    if value == 0 {
        return;
    }

    let data = tables(world);
    for row in data.exploration().offering_open_states.iter() {
        if names::by_name(&row.open_state) == Some(id) {
            run_open_actions(world, event.player, event.uid, row);
        }
    }
}

fn run_open_actions(world: &mut World, player: Entity, uid: Uid, row: &OfferingOpenStateRow) {
    for action in &row.action_vec {
        let param = action.param.as_str();
        let done = match action.action_type {
            OfferingActionType::SetOpenState => set_open_state(world, player, param),
            OfferingActionType::AddSceneTag => set_scene_tag(world, uid, param, TagOp::Add),
            OfferingActionType::DelSceneTag => set_scene_tag(world, uid, param, TagOp::Del),
            OfferingActionType::UnlockPoint => unlock_target(param, row.scene_id)
                .is_some_and(|(scene, point)| unlock_point(world, player, scene, point)),
            OfferingActionType::RefreshGroupSuite => refresh_group(world, uid, param),
            OfferingActionType::PlayCutscene => play_cutscene(world, player, param),
            kind => {
                debug!(
                    "offering {} open action {kind:?} is not built",
                    row.offering_id
                );
                continue;
            }
        };
        if !done {
            warn!(
                "offering {}: open action {:?} {param:?} failed",
                row.offering_id, action.action_type
            );
        }
    }
}

/// `"<id>,<value>"`.
fn set_open_state(world: &mut World, player: Entity, param: &str) -> bool {
    let Some(&[id, value]) = numbers(param).as_deref() else {
        return false;
    };
    open_state::set(world, player, OpenStateId(id), value);

    true
}

/// `"<scene>,<tag>"`.
fn set_scene_tag(world: &mut World, uid: Uid, param: &str, op: TagOp) -> bool {
    let Some(&[scene, tag]) = numbers(param).as_deref() else {
        return false;
    };
    let intent = SetSceneTag { uid, scene_id: SceneId(scene), tag, op };
    request(world, intent);

    true
}

/// `"<point>"` in the row's scene, or `"<point>,<scene>"`.
fn unlock_target(param: &str, row_scene: SceneId) -> Option<(SceneId, PointId)> {
    match numbers(param)?[..] {
        [point] => Some((row_scene, PointId(point))),
        [point, scene] => Some((SceneId(scene), PointId(point))),
        _ => None,
    }
}

/// `"<group>,<suite>"`.
///
/// The seam finds the group's scene.
fn refresh_group(world: &mut World, uid: Uid, param: &str) -> bool {
    let Some(&[group, suite]) = numbers(param).as_deref() else {
        return false;
    };
    let refresh = GroupRequest::Refresh { uid, group: GroupId(group), suite };
    request(world, refresh);

    true
}

/// To the player alone and waited on by nobody, unlike a script's scene-wide cutscene.
fn play_cutscene(world: &mut World, player: Entity, param: &str) -> bool {
    let Ok(cutscene_id) = param.trim().parse() else {
        return false;
    };
    let notify = CutSceneBeginNotify { cutscene_id, ..CutSceneBeginNotify::default() };
    send_to(world, player, notify);

    true
}

/// Comma-separated numbers, or `None` when any part is not one.
fn numbers(param: &str) -> Option<Vec<u32>> {
    param
        .split(',')
        .map(|value| value.trim().parse().ok())
        .collect()
}

/// `"<chain>,<level>"`.
///
/// Any further values are ignored.
fn chain_param(param: &str) -> Option<(u32, u32)> {
    match numbers(param)?[..] {
        [chain_id, level, ..] => Some((chain_id, level)),
        _ => None,
    }
}

fn level_reason(row: &OfferingOpenStateRow) -> ActionReason {
    ActionReason::limited(ActionReasonType::OFFERING_LEVEL, row.item_limit)
}

/// Takes a level's reward.
///
/// Clears the new cap flag before any check.
fn take_level_reward(
    world: &mut World,
    player: Entity,
    offering_id: u32,
    level: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    let open_row = check_access(world, player, offering_id)?;
    update(world, player, offering_id, |record| {
        record.new_max_level = false
    });

    let current = record(world, player, offering_id).unwrap_or_default();
    if current.taken_level_rewards.contains(&level) {
        return Err(Retcode::OFFERING_LEVEL_HAS_TAKEN);
    }
    if current.level < level {
        return Err(Retcode::OFFERING_LEVEL_NOT_REACH);
    }

    let data = tables(world);
    let row = data
        .exploration()
        .offering_levels
        .get((offering_id, level))
        .ok_or(Retcode::FAIL)?;

    let mut items = Vec::new();
    if row.reward_id.0 != 0 {
        let plan = reward::check(world, player, row.reward_id, level_reason(&open_row))?;
        reward::pay(world, player, &plan);
        items = plan.shown;
    }

    update(world, player, offering_id, |record| {
        record.taken_level_rewards.insert(level);
    });

    Ok(items)
}

pub(crate) fn on_take_level_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeOfferingLevelRewardReq,
) -> TakeOfferingLevelRewardRsp {
    let mut rsp = TakeOfferingLevelRewardRsp {
        offering_id: req.offering_id,
        take_level: req.level,
        ..TakeOfferingLevelRewardRsp::default()
    };

    match take_level_reward(world, ctx.player, req.offering_id, req.level) {
        Ok(items) => rsp.item_list = item_list(&items),
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

/// The first talk, which also clears the new cap flag.
pub(crate) fn on_interact(
    world: &mut World,
    ctx: &HandlerCtx,
    req: OfferingInteractReq,
) -> OfferingInteractRsp {
    if let Err(retcode) = check_access(world, ctx.player, req.offering_id) {
        return OfferingInteractRsp {
            retcode: retcode.0,
            ..OfferingInteractRsp::default()
        };
    }

    update(world, ctx.player, req.offering_id, |record| {
        record.new_max_level = false;
        record.first_interact = true;
    });

    let record = record(world, ctx.player, req.offering_id).unwrap_or_default();

    OfferingInteractRsp {
        offering_data: Some(shown_data(world, ctx.player, req.offering_id, &record)),
        ..OfferingInteractRsp::default()
    }
}

/// Asked by an offering's map tip while the client holds no data of it.
pub(crate) fn on_get_data(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetOfferingDataReq,
) -> GetOfferingDataRsp {
    let Some(record) = record(world, ctx.player, req.offering_id) else {
        return GetOfferingDataRsp {
            retcode: Retcode::FAIL.0,
            ..GetOfferingDataRsp::default()
        };
    };

    GetOfferingDataRsp {
        offering_data: Some(shown_data(world, ctx.player, req.offering_id, &record)),
        ..GetOfferingDataRsp::default()
    }
}

fn shown_data(
    world: &mut World,
    player: Entity,
    offering_id: u32,
    record: &OfferingRecord,
) -> PlayerOfferingData {
    let got = pari::hint_gadgets_got(world, player, offering_id);
    let data = tables(world);

    client_data(data.exploration(), offering_id, record, got)
}

pub(crate) fn item_list(items: &[ItemCount]) -> Vec<ItemParam> {
    items
        .iter()
        .map(|line| ItemParam {
            item_id: line.item.0,
            count: line.count,
            ..ItemParam::default()
        })
        .collect()
}

/// The client's view of one offering, with the pari detail for a pari offering.
fn client_data(
    tables: &ExplorationTables,
    offering_id: u32,
    record: &OfferingRecord,
    hint_gadgets_got: u32,
) -> PlayerOfferingData {
    // The 7.2 Amrita Pool page shows Reveal once this reaches the pari row's threshold.
    let pari = OfferingPariDetailData {
        is_taken_finish_reward: record.pari_finish_taken,
        jdccojleibp: hint_gadgets_got,
        ..OfferingPariDetailData::default()
    };
    let detail = tables
        .offering_paris
        .get(offering_id)
        .map(|_| Detail::OfferingPariDetailData(pari));

    PlayerOfferingData {
        offering_id,
        level: record.level,
        taken_level_reward_list: record.taken_level_rewards.iter().copied().collect(),
        is_new_max_level: record.new_max_level,
        is_first_interact: record.first_interact,
        detail,
        ..PlayerOfferingData::default()
    }
}

/// A zero-delay timer, so the notify leaves on the next tick, after the reply.
fn notify_after_reply(world: &mut World, player: Entity) {
    let resend = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::ZERO,
        repeat: Repeat::Once,
        owner: player,
        callback: |world, fired| notify_all(world, fired.owner),
        payload: 0,
    };
    if let Err(error) = schedule(world, resend) {
        warn!("offering data resend not scheduled: {error:?}");
    }
}

/// Sends every offering's data.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let offerings = world.get::<Offerings>(player).cloned().unwrap_or_default();
    let offering_data_list = offerings
        .0
        .iter()
        .map(|(&id, record)| shown_data(world, player, id, record))
        .collect();
    let notify = PlayerOfferingDataNotify {
        offering_data_list,
        ..PlayerOfferingDataNotify::default()
    };

    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::cond::CondKind;
    use open_shen_player_core::basic::open_state::{OpenStateId, OpenStates};
    use open_shen_player_core::item::ItemLimitRecords;
    use open_shen_player_core::scene_progress::{chain_level, is_point_unlocked};
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_player_quest::intent::{SetSceneTag, TagOp};
    use open_shen_player_quest::quest_global_var;
    use open_shen_player_quest::state::QuestBook;
    use open_shen_proto::game::{
        CutSceneBeginNotify, GadgetChainLevelChangeNotify, PlayerOfferingDataNotify,
    };
    use open_shen_types::{GroupId, ItemLimitType, Retcode, Vec3};

    use super::*;
    use crate::events::NotifyOfferingGroup;
    use crate::offering::pari::{PariPoint, PariPointsRead};
    use crate::testing::*;

    fn record(harness: &Harness, id: u32) -> OfferingRecord {
        harness.world.get::<Offerings>(harness.player).unwrap().0[&id].clone()
    }

    #[test]
    fn login_starts_every_offering_at_its_first_level_under_the_highest_cap() {
        let harness = Harness::new();

        let step = record(&harness, OFFERING_STEP);
        let continuous = record(&harness, OFFERING_CONTINUOUS);
        assert_eq!((step.level, step.last_version_max_level), (1, 3));
        assert_eq!(
            (continuous.level, continuous.last_version_max_level),
            (0, 3)
        );
        assert!(!step.new_max_level);
    }

    #[test]
    fn login_flags_a_raised_version_cap_as_new() {
        let mut harness = Harness::new();
        let mut offerings = harness.world.get_mut::<Offerings>(harness.player).unwrap();
        offerings
            .0
            .get_mut(&OFFERING_STEP)
            .unwrap()
            .last_version_max_level = 2;

        harness.relogin();

        let step = record(&harness, OFFERING_STEP);
        assert!(step.new_max_level);
        assert_eq!(step.last_version_max_level, 3);
    }

    #[test]
    fn a_closed_offering_is_refused_as_not_open() {
        let mut harness = Harness::new();
        harness.give(FRUIT, 2);

        let rsp = harness.offer(OFFERING_STEP);

        assert_eq!(rsp.retcode, Retcode::OFFERING_NOT_OPEN.0);
        assert_eq!(rsp.offering_data.unwrap().offering_id, OFFERING_STEP);
        assert_eq!(harness.count(FRUIT), 2);
    }

    #[test]
    fn offering_pays_and_raises_one_level() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 5);

        let rsp = harness.offer(OFFERING_STEP);

        assert_eq!(rsp.retcode, 0);
        let data = rsp.offering_data.unwrap();
        assert_eq!((data.offering_id, data.level), (OFFERING_STEP, 2));
        assert_eq!(harness.count(FRUIT), 3);
        assert_eq!(record(&harness, OFFERING_STEP).level, 2);
        assert!(rsp.item_list.is_empty());
    }

    #[test]
    fn a_paid_offering_resends_every_offerings_data_after_the_reply_and_a_refusal_none() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 3);
        let now = harness.world.resource::<WallClock>().now();

        harness.offer(OFFERING_STEP);
        let with_reply = harness.sent_of::<PlayerOfferingDataNotify>();
        harness.advance_to(now.0);
        let paid = harness.sent_of::<PlayerOfferingDataNotify>();
        harness.offer(OFFERING_STEP);
        harness.advance_to(now.0);
        let refused = harness.sent_of::<PlayerOfferingDataNotify>();

        assert!(with_reply.is_empty(), "{with_reply:?}");
        let [notify] = &paid[..] else {
            panic!("one notify expected, got {paid:?}");
        };
        let levels = notify.offering_data_list.iter();
        let levels: Vec<_> = levels.map(|data| (data.offering_id, data.level)).collect();
        assert!(levels.contains(&(OFFERING_STEP, 2)), "{levels:?}");
        assert!(levels.len() > 1, "{levels:?}");
        assert!(refused.is_empty(), "{refused:?}");
    }

    #[test]
    fn too_few_items_are_refused_and_nothing_moves() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 1);

        let rsp = harness.offer(OFFERING_STEP);

        assert_eq!(rsp.retcode, Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!(record(&harness, OFFERING_STEP).level, 1);
        assert_eq!(harness.count(FRUIT), 1);
    }

    #[test]
    fn the_version_cap_stops_offerings() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 10);
        harness.offer(OFFERING_STEP);
        harness.offer(OFFERING_STEP);

        let rsp = harness.offer(OFFERING_STEP);

        assert_eq!(rsp.retcode, Retcode::OFFERING_LEVEL_LIMIT.0);
        assert_eq!(record(&harness, OFFERING_STEP).level, 3);
        assert_eq!(harness.count(FRUIT), 6);
    }

    #[test]
    fn a_continuous_offering_climbs_while_the_items_last() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 2);

        let rsp = harness.offer(OFFERING_CONTINUOUS);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.offering_data.unwrap().level, 2);
        assert_eq!(harness.count(FRUIT), 0);
    }

    #[test]
    fn a_continuous_offering_stops_below_a_levels_explore_percent() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 3);
        explore::add_points(&mut harness.world, harness.player, AREA_1, 49);

        let short = harness.offer(OFFERING_CONTINUOUS);
        explore::add_points(&mut harness.world, harness.player, AREA_1, 1);
        let explored = harness.offer(OFFERING_CONTINUOUS);

        assert_eq!(short.retcode, 0);
        assert_eq!(short.offering_data.unwrap().level, 2);
        assert_eq!(explored.offering_data.unwrap().level, 3);
        assert_eq!(harness.count(FRUIT), 0);
    }

    #[test]
    fn a_continuous_offering_whose_next_level_is_unexplored_is_refused() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 2);
        harness.offer(OFFERING_CONTINUOUS);
        harness.give(FRUIT, 1);

        let rsp = harness.offer(OFFERING_CONTINUOUS);

        assert_eq!(rsp.retcode, Retcode::OFFERING_LEVEL_LIMIT.0);
        assert_eq!(record(&harness, OFFERING_CONTINUOUS).level, 2);
        assert_eq!(harness.count(FRUIT), 1);
    }

    #[test]
    fn a_continuous_offering_with_nothing_to_give_succeeds_without_a_level() {
        let mut harness = Harness::new();
        harness.open_offerings();

        let rsp = harness.offer(OFFERING_CONTINUOUS);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(record(&harness, OFFERING_CONTINUOUS).level, 0);
    }

    #[test]
    fn an_auto_reward_level_grants_without_a_request() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 1);

        let rsp = harness.offer(OFFERING_AUTO);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.item_list.len(), 1);
        assert_eq!(harness.count(GEM), OFFERING_GEMS);
        let auto = record(&harness, OFFERING_AUTO);
        assert_eq!(auto.taken_level_rewards, BTreeSet::from([1]));
        assert_eq!(rsp.offering_data.unwrap().taken_level_reward_list, [1]);
    }

    #[test]
    fn a_level_reward_needs_the_level_and_pays_once() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 2);
        harness.offer(OFFERING_STEP);

        let early = harness.take_offering_reward(OFFERING_STEP, 3);
        let first = harness.take_offering_reward(OFFERING_STEP, 2);
        let again = harness.take_offering_reward(OFFERING_STEP, 2);

        assert_eq!(early.retcode, Retcode::OFFERING_LEVEL_NOT_REACH.0);
        assert_eq!(first.retcode, 0);
        assert_eq!((first.offering_id, first.take_level), (OFFERING_STEP, 2));
        assert_eq!(first.item_list.len(), 1);
        assert_eq!(harness.count(GEM), OFFERING_GEMS);
        assert_eq!(again.retcode, Retcode::OFFERING_LEVEL_HAS_TAKEN.0);
        assert_eq!(harness.count(GEM), OFFERING_GEMS);
    }

    #[test]
    fn level_rewards_count_under_their_open_state_rows_limit_type() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 3);
        harness.offer(OFFERING_STEP);

        harness.take_offering_reward(OFFERING_STEP, 2);
        harness.offer(OFFERING_AUTO);

        let records = harness.world.get::<ItemLimitRecords>(harness.player);
        let counted = |limit| Some(records?.0.get(&limit)?.counts.values().sum::<u32>());
        let (tree, lumen) = (
            ItemLimitType::SNOW_MOUNTAIN_TREE_LEVEL,
            ItemLimitType::LUMEN_STONE_LEVEL,
        );
        assert_eq!(counted(tree), Some(OFFERING_GEMS));
        assert_eq!(counted(lumen), Some(OFFERING_GEMS));
    }

    #[test]
    fn a_level_up_asks_its_group_to_hear_the_new_level() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 2);

        harness.offer(OFFERING_STEP);

        let notify = NotifyOfferingGroup {
            uid: UID,
            group_id: GroupId(OFFERING_GROUP),
            offering_id: OFFERING_STEP,
            level: 2,
        };
        assert_eq!(harness.intents_of::<NotifyOfferingGroup>(), [notify]);
    }

    #[test]
    fn a_level_up_sets_its_gadget_chain_level() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 2);

        harness.offer(OFFERING_STEP);

        let level = chain_level(&harness.world, harness.player, OFFERING_CHAIN);
        assert_eq!(level, Some(2));
        let notify = harness.sent_of::<GadgetChainLevelChangeNotify>();
        assert_eq!(notify[0].gadget_chain_level_map[&OFFERING_CHAIN], 2);
    }

    #[test]
    fn a_chain_action_needs_a_chain_and_a_level() {
        assert_eq!(chain_param("100003,2"), Some((100003, 2)));
        assert_eq!(chain_param("100003,2,9"), Some((100003, 2)));
        assert_eq!(chain_param("100003"), None);
        assert_eq!(chain_param("100003,x"), None);
    }

    #[test]
    fn a_level_up_sets_its_quest_global_var() {
        let mut harness = Harness::new();
        let book = QuestBook::default();
        harness.world.entity_mut(harness.player).insert(book);
        harness.set_open_state(SHRINE_OPEN_STATE, 1);
        harness.give(FRUIT, 2);
        let var = |harness: &Harness| quest_global_var(&harness.world, harness.player, SHRINE_VAR);

        harness.offer(OFFERING_SHRINE);
        let before = var(&harness);
        harness.offer(OFFERING_SHRINE);

        assert_eq!(record(&harness, OFFERING_SHRINE).level, 2);
        assert_eq!((before, var(&harness)), (0, 1));
    }

    #[test]
    fn a_unique_item_is_granted_only_while_none_is_held() {
        let mut harness = Harness::new();
        harness.set_open_state(SHRINE_OPEN_STATE, 1);
        harness.give(FRUIT, 2);

        harness.offer(OFFERING_SHRINE);
        let first = harness.count(WIDGET);
        harness.offer(OFFERING_SHRINE);

        assert_eq!(record(&harness, OFFERING_SHRINE).level, 2);
        assert_eq!((first, harness.count(WIDGET)), (1, 1));
    }

    #[test]
    fn a_level_up_raises_the_tps_stamina_limit_and_leaves_the_current() {
        let mut harness = Harness::new();
        harness.set_open_state(SHRINE_OPEN_STATE, 1);
        harness.give(FRUIT, 1);
        let tps = |harness: &Harness| {
            let max = prop(&harness.world, harness.player, PlayerProp::MaxTpsStamina);
            let current = prop(
                &harness.world,
                harness.player,
                PlayerProp::CurPersistTpsStamina,
            );
            (max, current)
        };
        let before = tps(&harness);

        harness.offer(OFFERING_SHRINE);

        assert_eq!(record(&harness, OFFERING_SHRINE).level, 1);
        assert_eq!(before, (20_000, 20_000));
        assert_eq!(tps(&harness), (24_000, 20_000));
    }

    #[test]
    fn an_offering_opening_runs_its_open_state_actions() {
        let mut harness = Harness::new();

        harness.set_open_state(SHRINE_OPEN_STATE, 1);

        let states = harness.world.get::<OpenStates>(harness.player).unwrap();
        assert!(states.is_open(OpenStateId(SHRINE_UI_STATE)));
        let unlocked = |scene, point| {
            is_point_unlocked(
                &harness.world,
                harness.player,
                SceneId(scene),
                PointId(point),
            )
        };
        assert!(unlocked(CITY_SCENE, SHRINE_POINT));
        assert!(unlocked(ROOM_SCENE, ROOM_POINT));
        let tag = |tag, op| SetSceneTag { uid: UID, scene_id: SceneId(CITY_SCENE), tag, op };
        let tags = [
            tag(SHRINE_TAG_OLD, TagOp::Del),
            tag(SHRINE_TAG_NEW, TagOp::Add),
        ];
        assert_eq!(harness.intents_of::<SetSceneTag>(), tags);
        let refresh = GroupRequest::Refresh { uid: UID, group: GroupId(SHRINE_GROUP), suite: 2 };
        assert!(harness.intents_of::<GroupRequest>().contains(&refresh));
        let cutscenes = harness.sent_of::<CutSceneBeginNotify>();
        assert_eq!(cutscenes.len(), 1);
        assert_eq!(cutscenes[0].cutscene_id, SHRINE_CUTSCENE);
        assert!(!cutscenes[0].is_wait_others);
    }

    #[test]
    fn another_open_state_runs_no_offering_actions() {
        let mut harness = Harness::new();

        harness.open_offerings();

        let states = harness.world.get::<OpenStates>(harness.player).unwrap();
        assert!(!states.is_open(OpenStateId(SHRINE_UI_STATE)));
        assert!(harness.intents_of::<SetSceneTag>().is_empty());
        assert!(harness.sent_of::<CutSceneBeginNotify>().is_empty());
    }

    #[test]
    fn an_unlock_point_takes_the_row_scene_unless_it_names_one() {
        let scene = SceneId(3);

        assert_eq!(
            unlock_target("1708", scene),
            Some((SceneId(3), PointId(1708)))
        );
        assert_eq!(
            unlock_target("2,1159", scene),
            Some((SceneId(1159), PointId(2)))
        );
        assert_eq!(unlock_target("2,x", scene), None);
        assert_eq!(unlock_target("", scene), None);
    }

    #[test]
    fn each_level_reached_emits_offering_level_changed() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 4);

        harness.offer(OFFERING_STEP);
        harness.offer(OFFERING_STEP);

        let levels: Vec<_> = harness
            .events_of::<OfferingLevelChanged>()
            .iter()
            .map(|event| (event.uid, event.offering_id, event.level))
            .collect();
        assert_eq!(levels, [(UID, OFFERING_STEP, 2), (UID, OFFERING_STEP, 3)]);
    }

    #[test]
    fn the_offering_level_cond_reads_the_offering_record() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 2);
        harness.offer(OFFERING_STEP);

        assert!(harness.cond_holds(CondKind::OfferingLevel, [OFFERING_STEP, 2]));
        assert!(!harness.cond_holds(CondKind::OfferingLevel, [OFFERING_STEP, 3]));
        assert!(!harness.cond_holds(CondKind::OfferingLevel, [99, 1]));
    }

    #[test]
    fn a_player_in_a_coop_world_may_offer_only_where_the_host_may() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 3);
        let host = WorldFacts { players: 2, ..WorldFacts::default() };
        harness.world.entity_mut(harness.player).insert(host);

        let step = harness.offer(OFFERING_STEP);
        let auto = harness.offer(OFFERING_AUTO);

        assert_eq!(step.retcode, Retcode::MP_IN_MP_MODE.0);
        assert_eq!(auto.retcode, 0);
    }

    #[test]
    fn a_guest_may_not_offer_even_where_the_host_may() {
        let mut harness = Harness::new();
        harness.open_offerings();
        harness.give(FRUIT, 1);
        let guest = WorldFacts {
            players: 2,
            in_own_world: false,
            is_host: false,
            ..WorldFacts::default()
        };
        harness.world.entity_mut(harness.player).insert(guest);

        let rsp = harness.offer(OFFERING_AUTO);

        assert_eq!(rsp.retcode, Retcode::MP_IN_MP_MODE.0);
    }

    #[test]
    fn a_map_tip_gets_the_offerings_data_or_a_refusal_for_an_unknown_one() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let ask = |offering_id| GetOfferingDataReq { offering_id, ..GetOfferingDataReq::default() };

        let known = harness.call(on_get_data, ask(OFFERING_STEP));
        let unknown = harness.call(on_get_data, ask(9999));

        let level = record(&harness, OFFERING_STEP).level;
        let data = known.offering_data.unwrap();
        assert_eq!((data.offering_id, data.level), (OFFERING_STEP, level));
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
        assert!(unknown.offering_data.is_none());
    }

    #[test]
    fn interacting_marks_the_first_talk_and_clears_the_new_cap() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let mut offerings = harness.world.get_mut::<Offerings>(harness.player).unwrap();
        offerings.0.get_mut(&OFFERING_STEP).unwrap().new_max_level = true;

        let req = OfferingInteractReq {
            offering_id: OFFERING_STEP,
            ..OfferingInteractReq::default()
        };
        let rsp = harness.call(on_interact, req);

        assert_eq!(rsp.retcode, 0);
        let data = rsp.offering_data.unwrap();
        assert!(data.is_first_interact && !data.is_new_max_level);
        let step = record(&harness, OFFERING_STEP);
        assert!(step.first_interact && !step.new_max_level);
    }

    #[test]
    fn a_pari_offering_tells_whether_its_finish_reward_is_taken() {
        let mut harness = Harness::new();
        let mut offerings = harness.world.get_mut::<Offerings>(harness.player).unwrap();
        offerings
            .0
            .get_mut(&OFFERING_STEP)
            .unwrap()
            .pari_finish_taken = true;

        notify_all(&mut harness.world, harness.player);

        let [notify] = harness
            .sent_of::<PlayerOfferingDataNotify>()
            .try_into()
            .unwrap();
        let detail = |id| {
            let data = notify
                .offering_data_list
                .iter()
                .find(|data| data.offering_id == id);
            data.unwrap().detail.clone()
        };
        let pari = |is_taken_finish_reward| {
            let data = OfferingPariDetailData {
                is_taken_finish_reward,
                ..OfferingPariDetailData::default()
            };
            Some(Detail::OfferingPariDetailData(data))
        };
        assert_eq!(detail(OFFERING_STEP), pari(true));
        assert_eq!(detail(OFFERING_AUTO), pari(false));
        assert_eq!(detail(OFFERING_CONTINUOUS), None);
    }

    /// Point 1 kept, 2 dead and 3 neither, and 9 kept but not in the script.
    fn three_script_points(_: &mut World, _: u32) -> Vec<PariPoint> {
        let point = |config, got| PariPoint {
            group: PARI_GROUP,
            config: ConfigId(config),
            pos: Vec3::default(),
            got,
        };
        vec![point(1, false), point(2, true), point(3, false)]
    }

    #[test]
    fn a_pari_offering_counts_its_hint_gadgets_as_the_search_does() {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(PariPointsRead(three_script_points));
        let mut offerings = harness.world.get_mut::<Offerings>(harness.player).unwrap();
        let kept = [(PARI_GROUP, ConfigId(1)), (PARI_GROUP, ConfigId(9))];
        offerings.0.get_mut(&OFFERING_STEP).unwrap().pari_got = BTreeSet::from(kept);

        notify_all(&mut harness.world, harness.player);

        let [notify] = harness
            .sent_of::<PlayerOfferingDataNotify>()
            .try_into()
            .unwrap();
        let step = notify
            .offering_data_list
            .iter()
            .find(|data| data.offering_id == OFFERING_STEP);
        let Some(Detail::OfferingPariDetailData(pari)) = step.unwrap().detail.clone() else {
            panic!("the pari offering carries no pari detail");
        };
        assert_eq!(pari.jdccojleibp, 2);
    }

    #[test]
    fn the_login_notify_lists_every_offering() {
        let mut harness = Harness::new();

        notify_all(&mut harness.world, harness.player);

        let notify = harness.sent_of::<PlayerOfferingDataNotify>();
        let ids: Vec<u32> = notify[0]
            .offering_data_list
            .iter()
            .map(|data| data.offering_id)
            .collect();
        let all = [
            OFFERING_STEP,
            OFFERING_CONTINUOUS,
            OFFERING_AUTO,
            OFFERING_SHRINE,
        ];
        assert_eq!(ids, all);
    }
}
