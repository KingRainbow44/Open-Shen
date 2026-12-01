use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AdjustWorldLevelReq, AdjustWorldLevelRsp, PropChangeReason, Retcode,
    TakePlayerLevelRewardReq, TakePlayerLevelRewardRsp,
};
use open_shen_resources::{
    ConstValues, LevelLockRow, OverflowTransformRow, PlayerLevelRow, Table, reward,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, MainQuestId, RewardId, UnixMillis};
use tracing::warn;

use super::cond::{self, CondKey, CondKind};
use super::open_state;
use super::props::{self, PlayerProp, PropNotify, level, prop, set_prop, write_prop};
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{ActionReason, check_and_record_reward, check_grant, grant};
use crate::team::facts::WorldFacts;

/// The adventure exp item, whose `OverflowTransformExcelConfigData` row converts the spill.
const PLAYER_EXP_ITEM: ItemId = ItemId(102);

/// Official `reward_taken_level_set_`: the levels whose reward was taken, not the pending ones.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelRewardsTaken(pub BTreeSet<u32>);

#[derive(Debug, PartialEq, Eq)]
pub struct ExpOutcome {
    pub old_level: u32,
    pub new_level: u32,
    /// The gain minus its spill: what the official result lists as item 102.
    pub absorbed: u32,
    /// What the spill converts to; 055's grant hands it out, `add_exp` grants nothing.
    pub converted: Vec<ItemCount>,
}

/// The level the player may reach now and the world level that unlocks.
#[derive(Debug, PartialEq, Eq)]
pub struct LevelLimits {
    pub level_cap: u32,
    pub world_level_limit: u32,
}

/// What `AdjustWorldLevelRsp` carries; the cooldown ends at `cd_over_secs`, Unix seconds.
#[derive(Debug, PartialEq, Eq)]
pub struct AdjustOutcome {
    pub old: u32,
    pub new: u32,
    pub cd_over_secs: u32,
}

/// `CONST_VALUE_WORLD_LEVEL_ADJUST`: [0] min limit, [1] cooldown hours, [2] pace, as 7.2 reads it.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldLevelAdjustRules {
    pub pace: u32,
    pub cooldown: Duration,
    pub min_limit: u32,
}

impl Default for WorldLevelAdjustRules {
    fn default() -> Self {
        Self {
            pace: 1,
            cooldown: Duration::from_secs(24 * 3600),
            min_limit: 2,
        }
    }
}

const WORLD_LEVEL_ADJUST: &str = "CONST_VALUE_WORLD_LEVEL_ADJUST";

impl WorldLevelAdjustRules {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let hours = consts.u32_at(WORLD_LEVEL_ADJUST, 1)?;
        Some(Self {
            pace: consts.u32_at(WORLD_LEVEL_ADJUST, 2)?,
            cooldown: Duration::from_secs(u64::from(hours) * 3600),
            min_limit: consts.u32_at(WORLD_LEVEL_ADJUST, 0)?,
        })
    }
}

/// One exp gain walked over the level table.
#[derive(Debug, PartialEq, Eq)]
pub struct ExpStep {
    pub level: u32,
    pub exp: u32,
    /// Exp past the game's max total exp, removed from `exp`.
    pub spilled: u64,
    /// The player was already at the max total exp before this gain.
    pub was_at_max: bool,
}

/// The official `tryLevelUp` walk: at `cap` every point stays stored, past the max total it spills.
pub fn apply_exp(
    table: &Table<PlayerLevelRow>,
    level: u32,
    exp: u32,
    gain: u32,
    cap: u32,
) -> ExpStep {
    let max_level = table.iter().map(|row| row.level).max().unwrap_or(1);
    let max_total = total_exp(table, max_level);
    let was_at_max = total_exp(table, level) + u64::from(exp) >= max_total;
    let mut level = level;
    let mut exp = u64::from(exp) + u64::from(gain);
    while let Some(row) = table.get(level) {
        if exp < u64::from(row.exp) || level >= max_level || level >= cap {
            break;
        }
        if !table.contains(level + 1) {
            warn!(
                "no player level {} in the table; exp stays at {level}",
                level + 1
            );
            break;
        }
        exp -= u64::from(row.exp);
        level += 1;
    }
    let over = (total_exp(table, level) + exp).saturating_sub(max_total);
    let spilled = over.min(exp);
    ExpStep {
        level,
        exp: u32::try_from(exp - spilled).unwrap_or(u32::MAX),
        spilled,
        was_at_max,
    }
}

/// `floor(spilled / transformBaseCount)` times each of the row's results.
pub fn overflow_items(row: &OverflowTransformRow, spilled: u64) -> Vec<ItemCount> {
    if row.transform_base_count == 0 {
        warn!(
            "the overflow row of {:?} has no base count; its spill is lost",
            row.transform_id
        );
        return Vec::new();
    }
    let times = spilled / u64::from(row.transform_base_count);
    if times == 0 {
        return Vec::new();
    }
    row.transform_results
        .iter()
        .map(|result| ItemCount {
            item: result.item,
            count: u32::try_from(times.saturating_mul(u64::from(result.count))).unwrap_or(u32::MAX),
        })
        .collect()
}

