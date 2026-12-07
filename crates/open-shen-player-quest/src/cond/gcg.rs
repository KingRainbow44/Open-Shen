//! The accept cond on feature-gcg's Invokation level.

use open_shen_resources::QuestCond;

use crate::cond::CondCx;
use crate::reads::WorldReads;

/// Whether Invokation exp overflows at the level in `params[0]`.
///
/// Holds below the player's level or at a full bar.
pub(super) fn gcg_exp_overflow(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(&level) = cond.params.first() else {
        return false;
    };

    let Ok(level) = u32::try_from(level) else {
        return false;
    };

    (WorldReads::of(cx.world).gcg_exp_overflow)(cx.world, cx.player, level)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestCondType, TypeName};

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST};

    fn holds(harness: &Harness, params: &[i64]) -> bool {
        let cond = QuestCond {
            kind: TypeName::Known(QuestCondType::GcgExpOverflow),
            params: params.to_vec(),
            ..QuestCond::default()
        };

        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        };

        gcg_exp_overflow(&cx, &cond)
    }

    #[test]
    fn an_exp_overflow_cond_asks_about_its_level_and_needs_one() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            gcg_exp_overflow: |_, _, level| level == 2,
            ..WorldReads::default()
        });

        assert!(holds(&harness, &[2]));
        assert!(!holds(&harness, &[4]));
        assert!(!holds(&harness, &[-1]));
        assert!(!holds(&harness, &[]));
    }
}
