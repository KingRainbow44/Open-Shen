//! Fishing requests, official `FishingHandler`: world-gadget's pool plus the angler's rewards.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::CityId;
use open_shen_feature_exploration::fishing::{self, Caught, FishingTeam};
use open_shen_player_core::avatar;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_core::team::specified::{SpecifiedTeam, set_scene_team, set_scene_team_led};
use open_shen_player_quest::QuestTrigger;
use open_shen_proto::game::fish_battle_end_rsp::FishNoRewardReason;
use open_shen_proto::game::{
    ActionReasonType, EnterFishingReq, EnterFishingRsp, ExitFishingReq, ExitFishingRsp,
    FishBattleBeginReq, FishBattleBeginRsp, FishBattleEndReq, FishBattleEndRsp, FishBattleResult,
    FishBiteReq, FishBiteRsp, FishCastRodReq, FishCastRodRsp, ItemParam, StartFishingReq,
    StartFishingRsp,
};
use open_shen_resources::{drop, reward};
use open_shen_types::{DropId, EntityId, Guid, ItemCount, ItemId, LifeState, Retcode, Vec3};
use open_shen_world_combat::{HpReason, Life, ReviveHp, ReviveRules, revive};
use open_shen_world_gadget::fish_pool::{
    self, AnglerExited, BattleEnd, BattleEnded, Cast, Catch, Enter, Notify, PoolLimit,
};
use open_shen_world_scene::team::{Host, allowed_avatars, current_avatar, field_players, on_field};
use tracing::warn;

/// The teams swaps replaced, by the pool each was saved for, as official keeps one per `Angler`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct AnglerTeams(BTreeMap<Entity, AnglerTeam>);

/// Official `Angler::cur_avatar_guid` and `ori_avatar_guid_vec`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AnglerTeam {
    current: Guid,
    team: Vec<Guid>,
    specified: bool,
}

pub(super) fn register(r: &mut Registrar) {
    r.on_request(enter_fishing);
    r.on_request(start_fishing);
    r.on_request(cast_rod);
    r.on_request(fish_bite);
    r.on_request(battle_begin);
    r.on_request(battle_end);
    r.on_request(exit_fishing);
    r.on_event(angler_exited);
}

fn enter_fishing(world: &mut World, ctx: &HandlerCtx, req: EnterFishingReq) -> EnterFishingRsp {
    let pool = EntityId::from_raw(req.fish_pool_id);
    let result = enter(world, ctx.player, pool);
    EnterFishingRsp {
        fish_pool_id: req.fish_pool_id,
        retcode: retcode(result),
        ..EnterFishingRsp::default()
    }
}

/// Official `playerEnterFishing`, with the team swap between its checks and the angler.
fn enter(world: &mut World, player: Entity, pool: EntityId) -> Result<(), Retcode> {
    let Enter::New(pool) = fish_pool::check_enter(world, player, pool)? else {
        return Ok(());
    };
    swap_team(world, player, pool)?;

    fish_pool::enter(world, player, pool);
    Ok(())
}

/// Official `changeDefaultAvatar`: the traveler, revived if dead, leads the fishing team.
fn swap_team(world: &mut World, player: Entity, pool: Entity) -> Result<(), Retcode> {
    let guid = |world: &World, avatar: Entity| world.get::<ObjectGuid>(avatar).map(|it| it.0);
    let current = current_avatar(world, player).and_then(|avatar| guid(world, avatar));
    let current = current.ok_or(Retcode::FAIL)?;
    let team: Vec<Guid> = on_field(world, player)
        .into_iter()
        .filter_map(|avatar| guid(world, avatar))
        .collect();
    let choose = avatar::choose_avatar(world, player).ok_or(Retcode::FAIL)?;
    let chosen = avatar::by_guid(world, player, choose).ok_or(Retcode::FAIL)?;
    revive_if_dead(world, chosen);

    let allowed = allowed_avatars(field_players(world), host(world, player));
    let FishingTeam::Swap {
        team: fishing_team,
        lead,
    } = fishing::fishing_team(&team, current, choose, allowed)
    else {
        return Ok(());
    };
    let specified = world.get::<SpecifiedTeam>(player).is_some();
    let before = AnglerTeam {
        current,
        team,
        specified,
    };
    let mut entity = world.entity_mut(player);
    let mut teams = entity.entry::<AnglerTeams>().or_default().into_mut();
    teams.0.insert(pool, before);

    set_scene_team_led(world, player, &fishing_team, lead);
    Ok(())
}

fn host(world: &World, player: Entity) -> Host {
    if WorldFacts::of(world, player).is_host {
        Host::Yes
    } else {
        Host::No
    }
}