/// Official `calcWorldLevelLimit`: the level's band, one row higher at its cap once that row holds.
/// A next row with the band's own cap (7.2's world level 9) holds below the cap too (human).
pub fn level_limits(
    locks: &Table<LevelLockRow>,
    level: u32,
    finished: &dyn Fn(MainQuestId) -> bool,
) -> LevelLimits {
    let band_key = |row: &&LevelLockRow| (row.player_level_upper_limit, row.world_level);
    let band = locks
        .iter()
        .filter(|row| row.player_level_upper_limit >= level)
        .min_by_key(band_key)
        .or_else(|| locks.iter().max_by_key(band_key));
    let Some(band) = band else {
        return LevelLimits {
            level_cap: 0,
            world_level_limit: 0,
        };
    };
    let mut world_level_limit = band.world_level;
    let at_cap = level == band.player_level_upper_limit;
    let next = locks.get(band.world_level + 1);
    let same_cap =
        next.is_some_and(|row| row.player_level_upper_limit == band.player_level_upper_limit);
    if (at_cap || same_cap) && next.is_some_and(|row| unlocked(row, level, finished)) {
        world_level_limit += 1;
    }
    LevelLimits {
        level_cap: locks
            .get(world_level_limit)
            .map_or(0, |row| row.player_level_upper_limit),
        world_level_limit,
    }
}

fn unlocked(row: &LevelLockRow, level: u32, finished: &dyn Fn(MainQuestId) -> bool) -> bool {
    let quest = row.unlock_main_quest_id;
    level >= row.unlock_player_level && (quest.0 == 0 || finished(quest))
}

/// Official `addExp`: levels past each lifted cap, then rechecks open states and world level.
pub fn add_exp(
    world: &mut World,
    player: Entity,
    exp: u32,
    reason: ActionReasonType,
) -> ExpOutcome {
    let notify = Notify::Client(PropChangeReason::PLAYER_ADD_EXP);
    walk(world, player, exp, reason, notify)
}

/// The `Login` walk with no gain, silent as the official `onLogin` calls `tryLevelUp`.
pub(crate) fn refresh(world: &mut World, player: Entity) {
    walk(world, player, 0, ActionReasonType::NONE, Notify::Silent);
}

/// The walk with no gain a finished main quest needs, so exp kept at a lifted cap levels up.
pub(crate) fn recheck_limits(world: &mut World, player: Entity) {
    let notify = Notify::Client(PropChangeReason::FINISH_QUEST);
    walk(world, player, 0, ActionReasonType::NONE, notify);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notify {
    /// The level's reason; the exp reason turns `AVATAR_UPGRADE` once the level moved.
    Client(PropChangeReason),
    Silent,
}

impl Notify {
    fn props(self) -> PropNotify {
        match self {
            Self::Client(_) => PropNotify::Queued,
            Self::Silent => PropNotify::Silent,
        }
    }
}

fn walk(
    world: &mut World,
    player: Entity,
    gain: u32,
    reason: ActionReasonType,
    mut notify: Notify,
) -> ExpOutcome {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let old_level = level(world, player);
    let mut outcome = ExpOutcome {
        old_level,
        new_level: old_level,
        absorbed: 0,
        converted: Vec::new(),
    };
    let mut gain = gain;
    loop {
        let cap = limits_of(world, player, &tables.level_locks).level_cap;
        let before = (
            level(world, player),
            stored(world, player, PlayerProp::PlayerExp),
        );
        if !tables.player_levels.contains(before.0) {
            warn!(
                "no player level {} in the table; exp is left as stored",
                before.0
            );
            break;
        }
        let step = apply_exp(&tables.player_levels, before.0, before.1, gain, cap);
        if gain > 0 {
            let spilled = u32::try_from(step.spilled).unwrap_or(u32::MAX);
            outcome.absorbed = gain.saturating_sub(spilled);
            if step.was_at_max && converts(reason) {
                outcome.converted = tables
                    .overflow_transforms
                    .get(PLAYER_EXP_ITEM)
                    .map(|row| overflow_items(row, step.spilled))
                    .unwrap_or_default();
            }
            gain = 0;
        }
        store_step(world, player, before, &step, notify);
        if step.level != before.0 && notify != Notify::Silent {
            props::flush_prop_notifies(world, player);
            open_state::recheck(world, player, CondKind::PlayerLevel);
        }
        raise_world_level(world, player, &tables.level_locks, notify.props());
        if step.level == before.0 {
            break;
        }
        if notify != Notify::Silent {
            notify = Notify::Client(PropChangeReason::NONE);
        }
    }
    outcome.new_level = level(world, player);
    if outcome.new_level != old_level {
        let level_up = PlayerEventKind::LevelUp {
            old: old_level,
            new: outcome.new_level,
        };
        emit_player(world, player, level_up);
    }
    outcome
}

fn converts(reason: ActionReasonType) -> bool {
    reason != ActionReasonType::FORGE_RETURN && reason != ActionReasonType::OVERFLOW_TRANSFORM
}

/// Official `tryLevelUp` order: the level and its reason, then the exp and its reason.
fn store_step(
    world: &mut World,
    player: Entity,
    (old_level, old_exp): (u32, u32),
    step: &ExpStep,
    notify: Notify,
) {
    let props = notify.props();
    write_prop(
        world,
        player,
        PlayerProp::PlayerLevel,
        i64::from(step.level),
        props,
    );
    write_prop(
        world,
        player,
        PlayerProp::PlayerExp,
        i64::from(step.exp),
        props,
    );
    let Notify::Client(mut reason) = notify else {
        return;
    };
    if step.level != old_level {
        let (old, new) = (i64::from(old_level), i64::from(step.level));
        props::queue_reason(world, player, PlayerProp::PlayerLevel, old, new, reason);
        reason = PropChangeReason::AVATAR_UPGRADE;
    }
    if step.exp != old_exp {
        let (old, new) = (i64::from(old_exp), i64::from(step.exp));
        props::queue_reason(world, player, PlayerProp::PlayerExp, old, new, reason);
    }
}

/// Official `tryUpgradeWorldLevel`: a risen limit lifts the world level as far, keeping a lowering.
fn raise_world_level(
    world: &mut World,
    player: Entity,
    locks: &Table<LevelLockRow>,
    notify: PropNotify,
) {
    let limit = limits_of(world, player, locks).world_level_limit;
    let old_limit = stored(world, player, PlayerProp::WorldLevelLimit);
    if limit <= old_limit {
        return;
    }
    let old = stored(world, player, PlayerProp::WorldLevel);
    let new = limit.saturating_sub(old_limit.saturating_sub(old));
    write_prop(
        world,
        player,
        PlayerProp::WorldLevelLimit,
        i64::from(limit),
        notify,
    );
    write_prop(
        world,
        player,
        PlayerProp::WorldLevel,
        i64::from(new),
        notify,
    );
    if new != old {
        emit_player(
            world,
            player,
            PlayerEventKind::WorldLevelChanged { old, new },
        );
    }
}

/// Official `takePlayerLevelReward`: a reached level's reward, once, after the bag check.
pub fn take_level_reward(
    world: &mut World,
    player: Entity,
    level: u32,
) -> Result<RewardId, Retcode> {
    if level > props::level(world, player) {
        // Official answers 140 here, which the base enum names `PLAYER_NOT_ONLINE`.
        return Err(Retcode::PLAYER_NOT_ONLINE);
    }
    let taken = world.get::<LevelRewardsTaken>(player);
    if taken.is_some_and(|taken| taken.0.contains(&level)) {
        return Err(Retcode::REWARD_HAS_TAKEN);
    }

    let data = world.resource::<GameData>().0.clone();
    let reward_id = data
        .avatar()
        .player_levels
        .get(level)
        .map_or(RewardId(0), |row| row.reward_id);
    if reward_id.0 == 0 {
        return Err(Retcode::FAIL);
    }
    let items = reward::items(&data, reward_id).map_err(|_| Retcode::FAIL)?;
    let reason = ActionReason::limited(
        ActionReasonType::PLAYER_UPGRADE_REWARD,
        ItemLimitType::PLAYER_LEVEL_UPGRADE,
    );
    check_grant(world, player, &items, reason)?;

    let mut entity = world.entity_mut(player);
    let mut taken = entity.entry::<LevelRewardsTaken>().or_default().into_mut();
    taken.0.insert(level);

    if check_and_record_reward(world, player, reward_id, reason.item_limit) {
        grant(world, player, &items, reason);
    }
    Ok(reward_id)
}

/// Official `onTakePlayerLevelRewardReq`: the response echoes the level, never the reward.
pub(crate) fn on_take_level_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakePlayerLevelRewardReq,
) -> TakePlayerLevelRewardRsp {
    let taken = take_level_reward(world, ctx.player, req.level);
    TakePlayerLevelRewardRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        level: req.level,
        ..Default::default()
    }
}

