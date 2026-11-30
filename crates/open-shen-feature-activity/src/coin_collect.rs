//! Official `CoinCollectActivity`'s skill choice, the part its gallery reads.

use open_shen_ecs::prelude::*;
use open_shen_resources::NewActivityType;

use crate::dungeon_context::opening_of_type;

/// Official `getChooseSkillNoByLevelId`: `onPreStart` seeds each level's first skill, 0 for none.
pub fn chosen_skill(world: &World, player: Entity, level_id: u32) -> Option<u32> {
    opening_of_type(world, player, NewActivityType::CoinCollect)?;
    let data = &world.resource::<GameData>().0;
    let level = data.activity().coin_collect_levels.get(level_id);
    let first = level.and_then(|level| level.skill_no_list.first().copied());
    Some(first.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn each_level_chooses_its_first_skill_and_one_without_a_skill_0() {
        let harness = Harness::open(COIN_COLLECT);
        let (world, player) = (&harness.world, harness.player);

        assert_eq!(chosen_skill(world, player, 1), Some(3));
        assert_eq!(chosen_skill(world, player, 2), Some(0));
        assert_eq!(chosen_skill(world, player, 7), Some(0));
    }

    #[test]
    fn a_player_without_the_opening_activity_chooses_nothing() {
        let harness = Harness::new();

        assert_eq!(chosen_skill(&harness.world, harness.player, 1), None);
    }
}