/// Official `recoverAvatar` for the exited pool; nothing when the old current avatar is gone.
fn angler_exited(world: &mut World, event: &AnglerExited) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(before) = world
        .get_mut::<AnglerTeams>(player)
        .and_then(|mut teams| teams.0.remove(&event.pool))
    else {
        return;
    };
    let Some(current) = avatar::by_guid_with_trials(world, player, before.current) else {
        return;
    };
    revive_if_dead(world, current);

    if before.specified {
        set_scene_team_led(world, player, &before.team, before.current);
    } else {
        set_scene_team(world, player, &[]);
    }
}

/// Official `setCurHpPercent` at the hurt revive percent, then `setLifeAlive`.
fn revive_if_dead(world: &mut World, avatar: Entity) {
    let dead = world
        .get::<Life>(avatar)
        .is_some_and(|life| life.state == LifeState::Dead);
    if !dead {
        return;
    }
    let ratio = world.resource::<ReviveRules>().hurt_revive_hp_percent / 100.0;

    if let Err(error) = revive(world, avatar, ReviveHp::Ratio(ratio), HpReason::AddRevive) {
        warn!("fishing avatar {avatar} not revived: {error}");
    }
}

fn start_fishing(world: &mut World, ctx: &HandlerCtx, req: StartFishingReq) -> StartFishingRsp {
    let rod = EntityId::from_raw(req.rod_entity_id);
    let result = fish_pool::start(world, ctx.player, rod);
    StartFishingRsp {
        fish_pool_id: req.fish_pool_id,
        retcode: retcode(result),
        ..StartFishingRsp::default()
    }
}

fn cast_rod(world: &mut World, ctx: &HandlerCtx, req: FishCastRodReq) -> FishCastRodRsp {
    let result = cast(world, ctx.player, &req);
    FishCastRodRsp {
        retcode: retcode(result),
        ..FishCastRodRsp::default()
    }
}

/// Official `playerCastRod`; the bag's bait is read here, the rest is the pool's.
fn cast(world: &mut World, player: Entity, req: &FishCastRodReq) -> Result<(), Retcode> {
    let bait = ItemId(req.bait_id);
    let has_bait = item::count(world, player, bait) >= 1;
    let cast = Cast {
        pos: req.pos.as_ref().map_or(Vec3::ZERO, from_vector),
        bait,
        bladder: EntityId::from_raw(req.rod_entity_id),
    };
    let shocked = fish_pool::cast(world, player, cast, has_bait)?;

    fishing::set_last_rod(world, player, ItemId(req.rod_id));
    if shocked > 0 {
        fishing::report_shock(world, player);
    }
    Ok(())
}

fn fish_bite(world: &mut World, ctx: &HandlerCtx, _: FishBiteReq) -> FishBiteRsp {
    let result = bite(world, ctx.player);
    FishBiteRsp {
        retcode: retcode(result),
        ..FishBiteRsp::default()
    }
}

/// Official `fishBite`: the bait is spent only when the fish bites.
fn bite(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let bait = fish_pool::check_bite(world, player)?;
    let cost = Cost(vec![ItemCount {
        item: bait,
        count: 1,
    }]);
    let token = item::check_cost(world, player, &cost, ActionReasonType::FISH_BITE)
        .map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
    item::pay(world, token);

    fish_pool::bite(world, player);
    Ok(())
}

fn battle_begin(world: &mut World, ctx: &HandlerCtx, _: FishBattleBeginReq) -> FishBattleBeginRsp {
    let result = fish_pool::begin_battle(world, ctx.player);
    FishBattleBeginRsp {
        retcode: retcode(result),
        ..FishBattleBeginRsp::default()
    }
}

fn battle_end(world: &mut World, ctx: &HandlerCtx, req: FishBattleEndReq) -> FishBattleEndRsp {
    let mut rsp = FishBattleEndRsp::default();
    let result = end_battle(world, ctx.player, &req, &mut rsp);
    rsp.retcode = retcode(result);
    rsp.battle_result = req.battle_result;
    rsp
}

/// Official `fishBattleEnd`; `is_always_bonus` feeds a server watcher 061 keeps as a client kind.
fn end_battle(
    world: &mut World,
    player: Entity,
    req: &FishBattleEndReq,
    rsp: &mut FishBattleEndRsp,
) -> Result<(), Retcode> {
    let BattleEnd::Hooked(catch) = fish_pool::check_battle_end(world, player)? else {
        return Ok(());
    };
    let result = req.battle_result;
    let mut rewarded = false;
    if result == FishBattleResult::SUCC {
        rewarded = on_fishing_succ(world, player, &catch, rsp);
        rsp.is_got_reward = rewarded;
    } else if result == FishBattleResult::FAIL {
        fishing::report_fail(world, player);
    }

    let end = BattleEnded {
        result,
        rewarded,
        max_bonus_time: req.max_bonus_time,
    };
    fish_pool::finish_battle(world, player, &catch, end);
    Ok(())
}