/// Official `manualAdjustLevel`: only the limit, or the limit lowered by the pace.
pub fn adjust_world_level(
    world: &mut World,
    player: Entity,
    expect: u32,
    now: UnixMillis,
) -> Result<AdjustOutcome, Retcode> {
    let rules = *world.resource::<WorldLevelAdjustRules>();
    let limit = stored(world, player, PlayerProp::WorldLevelLimit);
    if rules.min_limit.saturating_add(rules.pace) > limit {
        return Err(Retcode::WORLD_LEVEL_ADJUST_MIN_LEVEL);
    }
    let now_secs = u32::try_from(now.0 / 1000).unwrap_or(u32::MAX);
    if now_secs <= stored(world, player, PlayerProp::WorldLevelAdjustCd) {
        return Err(Retcode::WORLD_LEVEL_ADJUST_CD);
    }
    let old = stored(world, player, PlayerProp::WorldLevel);
    let data = world.resource::<GameData>().0.clone();
    let target = expect == limit || expect.saturating_add(rules.pace) == limit;
    if expect == old || !data.avatar().level_locks.contains(expect) || !target {
        return Err(Retcode::FAIL);
    }
    let cooldown = u32::try_from(rules.cooldown.as_secs()).unwrap_or(u32::MAX);
    let cd_over_secs = now_secs.saturating_add(cooldown);
    let (old_value, new_value) = (i64::from(old), i64::from(expect));
    set_prop(world, player, PlayerProp::WorldLevel, new_value);
    let cd = i64::from(cd_over_secs);
    set_prop(world, player, PlayerProp::WorldLevelAdjustCd, cd);
    let reason = PropChangeReason::MANUAL_ADJUST_WORLD_LEVEL;
    let world_level = PlayerProp::WorldLevel;
    props::queue_reason(world, player, world_level, old_value, new_value, reason);
    let changed = PlayerEventKind::WorldLevelChanged { old, new: expect };
    emit_player(world, player, changed);
    Ok(AdjustOutcome {
        old,
        new: expect,
        cd_over_secs,
    })
}

