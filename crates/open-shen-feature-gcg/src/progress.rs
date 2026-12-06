//! Invokation level and experience.

use std::collections::BTreeMap;
use std::sync::Once;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::{is_open, open_state};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_quest::event::ParentQuestStateChanged;
use open_shen_player_quest::parent_state;
use open_shen_player_quest::state::ParentQuestState;
use open_shen_proto::game::{
    ActionReasonType, GCGBasicDataNotify, GCGGrowthLevelNotify, GCGGrowthLevelRewardNotify,
    GCGGrowthLevelTakeRewardReq, GCGGrowthLevelTakeRewardRsp,
};
use open_shen_resources::{GcgLevelLockRow, GcgLevelRow, QuestTables, Table, reward};
use open_shen_types::{ItemId, ItemLimitType, MainQuestId, Retcode, RewardId, Uid};
use tracing::{debug, info};

use crate::LEVEL_OPEN_STATE;
use crate::model::GcgProgress;
use crate::unlock;

/// Invokation exp, a virtual item player-core reports but never stores.
pub const GCG_EXP: ItemId = ItemId(146);

/// What a level-up reads: the level rows, the lock rows and whether a lock's quest is done.
pub struct Growth<'a> {
    pub levels: &'a Table<GcgLevelRow>,
    /// The main quest each held level waits on.
    pub locks: &'a BTreeMap<u32, MainQuestId>,
    pub passed: &'a dyn Fn(MainQuestId) -> bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExpGain {
    /// Each level reached, in order.
    pub levels: Vec<u32>,
    pub overflow: ExpOverflow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExpOverflow {
    #[default]
    None,
    /// Official `tryAcceptQuestByCond(QUEST_COND_GCG_EXP_OVERFLOW)` is due.
    AtLevelLock,
}

/// The `GCG_EXP_OVERFLOW` accepts are due; the seam re-runs them.
#[derive(Clone, Copy, Debug)]
pub struct GcgExpOverflowed {
    pub uid: Uid,
}

impl Event for GcgExpOverflowed {}

/// Official `GCGLevelUpEvent`, from `onLevelUp`; the seam hands it to the global watchers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgLeveledUp {
    pub uid: Uid,
    pub before: u32,
    pub after: u32,
}

impl Event for GcgLeveledUp {}

/// Official `GCGBasic::addExp`, the bar capped at the max level; `None` where it skips the notify.
pub fn add_exp(progress: &mut GcgProgress, growth: &Growth, exp: u32) -> Option<ExpGain> {
    progress.level = progress.level.max(1);
    if progress.level >= max_level(growth.levels) {
        return None;
    }

    let cap = exp_to_max(growth.levels, progress.level);
    progress.exp = progress.exp.saturating_add(exp).min(cap);
    let row = growth.levels.get(progress.level)?;
    if progress.exp < row.exp {
        return Some(ExpGain::default());
    }

    let held = growth.locks.contains_key(&progress.level);
    let mut gain = try_level_up(progress, growth);
    if held {
        gain.overflow = ExpOverflow::AtLevelLock;
    }

    Some(gain)
}

/// Official `GCGBasic::tryLevelUp`: a lock row holds its level until its main quest is finished.
pub fn try_level_up(progress: &mut GcgProgress, growth: &Growth) -> ExpGain {
    let mut gain = ExpGain::default();
    let max_level = max_level(growth.levels);
    let Some(mut row) = growth.levels.get(progress.level) else {
        return gain;
    };
    if progress.exp < row.exp {
        return gain;
    }

    while progress.exp >= row.exp && progress.level < max_level {
        let lock = growth.locks.get(&progress.level);
        if lock.is_some_and(|main| !(growth.passed)(*main)) {
            break;
        }
        let Some(next) = growth.levels.get(progress.level + 1) else {
            break;
        };

        progress.exp -= row.exp;
        progress.level += 1;
        gain.levels.push(progress.level);
        row = next;
    }

    if growth.locks.contains_key(&progress.level) {
        gain.overflow = ExpOverflow::AtLevelLock;
    }

    gain
}