/// Official `onFishingSucc` past the pool's count; whether the catch paid out.
fn on_fishing_succ(
    world: &mut World,
    player: Entity,
    catch: &Catch,
    rsp: &mut FishBattleEndRsp,
) -> bool {
    let rewarded = match fish_pool::take_catch(world, catch) {
        Ok(()) => grant_catch(world, player, catch, rsp),
        Err(PoolLimit) => {
            rsp.no_reward_reason = FishNoRewardReason::POOL_LIMIT;
            false
        }
    };

    let data = world.resource::<GameData>().0.clone();
    let fish = data.gadget().fish.get(catch.fish_id);
    #[cfg(feature = "feature-craft")]
    {
        let compound = fish.map_or(0, |row| row.compound_id);
        if compound != 0 {
            open_shen_feature_craft::compound::unlock_compound(world, player, compound);
        }
    }
    let furniture = fish.is_some_and(|row| row.is_furniture());
    let trigger = QuestTrigger::FishingSucc {
        fish_id: catch.fish_id,
        furniture,
    };
    super::quest::raise(world, player, trigger);

    let guest = host(world, player) == Host::No;
    let feature_tags = fish.map_or_else(Vec::new, |row| {
        fish_pool::fish_feature_tags(&data, row.monster_id)
    });
    let caught = Caught {
        furniture,
        in_other_world: guest,
        feature_tags,
    };
    fishing::report_succ(world, player, &caught);
    if fish_pool::empty_after_catch(world, catch, guest) {
        fishing::report_empty_pool(world, player);
    }

    rewarded
}

/// Official `tryGrantFishReward` past the daily limit; the Moonfin trial's limit is not built.
fn grant_catch(
    world: &mut World,
    player: Entity,
    catch: &Catch,
    rsp: &mut FishBattleEndRsp,
) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.gadget();
    let (Some(pool), Some(fish)) = (
        tables.fish_pools.get(catch.pool_id),
        tables.fish.get(catch.fish_id),
    ) else {
        return false;
    };
    let reason = ActionReason::new(ActionReasonType::FISH_SUCC);
    let refuse = |rsp: &mut FishBattleEndRsp| {
        rsp.no_reward_reason = FishNoRewardReason::BAG_LIMIT;
        false
    };

    let reward = match fish.reward_id.0 {
        0 => Vec::new(),
        _ => match reward::items(&data, fish.reward_id) {
            Ok(items) => items,
            Err(error) => {
                warn!("fish {} pays nothing: {error}", catch.fish_id);
                return refuse(rsp);
            }
        },
    };
    if item::check_grant(world, player, &reward, reason).is_err() {
        return refuse(rsp);
    }
    let drop_ids = fish.drop_id_list.iter().chain(&pool.drop_id_list);
    let mut drops = Vec::new();
    for &drop_id in drop_ids.filter(|drop_id| drop_id.0 != 0) {
        let rolled = roll(world, player, drop_id);
        if item::check_loose(world, player, &rolled, reason).is_err() {
            return refuse(rsp);
        }
        drops.extend(rolled);
    }

    let mut lines = reward.clone();
    let mut talent = Vec::new();
    if !lines.is_empty() {
        let city = CityId(pool.city_id);
        talent = fishing::modify_reward_by_talent(world, player, city, &mut lines);
        if item::check_grant(world, player, &lines, reason).is_err() {
            lines = reward;
            talent.clear();
        }
    }
    let mut granted = lines.clone();
    granted.extend(drops.iter().copied());
    item::grant(world, player, &granted, reason);

    rsp.reward_item_list = params(&lines);
    rsp.drop_item_list = params(&drops);
    rsp.talent_item_list = params(&talent);
    true
}

/// Official `DropUtils::dropItems` at the player's level; a broken drop yields nothing.
fn roll(world: &mut World, player: Entity, drop_id: DropId) -> Vec<ItemCount> {
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let mut rng = world.resource_mut::<WorldRng>();

    drop::roll(&data, drop_id, 1, level, &mut |bound| rng.below(bound)).unwrap_or_else(|error| {
        warn!("fish drop {drop_id} granted nothing: {error}");
        Vec::new()
    })
}

fn params(items: &[ItemCount]) -> Vec<ItemParam> {
    items
        .iter()
        .map(|line| ItemParam {
            item_id: line.item.0,
            count: line.count,
            ..ItemParam::default()
        })
        .collect()
}

fn exit_fishing(world: &mut World, ctx: &HandlerCtx, _: ExitFishingReq) -> ExitFishingRsp {
    let angling = fish_pool::angling_pool(world, ctx.uid).is_some();
    if angling {
        fish_pool::exit(world, ctx.player, Notify::Silent);
    }
    let result = if angling { Ok(()) } else { Err(Retcode::FAIL) };

    ExitFishingRsp {
        retcode: retcode(result),
        ..ExitFishingRsp::default()
    }
}

/// `scene::retcode` takes the proto `Retcode`; world-gadget's steps answer with the types one.
fn retcode(result: Result<(), Retcode>) -> i32 {
    match result {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => retcode.0,
    }
}