/// Official `onAdjustWorldLevelReq`; its match and combat checks need world crates.
pub(crate) fn on_adjust_world_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AdjustWorldLevelReq,
) -> AdjustWorldLevelRsp {
    let player = ctx.player;
    let current = stored(world, player, PlayerProp::WorldLevel);
    let expect = req.expect_world_level;
    let facts = WorldFacts::of(world, player);
    let checked = if req.cur_world_level != current || expect == current || expect == 0 {
        Err(Retcode::FAIL)
    } else if facts.in_mp() {
        Err(Retcode::MP_IN_MP_MODE)
    } else if facts.in_dungeon {
        Err(Retcode::IS_IN_DUNGEON)
    } else {
        let now = world.resource::<WallClock>().now();
        adjust_world_level(world, player, expect, now)
    };
    match checked {
        Ok(outcome) => AdjustWorldLevelRsp {
            after_world_level: outcome.new,
            cd_over_time: outcome.cd_over_secs,
            ..Default::default()
        },
        Err(retcode) => AdjustWorldLevelRsp {
            retcode: retcode.0,
            ..Default::default()
        },
    }
}

fn limits_of(world: &World, player: Entity, locks: &Table<LevelLockRow>) -> LevelLimits {
    let finished = |quest: MainQuestId| {
        let kind = CondKind::MainQuestFinished;
        cond::eval(
            world,
            player,
            CondKey {
                kind,
                params: [quest.0, 0],
            },
        )
    };
    level_limits(locks, level(world, player), &finished)
}

fn stored(world: &World, player: Entity, prop_id: PlayerProp) -> u32 {
    u32::try_from(prop(world, player, prop_id).max(0)).unwrap_or(u32::MAX)
}

