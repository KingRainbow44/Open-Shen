//! Invokation level and experience.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::open_state;
use open_shen_player_quest::event::ParentQuestStateChanged;
use open_shen_player_quest::parent_state;
use open_shen_player_quest::state::ParentQuestState;
use open_shen_proto::game::{GCGBasicDataNotify, GCGGrowthLevelNotify};
use open_shen_resources::{GcgLevelLockRow, GcgLevelRow, Table};
use open_shen_types::{ItemId, MainQuestId, Uid};

use crate::model::GcgProgress;

/// Invokation exp, a virtual item player-core reports but never stores.
pub const GCG_EXP: ItemId = ItemId(146);

/// What a level-up reads: the level rows, the lock rows and whether a lock's quest is done.
pub struct Growth<'a> {
    pub levels: &'a Table<GcgLevelRow>,
    /// Keyed by the level each holds.
    pub locks: &'a Table<GcgLevelLockRow>,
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

/// Official `GCGBasic::addExp`: none at the max level, the bar capped at what reaching it takes.
pub fn add_exp(progress: &mut GcgProgress, growth: &Growth, exp: u32) -> ExpGain {
    progress.level = progress.level.max(1);
    if progress.level >= max_level(growth.levels) {
        return ExpGain::default();
    }

    let cap = exp_to_max(growth.levels, progress.level);
    progress.exp = progress.exp.saturating_add(exp).min(cap);
    let Some(row) = growth.levels.get(progress.level) else {
        return ExpGain::default();
    };
    if progress.exp < row.exp {
        return ExpGain::default();
    }

    let held = growth.locks.get(progress.level).is_some();
    let mut gain = try_level_up(progress, growth);
    if held {
        gain.overflow = ExpOverflow::AtLevelLock;
    }

    gain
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
        let lock = growth.locks.get(progress.level);
        if lock.is_some_and(|lock| !(growth.passed)(lock.unlock_main_quest_id)) {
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

    if growth.locks.get(progress.level).is_some() {
        gain.overflow = ExpOverflow::AtLevelLock;
    }

    gain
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

/// Adds `exp`, then tells the client and rechecks the open states gated on the level.
pub(crate) fn gain_exp(world: &mut World, player: Entity, uid: Uid, exp: u32) {
    let data = world.resource::<GameData>().0.clone();
    let mut progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    let passed = |main| lock_quest_finished(world, player, main);
    let growth = Growth {
        levels: &data.gcg().levels,
        locks: &data.gcg().level_locks,
        passed: &passed,
    };
    let gain = add_exp(&mut progress, &growth, exp);

    let notify = growth_notify(&progress);
    world.entity_mut(player).insert(progress);
    send(world, Recipient::Player(uid), notify);
    after_gain(world, player, uid, &gain);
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
    let locks = &data.gcg().level_locks;
    if !locks
        .iter()
        .any(|lock| lock.unlock_main_quest_id == event.main_id)
    {
        return;
    }
    let Some(mut progress) = world.get::<GcgProgress>(player).cloned() else {
        return;
    };

    let passed = |main| lock_quest_finished(world, player, main);
    let growth = Growth {
        levels: &data.gcg().levels,
        locks,
        passed: &passed,
    };
    let gain = try_level_up(&mut progress, &growth);

    let notify = growth_notify(&progress);
    world.entity_mut(player).insert(progress);
    if !gain.levels.is_empty() {
        send(world, Recipient::Player(event.uid), notify);
    }
    after_gain(world, player, event.uid, &gain);
}

/// Official `isParentQuestOnceFinished`.
fn lock_quest_finished(world: &World, player: Entity, main: MainQuestId) -> bool {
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
    if !gain.levels.is_empty() {
        on_level_up(world, player, uid);
    }
    if gain.overflow == ExpOverflow::AtLevelLock {
        emit(world, GcgExpOverflowed { uid });
    }
}

/// Official `onLevelStateOpen` after it raised the level to 1.
pub(crate) fn on_level_opened(world: &mut World, player: Entity, uid: Uid) {
    on_level_up(world, player, uid);

    let progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    send(world, Recipient::Player(uid), basic_notify(&progress));
}

/// Official `GCGBasic::onLevelUp`: the deck slots, then the open states gated on the level.
fn on_level_up(world: &mut World, player: Entity, uid: Uid) {
    if crate::unlock_slots(world, player) {
        crate::send_deck_data(world, player, uid);
    }
    open_state::recheck(world, player, CondKind::GcgLevel);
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
    use open_shen_types::RewardId;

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
    fn lock_at_2() -> Table<GcgLevelLockRow> {
        let lock = GcgLevelLockRow {
            unlock_level: 2,
            unlock_main_quest_id: LOCK_QUEST,
        };
        Table::from_rows("locks", vec![lock]).unwrap()
    }

    fn at(level: u32, exp: u32) -> GcgProgress {
        GcgProgress {
            level,
            exp,
            ..GcgProgress::default()
        }
    }

    fn add(progress: &mut GcgProgress, locks: &Table<GcgLevelLockRow>, exp: u32) -> ExpGain {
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

        let small = add(&mut progress, &Table::default(), 100);
        assert_eq!(small, ExpGain::default());
        assert_eq!((progress.level, progress.exp), (1, 200));

        let big = add(&mut progress, &Table::default(), 800);
        assert_eq!(big.levels, [2]);
        assert_eq!((progress.level, progress.exp), (2, 700));
    }

    #[test]
    fn exp_past_the_max_level_is_capped_and_none_is_added_there() {
        let mut progress = at(2, 700);

        let capped = add(&mut progress, &Table::default(), 500);
        assert_eq!(capped.levels, [3]);
        assert_eq!(capped.overflow, ExpOverflow::None);
        assert_eq!((progress.level, progress.exp), (3, 0));

        let at_max = add(&mut progress, &Table::default(), 1);
        assert_eq!(at_max, ExpGain::default());
        assert_eq!((progress.level, progress.exp), (3, 0));
    }

    #[test]
    fn exp_before_the_first_level_counts_from_level_one() {
        let mut progress = GcgProgress::default();

        add(&mut progress, &Table::default(), 10);

        assert_eq!((progress.level, progress.exp), (1, 10));
    }

    #[test]
    fn a_level_lock_holds_its_level_and_reports_an_overflow_on_reaching_and_filling_it() {
        let mut progress = at(1, 0);

        let reached = add(&mut progress, &lock_at_2(), 400);
        assert_eq!(reached.levels, [2]);
        assert_eq!(reached.overflow, ExpOverflow::AtLevelLock);
        assert_eq!((progress.level, progress.exp), (2, 100));

        let filled = add(&mut progress, &lock_at_2(), 2000);
        assert!(filled.levels.is_empty());
        assert_eq!(filled.overflow, ExpOverflow::AtLevelLock);
        assert_eq!((progress.level, progress.exp), (2, 750));
    }

    #[test]
    fn exp_under_a_held_levels_bar_reports_no_overflow() {
        let mut progress = at(2, 100);
        let gain = add(&mut progress, &lock_at_2(), 100);
        assert_eq!(gain, ExpGain::default());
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
}
