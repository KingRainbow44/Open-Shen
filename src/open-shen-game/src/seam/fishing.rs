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
use open_shen_resources::{FishDropRow, ResourcePack, reward};
use open_shen_types::{
    DropId, EntityId, Guid, ItemCount, ItemId, ItemLimitType, LifeState, Retcode, Vec3,
};
use open_shen_world_combat::{HpReason, Life, ReviveHp, ReviveRules, revive};
use open_shen_world_gadget::fish_pool::{
    self, AnglerExited, BattleEnd, BattleEnded, Cast, Catch, Enter, Notify, PoolLimit,
};
use open_shen_world_scene::team::{
    Host, allowed_avatars, current_avatar, field_players, on_field, sync_player_team,
};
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
    r.on_player(PlayerPhase::Leaving, restore_on_leave);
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
    // Fielded now, so the pool's groups reach the traveler as a change, not in its first sync.
    sync_player_team(world, player);
    Ok(())
}

fn host(world: &World, player: Entity) -> Host {
    if WorldFacts::of(world, player).is_host {
        Host::Yes
    } else {
        Host::No
    }
}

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
    restore(world, player, before);
}

/// Official `onDisconnect` restores at once; `AnglerExited` would settle after the leave's save.
fn restore_on_leave(world: &mut World, player: Entity) {
    let Some(AnglerTeams(teams)) = world.entity_mut(player).take::<AnglerTeams>() else {
        return;
    };
    for before in teams.into_values() {
        restore(world, player, before);
    }
}

/// Official `recoverAvatar`; nothing when the old current avatar is gone.
fn restore(world: &mut World, player: Entity, before: AnglerTeam) {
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
    #[cfg(feature = "feature-achievement")]
    if let Some(row) = fish {
        let monster_id = row.monster_id;
        let caught = open_shen_feature_achievement::CodexInput::FishCaught { monster_id };
        super::achievement::record_catch(world, player, caught);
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
    match pay_catch(world, player, catch) {
        Ok(paid) => {
            paid.fill(rsp);
            true
        }
        Err(NoPay::BagLimit) => {
            rsp.no_reward_reason = FishNoRewardReason::BAG_LIMIT;
            false
        }
        Err(NoPay::NoRow) => false,
    }
}

/// Why a catch paid nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoPay {
    /// The pool or the fish has no row; official logs it and answers no reason.
    NoRow,
    /// The bag refused, or the reward row is broken (official's `checkGrantReward` fails).
    BagLimit,
}

/// What a catch owes before the bag is asked: the fish's reward, its drops then the pool's.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CatchPay {
    reward: Vec<ItemCount>,
    /// The pack's stand-in for the fish's drops, only when its row lists no drop id.
    fish_drop: Option<FishDropRow>,
    drop_ids: Vec<DropId>,
    city: CityId,
}

/// What a catch granted, as `FishBattleEndRsp` lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Paid {
    reward: Vec<ItemCount>,
    drops: Vec<ItemCount>,
    talent: Vec<ItemCount>,
}

impl Paid {
    /// The reward lines, then the drops, as one grant.
    fn granted(&self) -> Vec<ItemCount> {
        self.reward.iter().chain(&self.drops).copied().collect()
    }

    fn fill(&self, rsp: &mut FishBattleEndRsp) {
        rsp.reward_item_list = params(&self.reward);
        rsp.drop_item_list = params(&self.drops);
        rsp.talent_item_list = params(&self.talent);
    }
}

/// The table half of `tryGrantFishReward`; drop id 0 is padding and rolls nothing.
fn catch_pay(data: &ResourcePack, catch: &Catch) -> Result<CatchPay, NoPay> {
    let tables = data.gadget();
    let pool = tables.fish_pools.get(catch.pool_id).ok_or(NoPay::NoRow)?;
    let fish = tables.fish.get(catch.fish_id).ok_or(NoPay::NoRow)?;
    let reward = match fish.reward_id.0 {
        0 => Vec::new(),
        _ => reward::items(data, fish.reward_id).map_err(|error| {
            warn!("fish {} pays nothing: {error}", catch.fish_id);
            NoPay::BagLimit
        })?,
    };
    let fish_drop = tables.fish_drops.get(fish.id);
    let fish_drop = fish_drop.filter(|_| fish.drop_id_list.is_empty()).cloned();
    let drop_ids = fish
        .drop_id_list
        .iter()
        .chain(&pool.drop_id_list)
        .copied()
        .filter(|drop_id| drop_id.0 != 0)
        .collect();

    Ok(CatchPay {
        reward,
        fish_drop,
        drop_ids,
        city: CityId(pool.city_id),
    })
}