/// The level locks this pack enforces, keyed by the level each holds.
#[derive(Resource, Default)]
pub(crate) struct LevelLocks(BTreeMap<u32, MainQuestId>);

/// A lock whose main's first step has no accept data would hold forever, so it is skipped.
pub fn held_locks(
    locks: &Table<GcgLevelLockRow>,
    quests: &QuestTables,
) -> BTreeMap<u32, MainQuestId> {
    locks
        .iter()
        .filter(|lock| first_step_has_accept_data(quests, lock.unlock_main_quest_id))
        .map(|lock| (lock.unlock_level, lock.unlock_main_quest_id))
        .collect()
}

fn first_step_has_accept_data(quests: &QuestTables, main: MainQuestId) -> bool {
    let first = quests.subs_of(main).first();
    let row = first.and_then(|&id| quests.subs.get(id));
    row.is_some_and(|row| row.accept.is_some())
}

/// Every world runs `init` over the one shared pack, so the skipped locks are logged once.
static SKIPPED_LOGGED: Once = Once::new();

/// Installs `LevelLocks`, logging each lock left out.
pub(crate) fn install_locks(world: &mut World) {
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.gcg().level_locks;
    let held = held_locks(rows, data.quest());
    SKIPPED_LOGGED.call_once(|| {
        let skipped = rows
            .iter()
            .filter(|lock| !held.contains_key(&lock.unlock_level));
        for lock in skipped {
            info!(
                "card game level {} not locked: main quest {} has no accept data for its first step",
                lock.unlock_level, lock.unlock_main_quest_id.0
            );
        }
    });

    world.insert_resource(LevelLocks(held));
}

/// Official `getMaxLevel`: the highest level row.
fn max_level(levels: &Table<GcgLevelRow>) -> u32 {
    levels.iter().map(|row| row.level).max().unwrap_or(0)
}

/// Official `getMaxExp`: the exp from the start of `level` to the max level.
fn exp_to_max(levels: &Table<GcgLevelRow>, level: u32) -> u32 {
    (level..)
        .map_while(|level| levels.get(level))
        .fold(0, |total: u32, row| total.saturating_add(row.exp))
}

/// Official `GCGBasic::isExpOverflow`: below the current level, or at it with a full bar.
pub fn is_exp_overflow(progress: &GcgProgress, levels: &Table<GcgLevelRow>, level: u32) -> bool {
    if level != progress.level {
        return level < progress.level;
    }
    levels.get(level).is_some_and(|row| progress.exp >= row.exp)
}

/// `is_exp_overflow` of the player's progress, which `GCG_EXP_OVERFLOW` reads.
pub fn exp_overflow(world: &World, player: Entity, level: u32) -> bool {
    let Some(progress) = world.get::<GcgProgress>(player) else {
        return false;
    };
    let data = world.resource::<GameData>();
    is_exp_overflow(progress, &data.0.gcg().levels, level)
}

/// The `CondKind::GcgLevel` evaluator: param 0 is the level needed.
pub(crate) fn level_cond(world: &World, player: Entity, params: [u32; 2]) -> bool {
    world
        .get::<GcgProgress>(player)
        .is_some_and(|progress| progress.level >= params[0])
}

/// Adds `exp` once the level's open state is open; official runs the level-up before the notify.
pub(crate) fn gain_exp(world: &mut World, player: Entity, uid: Uid, exp: u32) {
    if !is_open(world, player, LEVEL_OPEN_STATE) {
        debug!("{uid} dropped {exp} card game exp: the level is not open");
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let mut progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    let passed = |main| parent_finished(world, player, main);
    let growth = Growth {
        levels: &data.gcg().levels,
        locks: &world.resource::<LevelLocks>().0,
        passed: &passed,
    };
    let Some(gain) = add_exp(&mut progress, &growth, exp) else {
        return;
    };

    let notify = growth_notify(&progress);
    world.entity_mut(player).insert(progress);
    after_gain(world, player, uid, &gain);
    send(world, Recipient::Player(uid), notify);
}

/// Official `GCGBasic::onGMSetLevel`: the level needs its row and the bar empties; the old level.
pub fn set_level(
    progress: &mut GcgProgress,
    levels: &Table<GcgLevelRow>,
    level: u32,
) -> Option<u32> {
    levels.get(level)?;

    let old = progress.level;
    progress.level = level;
    progress.exp = 0;

    Some(old)
}

/// The console's `gcg level`: `set_level`, level-up hooks only if it rose; false without a row.
pub fn gm_set_level(world: &mut World, player: Entity, uid: Uid, level: u32) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let mut progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    let Some(old) = set_level(&mut progress, &data.gcg().levels, level) else {
        return false;
    };

    let notify = growth_notify(&progress);
    world.entity_mut(player).insert(progress);
    if old < level {
        on_level_up(world, player, uid, old, level);
    }
    send(world, Recipient::Player(uid), notify);

    true
}