/// Exp from level 1 to the start of `level`, the official `total_exp` of its row.
fn total_exp(table: &Table<PlayerLevelRow>, level: u32) -> u64 {
    table
        .iter()
        .filter(|row| row.level < level)
        .map(|row| u64::from(row.exp))
        .sum()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{PlayerPropChangeReasonNotify, PlayerPropNotify};
    use open_shen_proto::{MessageKind, Packet};

    use super::*;
    use crate::basic::open_state::OpenStateId;
    use crate::basic::testing::{
        FINE_ORE, Harness, LEVEL_2_REWARD, NOW, PLAYER_EXP_7_2 as EXP_7_2,
    };
    use crate::item::count;

    const MAX_TOTAL: u32 = 1_880_200;

    // Not needless: 017 rows gain fields on another branch.
    #[allow(clippy::needless_update)]
    fn row(level: u32, exp: u32) -> PlayerLevelRow {
        PlayerLevelRow {
            level,
            exp,
            ..Default::default()
        }
    }

    fn table() -> Table<PlayerLevelRow> {
        let rows = (1..=60)
            .zip(EXP_7_2)
            .map(|(level, exp)| row(level, exp))
            .collect();
        Table::from_rows("PlayerLevelExcelConfigData.json", rows).unwrap()
    }

    fn step(level: u32, exp: u32, spilled: u64, was_at_max: bool) -> ExpStep {
        ExpStep {
            level,
            exp,
            spilled,
            was_at_max,
        }
    }

    #[test]
    fn apply_exp_crosses_each_threshold_of_the_7_2_table() {
        let table = table();
        assert_eq!(apply_exp(&table, 1, 0, 374, 60), step(1, 374, 0, false));
        assert_eq!(apply_exp(&table, 1, 0, 375, 60), step(2, 0, 0, false));
        assert_eq!(apply_exp(&table, 1, 0, 375 + 500, 60), step(3, 0, 0, false));
        assert_eq!(
            apply_exp(&table, 1, 100, 375 + 500 + 625, 60),
            step(4, 100, 0, false)
        );
    }

    #[test]
    fn exp_at_a_quest_locked_cap_is_all_kept_past_the_next_level() {
        let table = table();
        let gain = 2_825 + 3_425 + 100;
        assert_eq!(apply_exp(&table, 20, 0, gain, 20), step(20, gain, 0, false));
    }

    #[test]
    fn exp_kept_at_a_cap_levels_up_when_the_cap_lifts() {
        let table = table();
        let stored = 2_825 + 3_425 + 100;
        assert_eq!(
            apply_exp(&table, 20, stored, 0, 25),
            step(22, 100, 0, false)
        );
    }

    #[test]
    fn exp_at_level_sixty_is_all_spilled() {
        let table = table();
        assert_eq!(apply_exp(&table, 60, 0, 100, 60), step(60, 0, 100, true));
    }

    #[test]
    fn a_gain_near_u32_max_is_spilled_whole() {
        let table = table();
        let spilled = 40_000 + u64::from(u32::MAX) - 340_125;
        assert_eq!(
            apply_exp(&table, 59, 40_000, u32::MAX, 60),
            step(60, 0, spilled, false)
        );
    }

    #[test]
    fn a_gap_in_the_table_stops_the_walk_and_keeps_the_exp() {
        let rows = [(1, 375), (2, 500), (3, 625), (5, 10_000), (6, 0)]
            .into_iter()
            .map(|(level, exp)| row(level, exp))
            .collect();
        let table = Table::from_rows("PlayerLevelExcelConfigData.json", rows).unwrap();
        assert_eq!(apply_exp(&table, 3, 0, 700, 6), step(3, 700, 0, false));
    }

    #[test]
    fn a_gain_that_crosses_the_max_total_loses_its_spill() {
        let table = table();
        let to_max = 340_125 - 40_000;
        assert_eq!(
            apply_exp(&table, 59, 40_000, to_max + 500, 60),
            step(60, 0, 500, false)
        );
        let total_at_59: u32 = EXP_7_2[..58].iter().sum();
        assert_eq!(total_at_59 + 340_125, MAX_TOTAL);
    }

    fn harness_at(level: u32) -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
        harness.settle();
        harness.sent();
        harness
    }

    fn exp_of(harness: &Harness) -> i64 {
        prop(&harness.world, harness.player, PlayerProp::PlayerExp)
    }

    fn world_level_of(harness: &Harness) -> (i64, i64) {
        let world = &harness.world;
        (
            prop(world, harness.player, PlayerProp::WorldLevel),
            prop(world, harness.player, PlayerProp::WorldLevelLimit),
        )
    }

    fn mora(count: u32) -> Vec<ItemCount> {
        vec![ItemCount {
            item: ItemId(202),
            count,
        }]
    }

    fn locks() -> Table<LevelLockRow> {
        let rows = [
            (0, 20, 0, 0),
            (1, 25, 20, 0),
            (2, 30, 0, 25001),
            (3, 35, 30, 0),
        ]
        .into_iter()
        .map(|(world_level, cap, unlock_level, quest)| LevelLockRow {
            world_level,
            player_level_upper_limit: cap,
            unlock_player_level: unlock_level,
            unlock_main_quest_id: MainQuestId(quest),
        })
        .collect();
        Table::from_rows("PlayerLevelLockExcelConfigData.json", rows).unwrap()
    }

    fn limits(level_cap: u32, world_level_limit: u32) -> LevelLimits {
        LevelLimits {
            level_cap,
            world_level_limit,
        }
    }

    #[test]
    fn level_limits_need_both_the_level_and_the_quest() {
        let locks = locks();
        let none = |_: MainQuestId| false;
        let first = |quest: MainQuestId| quest == MainQuestId(25001);
        assert_eq!(level_limits(&locks, 19, &none), limits(20, 0));
        assert_eq!(level_limits(&locks, 20, &none), limits(25, 1));
        assert_eq!(level_limits(&locks, 25, &none), limits(25, 1));
        assert_eq!(level_limits(&locks, 25, &first), limits(30, 2));
        assert_eq!(level_limits(&locks, 30, &first), limits(35, 3));
        assert_eq!(level_limits(&locks, 30, &none), limits(35, 3));
    }

    #[test]
    fn the_7_2_world_level_nine_row_opens_at_rank_fifty_eight() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let locks = &data.avatar().level_locks;
        let finished = |quest: MainQuestId| quest == MainQuestId(25015);
        let none = |_: MainQuestId| false;
        assert_eq!(level_limits(locks, 57, &finished), limits(60, 8));
        assert_eq!(level_limits(locks, 58, &finished), limits(60, 9));
        assert_eq!(level_limits(locks, 60, &finished), limits(60, 9));
        assert_eq!(level_limits(locks, 58, &none), limits(60, 8));
    }

    #[test]
    fn overflow_converts_whole_base_counts_only() {
        let row = OverflowTransformRow {
            transform_id: PLAYER_EXP_ITEM,
            transform_base_count: 3,
            transform_results: mora(10),
        };
        assert_eq!(overflow_items(&row, 7), mora(20));
        assert!(overflow_items(&row, 2).is_empty());
    }

    #[test]
    fn an_overflow_row_without_a_base_count_converts_nothing() {
        let row = OverflowTransformRow {
            transform_id: PLAYER_EXP_ITEM,
            transform_base_count: 0,
            transform_results: mora(10),
        };
        assert!(overflow_items(&row, 100).is_empty());
    }

    #[test]
    fn an_overflow_past_u32_max_saturates_the_count() {
        let row = OverflowTransformRow {
            transform_id: PLAYER_EXP_ITEM,
            transform_base_count: 1,
            transform_results: mora(10),
        };
        assert_eq!(overflow_items(&row, u64::from(u32::MAX)), mora(u32::MAX));
    }

    #[test]
    fn spill_at_the_max_converts_at_ten_mora_per_exp() {
        let mut harness = harness_at(60);
        let player = harness.player;
        let outcome = add_exp(&mut harness.world, player, 100, ActionReasonType::GM);
        assert_eq!(outcome.converted, mora(1_000));
        assert_eq!(
            (outcome.old_level, outcome.new_level, outcome.absorbed),
            (60, 60, 0)
        );
        assert_eq!(exp_of(&harness), 0);
    }

    #[test]
    fn a_forge_return_spill_is_not_converted() {
        let mut harness = harness_at(60);
        let player = harness.player;
        let reason = ActionReasonType::FORGE_RETURN;
        assert!(
            add_exp(&mut harness.world, player, 100, reason)
                .converted
                .is_empty()
        );
    }

    #[test]
    fn a_transform_result_never_transforms_again() {
        let mut harness = harness_at(60);
        let player = harness.player;
        let reason = ActionReasonType::OVERFLOW_TRANSFORM;
        assert!(
            add_exp(&mut harness.world, player, 100, reason)
                .converted
                .is_empty()
        );
    }

    #[test]
    fn a_level_up_sends_the_prop_and_reason_notifies_and_opens_states() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let outcome = add_exp(&mut harness.world, player, 375 + 10, ActionReasonType::GM);
        assert_eq!(
            (outcome.old_level, outcome.new_level, outcome.absorbed),
            (1, 2, 385)
        );
        assert_eq!(exp_of(&harness), 10);
        harness.settle();
        let sent = harness.sent();
        let position = |kind| {
            sent.iter()
                .position(|packet| packet.kind() == kind)
                .unwrap()
        };
        assert!(
            position(MessageKind::PlayerPropNotify) < position(MessageKind::OpenStateChangeNotify)
        );
        let props = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::PlayerPropNotify)
            .map(|packet| PlayerPropNotify::try_from(packet.clone()).unwrap().prop_map)
            .unwrap();
        assert_eq!(props[&PlayerProp::PlayerLevel.id()].val, 2);
        assert_eq!(props[&PlayerProp::PlayerExp.id()].val, 10);
        assert_eq!(
            reasons(&sent),
            [
                (
                    PlayerProp::PlayerLevel.id(),
                    PropChangeReason::PLAYER_ADD_EXP,
                    2.0
                ),
                (
                    PlayerProp::PlayerExp.id(),
                    PropChangeReason::AVATAR_UPGRADE,
                    10.0
                ),
            ]
        );
        assert!(crate::basic::is_open(
            &harness.world,
            player,
            OpenStateId(30)
        ));
        assert!(
            harness
                .events()
                .contains(&PlayerEventKind::LevelUp { old: 1, new: 2 })
        );
    }

    fn reasons(sent: &[Packet]) -> Vec<(u32, PropChangeReason, f32)> {
        sent.iter()
            .filter(|packet| packet.kind() == MessageKind::PlayerPropChangeReasonNotify)
            .map(|packet| {
                let notify = PlayerPropChangeReasonNotify::try_from(packet.clone()).unwrap();
                (notify.prop_type, notify.reason, notify.cur_value)
            })
            .collect()
    }

    #[test]
    fn exp_past_a_quest_lock_waits_for_the_quest_then_levels_up_twice() {
        let mut harness = harness_at(25);
        let player = harness.player;
        let gain = EXP_7_2[24] + EXP_7_2[25] + 50;
        let outcome = add_exp(&mut harness.world, player, gain, ActionReasonType::GM);
        assert_eq!(outcome.new_level, 25);
        assert_eq!(exp_of(&harness), i64::from(gain));
        harness.settle();
        harness.sent();

        harness.finish_quest(25001);
        open_state::recheck(&mut harness.world, player, CondKind::MainQuestFinished);
        assert_eq!(level(&harness.world, player), 27);
        assert_eq!(exp_of(&harness), 50);
        assert_eq!(world_level_of(&harness), (2, 2));
        harness.settle();
        assert_eq!(
            reasons(&harness.sent()),
            [
                (
                    PlayerProp::PlayerLevel.id(),
                    PropChangeReason::FINISH_QUEST,
                    27.0
                ),
                (
                    PlayerProp::PlayerExp.id(),
                    PropChangeReason::AVATAR_UPGRADE,
                    50.0
                ),
            ]
        );
    }

    #[test]
    fn crossing_level_twenty_lifts_the_cap_and_raises_the_world_level() {
        let mut harness = harness_at(19);
        let player = harness.player;
        let gain = EXP_7_2[18] + EXP_7_2[19] + 1;
        let outcome = add_exp(&mut harness.world, player, gain, ActionReasonType::GM);
        assert_eq!(outcome.new_level, 21);
        assert_eq!(world_level_of(&harness), (1, 1));
        harness.settle();
        assert!(
            harness
                .events()
                .contains(&PlayerEventKind::WorldLevelChanged { old: 0, new: 1 })
        );
    }

    #[test]
    fn login_levels_up_exp_kept_at_a_cap_that_lifted_offline() {
        let mut harness = harness_at(25);
        let player = harness.player;
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::PlayerExp,
            i64::from(EXP_7_2[24]),
        );
        harness.settle();
        harness.sent();
        harness.finish_quest(25001);
        harness.login();
        assert_eq!(level(&harness.world, player), 26);
        assert_eq!(exp_of(&harness), 0);
        assert_no_prop_notifies(&mut harness);
    }

    fn assert_no_prop_notifies(harness: &mut Harness) {
        let props = [
            MessageKind::PlayerPropNotify,
            MessageKind::PlayerPropChangeReasonNotify,
        ];
        assert!(
            !harness
                .sent()
                .iter()
                .any(|packet| props.contains(&packet.kind()))
        );
    }

    fn set_world_level(harness: &mut Harness, world_level: i64, limit: i64) {
        let player = harness.player;
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::WorldLevel,
            world_level,
        );
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::WorldLevelLimit,
            limit,
        );
        harness.settle();
        harness.sent();
    }

    #[test]
    fn a_login_at_rank_forty_five_without_quests_raises_an_old_save_to_world_level_five() {
        let mut harness = harness_at(45);
        assert_eq!(world_level_of(&harness), (0, 0));
        harness.login();
        assert_eq!(world_level_of(&harness), (5, 5));
        assert_eq!(level(&harness.world, harness.player), 45);
    }

    #[test]
    fn a_login_keeps_a_world_level_lowered_below_its_limit() {
        let mut harness = harness_at(45);
        set_world_level(&mut harness, 3, 5);
        harness.login();
        assert_eq!(world_level_of(&harness), (3, 5));
    }

    #[test]
    fn a_risen_limit_raises_a_lowered_world_level_by_as_much() {
        let mut harness = harness_at(45);
        set_world_level(&mut harness, 3, 4);
        harness.login();
        assert_eq!(world_level_of(&harness), (4, 5));
    }

    const HOUR_MS: u64 = 3_600_000;
    const DAY_SECS: u32 = 86_400;

    fn at_hours(hours: u64) -> UnixMillis {
        UnixMillis(NOW.0 + hours * HOUR_MS)
    }

    fn secs(at: UnixMillis) -> u32 {
        u32::try_from(at.0 / 1000).unwrap()
    }

    /// Rank 45 with no quests: world level 5, its limit.
    fn at_world_level_five() -> Harness {
        let mut harness = harness_at(45);
        harness.login();
        harness.sent();
        assert_eq!(world_level_of(&harness), (5, 5));
        harness
    }

    fn adjust(
        harness: &mut Harness,
        expect: u32,
        now: UnixMillis,
    ) -> Result<AdjustOutcome, Retcode> {
        let player = harness.player;
        adjust_world_level(&mut harness.world, player, expect, now)
    }

    #[test]
    fn world_level_can_be_lowered_by_one_and_not_again_within_the_cooldown() {
        let mut harness = at_world_level_five();
        let lowered = AdjustOutcome {
            old: 5,
            new: 4,
            cd_over_secs: secs(NOW) + DAY_SECS,
        };
        assert_eq!(adjust(&mut harness, 4, NOW), Ok(lowered));
        assert_eq!(world_level_of(&harness), (4, 5));
        let cd = prop(
            &harness.world,
            harness.player,
            PlayerProp::WorldLevelAdjustCd,
        );
        assert_eq!(cd, i64::from(secs(NOW) + DAY_SECS));
        harness.settle();
        assert!(
            harness
                .events()
                .contains(&PlayerEventKind::WorldLevelChanged { old: 5, new: 4 })
        );
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(Packet::kind).collect();
        let props_at = kinds
            .iter()
            .position(|kind| *kind == MessageKind::PlayerPropNotify);
        let reason_at = kinds
            .iter()
            .position(|kind| *kind == MessageKind::PlayerPropChangeReasonNotify);
        assert!(props_at.unwrap() < reason_at.unwrap());
        let reason = PlayerPropChangeReasonNotify::try_from(sent[reason_at.unwrap()].clone());
        let reason = reason.unwrap();
        assert_eq!(reason.prop_type, PlayerProp::WorldLevel.id());
        assert_eq!(reason.reason, PropChangeReason::MANUAL_ADJUST_WORLD_LEVEL);
        assert_eq!((reason.old_value, reason.cur_value), (5.0, 4.0));

        let cooldown = Err(Retcode::WORLD_LEVEL_ADJUST_CD);
        assert_eq!(adjust(&mut harness, 5, at_hours(1)), cooldown);
        assert_eq!(adjust(&mut harness, 5, at_hours(24)), cooldown);
        assert_eq!(world_level_of(&harness), (4, 5));
    }

    #[test]
    fn world_level_is_restored_to_the_limit_after_the_cooldown() {
        let mut harness = at_world_level_five();
        adjust(&mut harness, 4, NOW).unwrap();
        let later = UnixMillis(at_hours(24).0 + 1000);
        let restored = AdjustOutcome {
            old: 4,
            new: 5,
            cd_over_secs: secs(later) + DAY_SECS,
        };
        assert_eq!(adjust(&mut harness, 5, later), Ok(restored));
        assert_eq!(world_level_of(&harness), (5, 5));
        harness.login();
        assert_eq!(world_level_of(&harness), (5, 5));
    }

    #[test]
    fn only_the_limit_and_the_pace_below_it_are_accepted() {
        let mut harness = at_world_level_five();
        for refused in [5, 3, 2, 0, 10] {
            assert_eq!(adjust(&mut harness, refused, NOW), Err(Retcode::FAIL));
        }
        assert_eq!(world_level_of(&harness), (5, 5));
        assert_eq!(
            adjust(&mut harness, 4, NOW).map(|outcome| outcome.new),
            Ok(4)
        );
    }

    #[test]
    fn a_limit_below_the_min_limit_plus_the_pace_cannot_be_adjusted() {
        let mut harness = harness_at(25);
        harness.login();
        assert_eq!(world_level_of(&harness), (1, 1));
        let refused = Err(Retcode::WORLD_LEVEL_ADJUST_MIN_LEVEL);
        assert_eq!(adjust(&mut harness, 0, NOW), refused);
        set_world_level(&mut harness, 2, 2);
        assert_eq!(adjust(&mut harness, 1, NOW), refused);

        let mut harness = harness_at(30);
        harness.login();
        assert_eq!(world_level_of(&harness), (3, 3));
        assert_eq!(adjust(&mut harness, 1, NOW), Err(Retcode::FAIL));
        assert_eq!(
            adjust(&mut harness, 2, NOW).map(|outcome| outcome.new),
            Ok(2)
        );
    }

    fn request(harness: &mut Harness, cur: u32, expect: u32) -> AdjustWorldLevelRsp {
        let ctx = harness.ctx();
        let req = AdjustWorldLevelReq {
            cur_world_level: cur,
            expect_world_level: expect,
            ..Default::default()
        };
        on_adjust_world_level(&mut harness.world, &ctx, req)
    }

    #[test]
    fn the_adjust_request_is_refused_in_co_op_and_in_a_dungeon() {
        let mut harness = at_world_level_five();
        let player = harness.player;
        assert_eq!(request(&mut harness, 4, 3).retcode, Retcode::FAIL.0);
        assert_eq!(request(&mut harness, 5, 3).retcode, Retcode::FAIL.0);
        assert_eq!(request(&mut harness, 5, 0).retcode, Retcode::FAIL.0);
        assert_eq!(request(&mut harness, 5, 5).retcode, Retcode::FAIL.0);

        let co_op = WorldFacts {
            players: 2,
            ..WorldFacts::default()
        };
        harness.world.entity_mut(player).insert(co_op);
        assert_eq!(
            request(&mut harness, 5, 4).retcode,
            Retcode::MP_IN_MP_MODE.0
        );
        let dungeon = WorldFacts {
            in_dungeon: true,
            ..WorldFacts::default()
        };
        harness.world.entity_mut(player).insert(dungeon);
        assert_eq!(
            request(&mut harness, 5, 4).retcode,
            Retcode::IS_IN_DUNGEON.0
        );
        assert_eq!(world_level_of(&harness), (5, 5));

        harness
            .world
            .entity_mut(player)
            .insert(WorldFacts::default());
        let rsp = request(&mut harness, 5, 4);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.after_world_level, 4);
        assert_eq!(rsp.cd_over_time, secs(NOW) + DAY_SECS);
    }

    fn taken(harness: &Harness) -> Vec<u32> {
        let taken = harness.world.get::<LevelRewardsTaken>(harness.player);
        taken.map_or(Vec::new(), |taken| taken.0.iter().copied().collect())
    }

    #[test]
    fn a_reached_level_s_reward_is_granted_once() {
        let mut harness = harness_at(2);
        let player = harness.player;

        let taken_reward = take_level_reward(&mut harness.world, player, 2);
        assert_eq!(taken_reward, Ok(LEVEL_2_REWARD));
        assert_eq!(count(&harness.world, player, ItemId(202)), 10_000);
        assert_eq!(count(&harness.world, player, FINE_ORE), 3);
        assert_eq!(taken(&harness), [2]);
        harness.settle();
        let obtained = harness.events().into_iter().any(|event| {
            matches!(event, PlayerEventKind::ItemsObtained { reason, .. }
                if reason == ActionReasonType::PLAYER_UPGRADE_REWARD)
        });
        assert!(obtained);

        let again = take_level_reward(&mut harness.world, player, 2);
        assert_eq!(again, Err(Retcode::REWARD_HAS_TAKEN));
        assert_eq!(count(&harness.world, player, ItemId(202)), 10_000);
    }

    #[test]
    fn a_level_above_the_player_s_answers_the_official_140() {
        let mut harness = harness_at(1);
        let player = harness.player;
        let refused = take_level_reward(&mut harness.world, player, 2);
        assert_eq!(refused, Err(Retcode(140)));
        assert!(taken(&harness).is_empty());
    }

    #[test]
    fn a_level_without_a_reward_or_its_row_fails() {
        let mut harness = harness_at(60);
        let player = harness.player;
        for level in [0, 1, 4] {
            let refused = take_level_reward(&mut harness.world, player, level);
            assert_eq!(refused, Err(Retcode::FAIL), "level {level}");
        }
        assert!(taken(&harness).is_empty());
    }

    #[test]
    fn a_reward_whose_merged_lines_pass_u32_fails_and_grants_nothing() {
        let mut harness = harness_at(5);
        let player = harness.player;
        let refused = take_level_reward(&mut harness.world, player, 5);
        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(taken(&harness).is_empty());
        assert_eq!(count(&harness.world, player, FINE_ORE), 0);
    }

    #[test]
    fn a_reward_the_bag_check_refuses_stays_untaken() {
        let mut harness = harness_at(3);
        let player = harness.player;
        let refused = take_level_reward(&mut harness.world, player, 3);
        assert_eq!(refused, Err(Retcode::RESIN_EXCEED_LIMIT));
        assert!(taken(&harness).is_empty());
        assert_eq!(count(&harness.world, player, ItemId(106)), 0);
    }

    #[test]
    fn the_take_request_answers_with_the_level_alone() {
        let mut harness = harness_at(2);
        let ctx = harness.ctx();
        let req = TakePlayerLevelRewardReq {
            level: 2,
            ..Default::default()
        };
        let rsp = on_take_level_reward(&mut harness.world, &ctx, req.clone());
        let expected = TakePlayerLevelRewardRsp {
            level: 2,
            ..Default::default()
        };
        assert_eq!(rsp, expected);

        let again = on_take_level_reward(&mut harness.world, &ctx, req);
        let refused = TakePlayerLevelRewardRsp {
            retcode: Retcode::REWARD_HAS_TAKEN.0,
            level: 2,
            ..Default::default()
        };
        assert_eq!(again, refused);
    }

    #[test]
    fn a_taken_level_survives_a_save() {
        let mut harness = harness_at(2);
        let player = harness.player;
        take_level_reward(&mut harness.world, player, 2).unwrap();
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        let player = restored.player;
        let again = take_level_reward(&mut restored.world, player, 2);
        assert_eq!(again, Err(Retcode::REWARD_HAS_TAKEN));
    }

    #[test]
    // Not needless: 017 rows gain fields on another branch.
    #[allow(clippy::needless_update)]
    fn world_level_adjust_rules_read_the_7_2_const_values() {
        let row = open_shen_resources::ConstValueRow {
            name: "CONST_VALUE_WORLD_LEVEL_ADJUST".to_owned(),
            value: ["2", "24", "1", "", "", ""].map(str::to_owned).to_vec(),
            ..Default::default()
        };
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap();
        let rules = WorldLevelAdjustRules {
            pace: 1,
            cooldown: Duration::from_secs(24 * 3600),
            min_limit: 2,
        };
        assert_eq!(WorldLevelAdjustRules::from_consts(&consts), Some(rules));
        assert_eq!(WorldLevelAdjustRules::default(), rules);
    }

    #[test]
    fn a_login_with_nothing_to_gain_changes_nothing() {
        let mut harness = harness_at(5);
        harness.login();
        assert_no_prop_notifies(&mut harness);
        assert_eq!(level(&harness.world, harness.player), 5);
        assert!(
            !harness
                .events()
                .iter()
                .any(|kind| matches!(kind, PlayerEventKind::LevelUp { .. }))
        );
    }
}