/// The bag half of `tryGrantFishReward`: a strict check of the reward, a loose one per drop.
fn pay_catch(world: &mut World, player: Entity, catch: &Catch) -> Result<Paid, NoPay> {
    let data = world.resource::<GameData>().0.clone();
    let pay = catch_pay(&data, catch)?;
    let reason = ActionReason::limited(ActionReasonType::FISH_SUCC, ItemLimitType::FISH_REWARD);
    item::check_grant(world, player, &pay.reward, reason).map_err(|_| NoPay::BagLimit)?;

    let mut drops = Vec::new();
    if let Some(row) = &pay.fish_drop {
        let rolled = roll_fish_drop(world, player, row, reason.item_limit);
        item::check_loose(world, player, &rolled, reason).map_err(|_| NoPay::BagLimit)?;
        drops.extend(rolled);
    }
    for &drop_id in &pay.drop_ids {
        let rolled = roll(world, player, drop_id, reason.item_limit);
        item::check_loose(world, player, &rolled, reason).map_err(|_| NoPay::BagLimit)?;
        drops.extend(rolled);
    }

    let mut paid = with_talent(world, player, &pay, reason);
    paid.drops = drops;
    item::grant(world, player, &paid.granted(), reason);

    Ok(paid)
}

/// Official `modifyRewardItemByTalent`, back to the plain reward when the bag refuses the bonus.
fn with_talent(world: &mut World, player: Entity, pay: &CatchPay, reason: ActionReason) -> Paid {
    let plain = Paid {
        reward: pay.reward.clone(),
        ..Paid::default()
    };
    if pay.reward.is_empty() {
        return plain;
    }

    let mut reward = pay.reward.clone();
    let talent = fishing::modify_reward_by_talent(world, player, pay.city, &mut reward);
    if item::check_grant(world, player, &reward, reason).is_err() {
        return plain;
    }

    Paid {
        reward,
        talent,
        ..Paid::default()
    }
}

/// Official `DropUtils::dropItems` at the player's level; a broken drop yields nothing.
fn roll(
    world: &mut World,
    player: Entity,
    drop_id: DropId,
    limit: ItemLimitType,
) -> Vec<ItemCount> {
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);

    item::roll_drop(world, player, drop_id, 1, level, limit).unwrap_or_else(|error| {
        warn!("fish drop {drop_id} granted nothing: {error}");
        Vec::new()
    })
}

/// The fish's `Server/FishDrop.json` lines, cut by the output limits as a rolled drop is.
fn roll_fish_drop(
    world: &mut World,
    player: Entity,
    row: &FishDropRow,
    limit: ItemLimitType,
) -> Vec<ItemCount> {
    let rolled = {
        let mut rng = world.resource_mut::<WorldRng>();
        fish_drop_items(row, &mut |bound| rng.below(bound))
    };

    item::limit_drop(world, player, &rolled, limit)
}