/// Official `onFinishParentQuestEvent`: a lock's quest done lets the held level go up.
pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let locks = &world.resource::<LevelLocks>().0;
    if !locks.values().any(|main| *main == event.main_id) {
        return;
    }
    let Some(mut progress) = world.get::<GcgProgress>(player).cloned() else {
        return;
    };

    let passed = |main| parent_finished(world, player, main);
    let growth = Growth {
        levels: &data.gcg().levels,
        locks,
        passed: &passed,
    };
    let gain = try_level_up(&mut progress, &growth);

    let notify = growth_notify(&progress);
    world.entity_mut(player).insert(progress);
    after_gain(world, player, event.uid, &gain);
    if !gain.levels.is_empty() {
        send(world, Recipient::Player(event.uid), notify);
    }
}

/// Official `isParentQuestOnceFinished`.
pub(crate) fn parent_finished(world: &World, player: Entity, main: MainQuestId) -> bool {
    parent_state(world, player, main) == Some(ParentQuestState::Finished)
}

fn growth_notify(progress: &GcgProgress) -> GCGGrowthLevelNotify {
    GCGGrowthLevelNotify {
        level: progress.level,
        exp: progress.exp,
        ..GCGGrowthLevelNotify::default()
    }
}

fn after_gain(world: &mut World, player: Entity, uid: Uid, gain: &ExpGain) {
    if let (Some(first), Some(last)) = (gain.levels.first(), gain.levels.last()) {
        on_level_up(world, player, uid, first - 1, *last);
    }
    if gain.overflow == ExpOverflow::AtLevelLock {
        emit(world, GcgExpOverflowed { uid });
    }
}

/// Official `onLevelStateOpen` after it raised the level to 1.
pub(crate) fn on_level_opened(world: &mut World, player: Entity, uid: Uid) {
    on_level_up(world, player, uid, 0, 1);

    let progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    send(world, Recipient::Player(uid), basic_notify(&progress));
}

/// Official `GCGBasic::onLevelUp`: deck slots, world and boss challenges, tavern, open states.
fn on_level_up(world: &mut World, player: Entity, uid: Uid, before: u32, after: u32) {
    if crate::unlock_slots(world, player) {
        crate::send_deck_data(world, player, uid);
    }
    unlock::on_level_up(world, player, uid);
    crate::tavern::on_level_up(world, player, uid);
    crate::week::on_level_up(world, player, uid);
    open_state::recheck(world, player, CondKind::GcgLevel);
    emit(world, GcgLeveledUp { uid, before, after });
}

/// Official `GCGBasic::takeLevelReward`'s checks, in its order: the reward of a reached level.
pub fn level_reward(
    progress: &GcgProgress,
    levels: &Table<GcgLevelRow>,
    level: u32,
) -> Result<RewardId, Retcode> {
    if progress.level < level {
        return Err(Retcode::GCG_LEVEL_REWARD_LEVEL_ERROR);
    }
    if progress.level_rewards.contains(&level) {
        return Err(Retcode::GCG_LEVEL_REWARD_ALREADY_TAKEN);
    }
    let Some(row) = levels.get(level) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    if row.reward_id == RewardId(0) {
        return Err(Retcode::GCG_LEVEL_REWARD_NO_REWARD);
    }

    Ok(row.reward_id)
}

