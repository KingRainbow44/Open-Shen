//! Invokation level and experience.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::open_state;
use open_shen_proto::game::{GCGBasicDataNotify, GCGGrowthLevelNotify};
use open_shen_resources::{GcgLevelRow, Table};
use open_shen_types::{ItemId, Uid};

use crate::model::GcgProgress;

/// Invokation exp, a virtual item player-core reports but never stores.
pub const GCG_EXP: ItemId = ItemId(146);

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
    AtMaxLevel,
}

/// Exp reached at the max level is dropped and reported.
#[derive(Clone, Copy, Debug)]
pub struct GcgExpOverflowed {
    pub uid: Uid,
}

impl Event for GcgExpOverflowed {}

/// Official `GCGBasic::addExp`; a level's `exp` is what reaching the next one takes.
pub fn add_exp(progress: &mut GcgProgress, levels: &Table<GcgLevelRow>, exp: u32) -> ExpGain {
    let mut gain = ExpGain::default();
    progress.level = progress.level.max(1);
    let mut exp = progress.exp.saturating_add(exp);
    loop {
        let need = levels.get(progress.level).map_or(0, |row| row.exp);
        if need == 0 || levels.get(progress.level + 1).is_none() {
            if exp > 0 {
                gain.overflow = ExpOverflow::AtMaxLevel;
            }
            exp = 0;
            break;
        }
        if exp < need {
            break;
        }
        exp -= need;
        progress.level += 1;
        gain.levels.push(progress.level);
    }
    progress.exp = exp;
    gain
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
    let gain = add_exp(&mut progress, &data.gcg().levels, exp);
    let notify = GCGGrowthLevelNotify {
        level: progress.level,
        exp: progress.exp,
        ..GCGGrowthLevelNotify::default()
    };
    world.entity_mut(player).insert(progress);
    send(world, Recipient::Player(uid), notify);
    if !gain.levels.is_empty() {
        on_level_up(world, player, uid);
    }
    if gain.overflow == ExpOverflow::AtMaxLevel {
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
    crate::week::on_level_up(world, player, uid);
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

    fn levels() -> Table<GcgLevelRow> {
        let row = |level, exp| GcgLevelRow {
            level,
            exp,
            reward_id: RewardId(0),
        };
        Table::from_rows("levels", vec![row(1, 300), row(2, 750), row(3, 0)]).unwrap()
    }

    #[test]
    fn add_exp_levels_through_the_level_table_and_reports_each_level() {
        let mut progress = GcgProgress {
            level: 1,
            exp: 100,
            ..GcgProgress::default()
        };

        let small = add_exp(&mut progress, &levels(), 100);
        assert_eq!(small, ExpGain::default());
        assert_eq!((progress.level, progress.exp), (1, 200));

        let big = add_exp(&mut progress, &levels(), 800);
        assert_eq!(big.levels, [2]);
        assert_eq!((progress.level, progress.exp), (2, 700));
    }

    #[test]
    fn exp_at_the_max_level_reports_an_overflow() {
        let mut progress = GcgProgress {
            level: 2,
            exp: 700,
            ..GcgProgress::default()
        };

        let gain = add_exp(&mut progress, &levels(), 100);
        assert_eq!(gain.levels, [3]);
        assert_eq!(gain.overflow, ExpOverflow::AtMaxLevel);
        assert_eq!((progress.level, progress.exp), (3, 0));

        let again = add_exp(&mut progress, &levels(), 1);
        assert_eq!(again.overflow, ExpOverflow::AtMaxLevel);
        assert!(again.levels.is_empty());
    }

    #[test]
    fn exp_before_the_first_level_counts_from_level_one() {
        let mut progress = GcgProgress::default();

        add_exp(&mut progress, &levels(), 10);

        assert_eq!((progress.level, progress.exp), (1, 10));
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