/// Each line drops on its share of the row's catches, `min` to `max` of the item.
fn fish_drop_items(row: &FishDropRow, below: &mut impl FnMut(u32) -> u32) -> Vec<ItemCount> {
    let mut items = Vec::new();
    for line in &row.drop_items {
        if below(row.catches) >= line.catches {
            continue;
        }
        let count = line.min + below(line.max - line.min + 1);
        items.push(ItemCount {
            item: line.item_id,
            count,
        });
    }

    items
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

pub(crate) const FISHING_USAGE: &str = "fishing cast <bait_id> [fish_entity_id]";

/// Official GM `FISHING CAST`, mid-cast too to skip the wait; the bite onward stays the client's.
pub(crate) fn console(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let (bait, target) = console_arg(args)?;
    let has_bait = item::count(world, player, bait) >= 1;

    let fish = fish_pool::cast_by_gm(world, player, bait, has_bait, target)
        .map_err(|retcode| format!("refused: {retcode:?}"))?;
    Ok(vec![format!("fish {} chose bait {bait}", fish.raw())])
}

fn console_arg(args: &[String]) -> Result<(ItemId, Option<EntityId>), String> {
    let usage = || format!("usage: {FISHING_USAGE}");
    let number = |arg: &String| arg.parse::<u32>().map_err(|_| usage());
    let (bait, fish) = match args {
        [cast, bait] if cast == "cast" => (bait, None),
        [cast, bait, fish] if cast == "cast" => (bait, Some(fish)),
        _ => return Err(usage()),
    };

    let target = fish.map(number).transpose()?.map(EntityId::from_raw);
    Ok((ItemId(number(bait)?), target))
}

/// `scene::retcode` takes the proto `Retcode`; world-gadget's steps answer with the types one.
fn retcode(result: Result<(), Retcode>) -> i32 {
    match result {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => retcode.0,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::trial::{self, GrantMode, TrialGrant};
    use open_shen_player_core::avatar::{AddNotify, ChooseAvatar, TrialId, by_id, obtain};
    use open_shen_proto::Packet;
    use open_shen_resources::{
        DropTables, FishDropItem, FishPoolRow, FishRow, GadgetTables, RewardRow, Table,
    };
    use open_shen_types::{AbilityHash, AvatarId, RewardId};
    use open_shen_world_ability::{GroupTarget, attach_ability_groups};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, HOST};
    use crate::login::born::tests::HERO;
    use crate::seam::facts::tests::{
        ALL_DIFFERENT, ANEMO, ELECTRO, FISHING, FISHING_GROUP, HYDRO, PYRO, ability_registry,
        embryo_sends, entity_id, field_team, loaded, obtained, resonance_pack,
    };

    const POOL: u32 = 1002;
    const FISH: u32 = 101;
    const REWARD: RewardId = RewardId(9101);
    const CITY: u32 = 2;
    const FISH_DROP: DropId = DropId(21);
    const POOL_DROP: DropId = DropId(31);

    fn line(item: u32, count: u32) -> ItemCount {
        ItemCount {
            item: ItemId(item),
            count,
        }
    }

    fn fish(reward_id: RewardId) -> FishRow {
        FishRow {
            id: FISH,
            reward_id,
            drop_id_list: vec![FISH_DROP],
            ..FishRow::default()
        }
    }

    fn pack(fish: FishRow) -> ResourcePack {
        pack_with(fish, Vec::new())
    }

    /// Pool `POOL` with a padding drop before its own; `REWARD` lists item 100 twice.
    fn pack_with(fish: FishRow, fish_drops: Vec<FishDropRow>) -> ResourcePack {
        let pool = FishPoolRow {
            id: POOL,
            city_id: CITY,
            drop_id_list: vec![DropId(0), POOL_DROP],
            ..FishPoolRow::default()
        };
        let reward = RewardRow {
            reward_id: REWARD,
            reward_item_list: vec![line(202, 50), line(100, 1), line(100, 2)],
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_gadget(GadgetTables {
            fish_pools: Table::from_rows("FishPoolExcelConfigData.json", vec![pool]).unwrap(),
            fish: Table::from_rows("FishExcelConfigData.json", vec![fish]).unwrap(),
            fish_drops: Table::from_rows("Server/FishDrop.json", fish_drops).unwrap(),
            ..GadgetTables::default()
        });
        pack.set_drops(DropTables {
            rewards: Table::from_rows("RewardExcelConfigData.json", vec![reward]).unwrap(),
            ..DropTables::default()
        });
        pack
    }

    fn catch(fish_id: u32) -> Catch {
        Catch {
            pool: Entity::PLACEHOLDER,
            pool_id: POOL,
            fish: Entity::PLACEHOLDER,
            fish_id,
        }
    }

    /// The minimal pack's only trial row, a copy of `HERO`.
    const TRIAL: TrialId = TrialId(1);

    #[test]
    fn fishing_takes_cast_a_bait_and_an_optional_fish() {
        let args = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();

        assert_eq!(
            console_arg(&args("cast 111023")),
            Ok((ItemId(111_023), None))
        );
        let named = Some(EntityId::from_raw(33_554_433));
        assert_eq!(
            console_arg(&args("cast 111023 33554433")),
            Ok((ItemId(111_023), named))
        );
        for bad in [
            "cast",
            "hook 111023",
            "cast bait",
            "cast 111023 fish",
            "cast 1 2 3",
        ] {
            assert!(console_arg(&args(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_swap_fields_the_traveler_before_the_handler_attaches_the_fishing_groups() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut world, player, AvatarId(HERO), reason, AddNotify::Skip);
        let traveler = by_id(&world, player, AvatarId(HERO)).unwrap();
        let traveler_guid = world.get::<ObjectGuid>(traveler).unwrap().0;
        world.entity_mut(player).insert(ChooseAvatar(traveler_guid));
        let lent = TrialGrant::Activity;
        let lead = trial::grant(&mut world, player, TRIAL, lent, GrantMode::Force);
        set_scene_team(&mut world, player, &[lead.unwrap().unwrap()]);

        let (mut react, limits) = (registry.build_react(), SettleLimits::default());
        settle(&mut world, registry.routes(), &mut react, limits);
        testing::sent(&mut world);

        swap_team(&mut world, player, Entity::PLACEHOLDER).unwrap();

        let leads: Vec<u64> = testing::sent(&mut world)
            .into_iter()
            .filter_map(|(_, packet)| match packet {
                Packet::SceneTeamUpdateNotify(update) => Some(update.scene_team_avatar_list),
                _ => None,
            })
            .flatten()
            .filter(|entry| entry.is_player_cur_avatar)
            .map(|entry| entry.avatar_guid)
            .collect();
        assert_eq!(leads, [traveler_guid.0]);
        assert!(world.get::<InScene>(traveler).is_some());
    }

    /// Four elements lose the all-different resonance once a second Anemo, the traveler, joins.
    #[test]
    fn a_swap_that_changes_the_resonance_updates_once_then_tells_the_stayers_then_attaches() {
        let registry = ability_registry();
        let mut world = testing::world(&registry, HOST);
        world.insert_resource(GameData(resonance_pack()));
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let traveler = obtained(&mut world, player, &[AvatarId(HERO)])[0];
        let traveler_guid = world.get::<ObjectGuid>(traveler).unwrap().0;
        world.entity_mut(player).insert(ChooseAvatar(traveler_guid));
        let team = field_team(
            &mut world,
            &registry,
            player,
            &[PYRO, HYDRO, ELECTRO, ANEMO],
        );
        loaded(&mut world, &team);
        testing::sent(&mut world);

        swap_team(&mut world, player, Entity::PLACEHOLDER).unwrap();
        let group = [FISHING_GROUP];
        attach_ability_groups(&mut world, player, GroupTarget::Avatars, group);
        let (mut react, limits) = (registry.build_react(), SettleLimits::default());
        settle(&mut world, registry.routes(), &mut react, limits);

        let traveler = entity_id(&world, traveler);
        let team: Vec<u32> = team
            .iter()
            .map(|avatar| entity_id(&world, *avatar))
            .collect();
        let mut expected: Vec<(&str, u32, Vec<AbilityHash>)> = Vec::new();
        for avatar in team.iter().chain([&traveler]) {
            expected.push(("team", *avatar, Vec::new()));
        }
        for avatar in &team {
            expected.push(("change", *avatar, Vec::new()));
        }
        for avatar in [&traveler].into_iter().chain(&team) {
            expected.push(("change", *avatar, vec![FISHING]));
        }
        let watched = [ALL_DIFFERENT, FISHING];
        assert_eq!(embryo_sends(testing::sent(&mut world), &watched), expected);
    }

    #[test]
    fn a_catch_owes_its_merged_reward_then_the_fishs_drops_before_the_pools() {
        let pack = pack(fish(REWARD));

        let pay = catch_pay(&pack, &catch(FISH));

        let expected = CatchPay {
            reward: vec![line(100, 3), line(202, 50)],
            fish_drop: None,
            drop_ids: vec![FISH_DROP, POOL_DROP],
            city: CityId(CITY),
        };
        assert_eq!(pay, Ok(expected));
    }

    /// Fish `FISH`'s `Server/FishDrop.json` row: item 300 on all 4 catches, 301 on 1 of them.
    fn fish_drop() -> FishDropRow {
        let item = |item_id, catches, min, max| FishDropItem {
            list: 6,
            item_id: ItemId(item_id),
            catches,
            min,
            max,
        };
        FishDropRow {
            fish_id: FISH,
            catches: 4,
            drop_items: vec![item(300, 4, 2, 2), item(301, 1, 1, 3)],
        }
    }

    #[test]
    fn a_fish_drop_row_stands_in_only_for_an_empty_drop_list() {
        let listed = pack_with(fish(REWARD), vec![fish_drop()]);
        let unlisted = FishRow {
            drop_id_list: Vec::new(),
            ..fish(REWARD)
        };
        let unlisted = pack_with(unlisted, vec![fish_drop()]);

        let listed = catch_pay(&listed, &catch(FISH)).unwrap();
        let unlisted = catch_pay(&unlisted, &catch(FISH)).unwrap();

        assert_eq!(listed.fish_drop, None);
        assert_eq!(unlisted.fish_drop, Some(fish_drop()));
        assert_eq!(unlisted.drop_ids, [POOL_DROP]);
    }

    #[test]
    fn a_fish_drop_line_drops_on_its_share_with_a_count_in_its_range() {
        let roll = |draws: &[u32]| {
            let mut draws = draws.iter().copied();
            let mut below = |bound: u32| {
                let draw = draws.next().expect("a draw for every roll");
                assert!(draw < bound, "draw {draw} out of {bound}");
                draw
            };
            fish_drop_items(&fish_drop(), &mut below)
        };

        assert_eq!(roll(&[3, 0, 0, 2]), [line(300, 2), line(301, 3)]);
        assert_eq!(roll(&[0, 0, 1]), [line(300, 2)]);
    }

    #[test]
    fn a_fish_without_a_reward_owes_only_the_drops() {
        let pack = pack(fish(RewardId(0)));

        let pay = catch_pay(&pack, &catch(FISH)).unwrap();

        assert!(pay.reward.is_empty());
        assert_eq!(pay.drop_ids, [FISH_DROP, POOL_DROP]);
    }

    #[test]
    fn a_reward_with_no_row_is_refused_as_a_full_bag() {
        let pack = pack(fish(RewardId(9999)));

        assert_eq!(catch_pay(&pack, &catch(FISH)), Err(NoPay::BagLimit));
    }

    #[test]
    fn a_fish_with_no_row_pays_nothing_and_names_no_reason() {
        let pack = pack(fish(REWARD));

        assert_eq!(catch_pay(&pack, &catch(FISH + 1)), Err(NoPay::NoRow));
    }

    #[test]
    fn the_grant_is_the_reward_then_the_drops_and_the_reply_lists_each_part() {
        let paid = Paid {
            reward: vec![line(100, 4)],
            drops: vec![line(202, 50)],
            talent: vec![line(100, 1)],
        };
        let mut rsp = FishBattleEndRsp::default();

        paid.fill(&mut rsp);

        assert_eq!(paid.granted(), [line(100, 4), line(202, 50)]);
        let ids = |params: &[ItemParam]| -> Vec<(u32, u32)> {
            params
                .iter()
                .map(|param| (param.item_id, param.count))
                .collect()
        };
        assert_eq!(ids(&rsp.reward_item_list), [(100, 4)]);
        assert_eq!(ids(&rsp.drop_item_list), [(202, 50)]);
        assert_eq!(ids(&rsp.talent_item_list), [(100, 1)]);
    }
}