/// Official `onGCGGrowthLevelTakeRewardReq`: the reply echoes the level, refused or not.
pub(crate) fn on_take_level_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGGrowthLevelTakeRewardReq,
) -> GCGGrowthLevelTakeRewardRsp {
    let retcode = match take_level_reward(world, ctx.player, ctx.uid, req.level) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    GCGGrowthLevelTakeRewardRsp {
        retcode: retcode.0,
        level: req.level,
        ..GCGGrowthLevelTakeRewardRsp::default()
    }
}

/// Marks the level taken before the grant, then lists every taken level, as official.
fn take_level_reward(
    world: &mut World,
    player: Entity,
    uid: Uid,
    level: u32,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    let reward_id = level_reward(&progress, &data.gcg().levels, level)?;
    let items = reward::items(&data, reward_id).map_err(|error| {
        debug!("{uid} cannot take card game level {level}'s reward: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::GCG_LEVEL_REWARD,
        ItemLimitType::GCG_LEVEL_REWARD,
    );
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    progress.level_rewards.insert(level);
    let notify = GCGGrowthLevelRewardNotify {
        level_reward_taken_list: progress.level_rewards.iter().copied().collect(),
        ..GCGGrowthLevelRewardNotify::default()
    };
    world.entity_mut(player).insert(progress);
    if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    send(world, Recipient::Player(uid), notify);

    Ok(())
}

pub(crate) fn basic_notify(progress: &GcgProgress) -> GCGBasicDataNotify {
    GCGBasicDataNotify {
        level_reward_taken_list: progress.level_rewards.iter().copied().collect(),
        exp: progress.exp,
        level: progress.level,
        ..GCGBasicDataNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{AcceptData, OverlaySource, SubQuestRow};
    use open_shen_types::QuestId;

    use super::*;

    const LOCK_QUEST: MainQuestId = MainQuestId(70666);

    fn levels() -> Table<GcgLevelRow> {
        let row = |level, exp| GcgLevelRow {
            level,
            exp,
            reward_id: RewardId(0),
        };
        Table::from_rows("levels", vec![row(1, 300), row(2, 750), row(3, 0)]).unwrap()
    }

    /// Level 2 held until `LOCK_QUEST`, as 7.2's first lock row.
    fn lock_at_2() -> BTreeMap<u32, MainQuestId> {
        BTreeMap::from([(2, LOCK_QUEST)])
    }

    fn at(level: u32, exp: u32) -> GcgProgress {
        GcgProgress {
            level,
            exp,
            ..GcgProgress::default()
        }
    }

    fn add(
        progress: &mut GcgProgress,
        locks: &BTreeMap<u32, MainQuestId>,
        exp: u32,
    ) -> Option<ExpGain> {
        let levels = levels();
        let growth = Growth {
            levels: &levels,
            locks,
            passed: &|_| false,
        };
        add_exp(progress, &growth, exp)
    }

    #[test]
    fn add_exp_levels_through_the_level_table_and_reports_each_level() {
        let mut progress = at(1, 100);

        let small = add(&mut progress, &BTreeMap::new(), 100);
        assert_eq!(small, Some(ExpGain::default()));
        assert_eq!((progress.level, progress.exp), (1, 200));

        let big = add(&mut progress, &BTreeMap::new(), 800).unwrap();
        assert_eq!(big.levels, [2]);
        assert_eq!((progress.level, progress.exp), (2, 700));
    }

    #[test]
    fn exp_past_the_max_level_is_capped_and_none_is_added_or_notified_there() {
        let mut progress = at(2, 700);

        let capped = add(&mut progress, &BTreeMap::new(), 500).unwrap();
        assert_eq!(capped.levels, [3]);
        assert_eq!(capped.overflow, ExpOverflow::None);
        assert_eq!((progress.level, progress.exp), (3, 0));

        let at_max = add(&mut progress, &BTreeMap::new(), 1);
        assert_eq!(at_max, None);
        assert_eq!((progress.level, progress.exp), (3, 0));
    }

    #[test]
    fn exp_before_the_first_level_counts_from_level_one() {
        let mut progress = GcgProgress::default();

        add(&mut progress, &BTreeMap::new(), 10);

        assert_eq!((progress.level, progress.exp), (1, 10));
    }

    #[test]
    fn a_level_lock_holds_its_level_and_reports_an_overflow_on_reaching_and_filling_it() {
        let mut progress = at(1, 0);

        let reached = add(&mut progress, &lock_at_2(), 400).unwrap();
        assert_eq!(reached.levels, [2]);
        assert_eq!(reached.overflow, ExpOverflow::AtLevelLock);
        assert_eq!((progress.level, progress.exp), (2, 100));

        let filled = add(&mut progress, &lock_at_2(), 2000).unwrap();
        assert!(filled.levels.is_empty());
        assert_eq!(filled.overflow, ExpOverflow::AtLevelLock);
        assert_eq!((progress.level, progress.exp), (2, 750));
    }

    #[test]
    fn exp_under_a_held_levels_bar_reports_no_overflow() {
        let mut progress = at(2, 100);
        let gain = add(&mut progress, &lock_at_2(), 100);
        assert_eq!(gain, Some(ExpGain::default()));
        assert_eq!((progress.level, progress.exp), (2, 200));
    }

    #[test]
    fn a_finished_lock_quest_lets_the_held_level_go_up() {
        let mut progress = at(2, 750);
        let (levels, locks) = (levels(), lock_at_2());
        let passed = |main| main == LOCK_QUEST;
        let growth = Growth {
            levels: &levels,
            locks: &locks,
            passed: &passed,
        };

        let gain = try_level_up(&mut progress, &growth);

        assert_eq!(gain.levels, [3]);
        assert_eq!(gain.overflow, ExpOverflow::None);
        assert_eq!((progress.level, progress.exp), (3, 0));
    }

    /// `LOCK_QUEST`'s first step by order, with or without its accept row.
    fn lock_quest(first_step_accepts: bool) -> QuestTables {
        let accept = AcceptData {
            cond_comb: Default::default(),
            conds: Vec::new(),
            begin_exec: Vec::new(),
            source: OverlaySource::FanSeed,
        };
        let step = |id, order, accept| SubQuestRow {
            id: QuestId(id),
            main: LOCK_QUEST,
            order,
            accept,
            ..SubQuestRow::default()
        };
        let first = step(7066604, 1, first_step_accepts.then(|| accept.clone()));
        let second = step(7066601, 2, Some(accept));
        let subs = Table::from_rows("subs", vec![first, second]).unwrap();
        QuestTables::new(Table::default(), subs, Table::default(), Table::default())
    }

    #[test]
    fn a_lock_holds_only_when_its_quests_first_step_has_accept_data() {
        let lock = GcgLevelLockRow {
            unlock_level: 2,
            unlock_main_quest_id: LOCK_QUEST,
        };
        let rows = Table::from_rows("locks", vec![lock]).unwrap();

        for (accepts, level) in [(true, 2), (false, 3)] {
            let locks = held_locks(&rows, &lock_quest(accepts));
            let mut progress = at(1, 0);
            add(&mut progress, &locks, 1050);
            assert_eq!(progress.level, level, "first step accepts: {accepts}");
        }
    }

    /// The harness at level 2 with its bar full, held by `LOCK_QUEST`'s lock.
    fn held_at_lock() -> crate::testing::Harness {
        let mut harness = crate::testing::Harness::new();
        let lock = GcgLevelLockRow {
            unlock_level: 2,
            unlock_main_quest_id: LOCK_QUEST,
        };
        let mut pack = crate::testing::test_pack();
        pack.set_gcg(open_shen_resources::GcgTables {
            level_locks: Table::from_rows("locks", vec![lock]).unwrap(),
            ..crate::testing::gcg_tables()
        });
        pack.set_quest(lock_quest(true));
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
        install_locks(&mut harness.world);

        harness.open(LEVEL_OPEN_STATE);
        harness.give(GCG_EXP, 1150);
        harness.sent();
        harness
    }

    fn finish_parent(harness: &mut crate::testing::Harness, main: MainQuestId) {
        let mut parent = open_shen_player_quest::state::ParentQuest::new(main);
        parent.state = ParentQuestState::Finished;
        let book = open_shen_player_quest::state::QuestBook::with_parents([parent]);
        harness.world.entity_mut(harness.player).insert(book);

        let event = ParentQuestStateChanged {
            uid: crate::testing::UID,
            main_id: main,
            state: ParentQuestState::Finished,
        };
        emit(&mut harness.world, event);
        harness.settle();
    }

    fn level_and_exp(harness: &crate::testing::Harness) -> (u32, u32) {
        let progress = harness.world.get::<GcgProgress>(harness.player).unwrap();
        (progress.level, progress.exp)
    }

    #[test]
    fn finishing_the_lock_quest_lifts_the_held_level_and_notifies_it() {
        let mut harness = held_at_lock();
        assert_eq!(level_and_exp(&harness), (2, 750));

        finish_parent(&mut harness, MainQuestId(70667));
        assert_eq!(level_and_exp(&harness), (2, 750));
        assert!(harness.sent_of::<GCGGrowthLevelNotify>().is_empty());

        finish_parent(&mut harness, LOCK_QUEST);
        let notified = harness.sent_of::<GCGGrowthLevelNotify>();

        assert_eq!(level_and_exp(&harness), (3, 0));
        let [notify] = &notified[..] else {
            panic!("one growth notify expected");
        };
        assert_eq!((notify.level, notify.exp), (3, 0));
    }

    #[test]
    fn a_set_level_needs_its_row_and_empties_the_bar_either_way() {
        let mut progress = at(2, 700);

        assert_eq!(set_level(&mut progress, &levels(), 4), None);
        assert_eq!((progress.level, progress.exp), (2, 700));
        assert_eq!(set_level(&mut progress, &levels(), 3), Some(2));
        assert_eq!((progress.level, progress.exp), (3, 0));
        progress.exp = 10;
        assert_eq!(set_level(&mut progress, &levels(), 1), Some(3));
        assert_eq!((progress.level, progress.exp), (1, 0));
    }

    /// A (level, exp) or (before, after) pair.
    type Pairs = Vec<(u32, u32)>;

    /// `gm_set_level`'s answer, its growth notifies and the level-ups it ran.
    fn gm_level(harness: &mut crate::testing::Harness, level: u32) -> (bool, Pairs, Pairs) {
        let set = gm_set_level(
            &mut harness.world,
            harness.player,
            crate::testing::UID,
            level,
        );
        harness.settle();

        let growth = harness
            .sent_of::<GCGGrowthLevelNotify>()
            .into_iter()
            .map(|notify| (notify.level, notify.exp))
            .collect();
        let level_ups = std::mem::take(&mut harness.captured().level_ups)
            .into_iter()
            .map(|event| (event.before, event.after))
            .collect();

        (set, growth, level_ups)
    }

    #[test]
    fn the_gm_level_notifies_each_set_and_runs_the_level_up_only_when_it_rose() {
        let mut harness = crate::testing::Harness::new();
        harness.open(LEVEL_OPEN_STATE);
        harness.sent();
        harness.captured().level_ups.clear();

        assert_eq!(
            gm_level(&mut harness, 3),
            (true, vec![(3, 0)], vec![(1, 3)])
        );
        assert_eq!(gm_level(&mut harness, 1), (true, vec![(1, 0)], vec![]));
        assert_eq!(gm_level(&mut harness, 1), (true, vec![(1, 0)], vec![]));
        assert_eq!(gm_level(&mut harness, 4), (false, vec![], vec![]));
        assert_eq!(level_and_exp(&harness), (1, 0));
    }

    #[test]
    fn the_exp_overflow_cond_holds_below_the_level_and_at_a_full_bar() {
        let full = at(2, 750);
        let short = at(2, 749);

        assert!(is_exp_overflow(&full, &levels(), 1));
        assert!(is_exp_overflow(&full, &levels(), 2));
        assert!(!is_exp_overflow(&full, &levels(), 3));
        assert!(!is_exp_overflow(&short, &levels(), 2));
        assert!(!is_exp_overflow(&GcgProgress::default(), &levels(), 0));
    }

    #[test]
    fn the_gcg_level_cond_reads_the_progress_level() {
        let mut world = World::new();
        let player = world
            .spawn(GcgProgress {
                level: 3,
                ..GcgProgress::default()
            })
            .id();
        let bare = world.spawn_empty().id();

        assert!(level_cond(&world, player, [3, 0]));
        assert!(!level_cond(&world, player, [4, 0]));
        assert!(!level_cond(&world, bare, [1, 0]));
    }

    /// Level 1 pays reward 500, level 2 nothing, level 3 has no row.
    fn reward_levels() -> Table<GcgLevelRow> {
        let row = |level, reward_id| GcgLevelRow {
            level,
            exp: 300,
            reward_id: RewardId(reward_id),
        };
        Table::from_rows("levels", vec![row(1, 500), row(2, 0)]).unwrap()
    }

    #[test]
    fn a_level_reward_needs_the_level_reached_and_not_yet_taken() {
        let mut progress = at(1, 0);

        assert_eq!(
            level_reward(&progress, &reward_levels(), 1),
            Ok(RewardId(500))
        );
        assert_eq!(
            level_reward(&progress, &reward_levels(), 2),
            Err(Retcode::GCG_LEVEL_REWARD_LEVEL_ERROR)
        );
        progress.level_rewards.insert(1);
        assert_eq!(
            level_reward(&progress, &reward_levels(), 1),
            Err(Retcode::GCG_LEVEL_REWARD_ALREADY_TAKEN)
        );
    }

    #[test]
    fn a_level_without_a_row_or_a_reward_refuses_in_officials_order() {
        let progress = at(3, 0);

        assert_eq!(
            level_reward(&progress, &reward_levels(), 2),
            Err(Retcode::GCG_LEVEL_REWARD_NO_REWARD)
        );
        assert_eq!(
            level_reward(&progress, &reward_levels(), 3),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
        assert_eq!(
            level_reward(&progress, &reward_levels(), 4),
            Err(Retcode::GCG_LEVEL_REWARD_LEVEL_ERROR)
        );
    }

    const MORA: ItemId = ItemId(202);

    /// The harness pack with level 1 paying reward 500: 20000 Mora.
    fn with_level_one_reward(harness: &mut crate::testing::Harness) {
        let mut pack = crate::testing::test_pack();
        pack.set_weapon(open_shen_resources::WeaponTables::default());
        let reward = open_shen_resources::RewardRow {
            reward_id: RewardId(500),
            reward_item_list: vec![open_shen_types::ItemCount {
                item: MORA,
                count: 20_000,
            }],
        };
        pack.set_drops(open_shen_resources::DropTables {
            rewards: Table::from_rows("rewards", vec![reward]).unwrap(),
            ..open_shen_resources::DropTables::default()
        });
        pack.set_gcg(open_shen_resources::GcgTables {
            levels: reward_levels(),
            ..crate::testing::gcg_tables()
        });
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
    }

    #[test]
    fn taking_a_level_reward_grants_it_once_and_lists_every_taken_level() {
        let mut harness = crate::testing::Harness::new();
        with_level_one_reward(&mut harness);
        harness.open(LEVEL_OPEN_STATE);
        harness.sent();
        let req = GCGGrowthLevelTakeRewardReq {
            level: 1,
            ..GCGGrowthLevelTakeRewardReq::default()
        };

        let ctx = harness.ctx(7);
        let taken = on_take_level_reward(&mut harness.world, &ctx, req.clone());
        let notified = harness.sent_of::<GCGGrowthLevelRewardNotify>();
        let again = on_take_level_reward(&mut harness.world, &ctx, req);

        assert_eq!((taken.retcode, taken.level), (0, 1));
        let [notify] = &notified[..] else {
            panic!("one reward notify expected");
        };
        assert_eq!(notify.level_reward_taken_list, [1]);
        assert_eq!(
            (Retcode(again.retcode), again.level),
            (Retcode::GCG_LEVEL_REWARD_ALREADY_TAKEN, 1)
        );
        assert_eq!(item::count(&harness.world, harness.player, MORA), 20_000);
        assert!(harness.sent_of::<GCGGrowthLevelRewardNotify>().is_empty());
    }
}
