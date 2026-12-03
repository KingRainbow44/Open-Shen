//! Official `InstableSprayGallery::doBuffGacha`: the buffs a running instable spray level rolls.

use open_shen_ecs::prelude::*;
use open_shen_resources::{InstableSprayGachaRow, InstableSprayLevelRow, Table};

use crate::gallery::{Gallery, GalleryStage, scene_s};

/// Official 3.4's overall row; the 7.2 excel has no such column.
const WEIGHT_DOWN_PERCENT: u32 = 50;

/// Official `buff_id_vec_`, the last roll's buffs.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct InstableSprayBuffs(pub Vec<u32>);

/// `None` where official answers -1; the level is the row naming the gallery, not the dungeon's.
pub fn do_buff_gacha(world: &mut World, gallery: Entity) -> Option<Vec<u32>> {
    let held = world.get::<Gallery>(gallery)?;
    let (id, scene) = (held.id, held.scene);
    let start_s = match held.stage {
        GalleryStage::Started { start_s, .. } => start_s,
        _ => 0,
    };
    let elapsed_s = scene_s(world, scene).checked_sub(start_s)?;
    let previous = world
        .get::<InstableSprayBuffs>(gallery)
        .map(|buffs| buffs.0.clone())
        .unwrap_or_default();

    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let level = tables
        .instable_spray_levels
        .iter()
        .find(|row| row.gallery_id == id.0)?;
    let stage = gacha_stage(&tables.instable_spray_gacha, elapsed_s);
    let gacha = tables.instable_spray_gacha.get(stage)?;
    let buffs = roll(
        level,
        gacha,
        &previous,
        &mut world.resource_mut::<WorldRng>(),
    )?;

    world
        .entity_mut(gallery)
        .insert(InstableSprayBuffs(buffs.clone()));

    Some(buffs)
}

/// Official `getGachaStageByGalleryTime`: the first stage from 1 whose end is not past, else 0.
fn gacha_stage(rows: &Table<InstableSprayGachaRow>, elapsed_s: u32) -> u32 {
    for stage in (1..).take(rows.len()) {
        let Some(row) = rows.get(stage) else {
            return 0;
        };
        if elapsed_s <= row.stage_end_time {
            return stage;
        }
    }

    0
}

/// Official `doBuffGachaInternal`: the count, then that many buffs without repeats.
fn roll(
    level: &InstableSprayLevelRow,
    gacha: &InstableSprayGachaRow,
    previous: &[u32],
    rng: &mut WorldRng,
) -> Option<Vec<u32>> {
    let counts: Vec<(usize, u32)> = gacha
        .buff_count_weight_list
        .iter()
        .copied()
        .enumerate()
        .collect();
    let count = *rng.pick_weighted(&counts)? + 1;

    let mut weights = level.buff_weight_list.clone();
    for buff in previous {
        let Some(index) = level.buff_id_list.iter().position(|id| id == buff) else {
            continue;
        };
        let weight = weights.get_mut(index)?;
        *weight = weighed_down(*weight);
    }

    let mut drawn = Vec::with_capacity(count);
    for _ in 0..count {
        let items: Vec<(usize, u32)> = weights.iter().copied().enumerate().collect();
        let index = *rng.pick_weighted(&items)?;
        weights[index] = 0;
        drawn.push(*level.buff_id_list.get(index)?);
    }

    Some(drawn)
}

/// Official's float product, truncated.
fn weighed_down(weight: u32) -> u32 {
    let kept = u64::from(weight) * u64::from(100 - WEIGHT_DOWN_PERCENT) / 100;
    u32::try_from(kept).expect("a share of a u32 fits a u32")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level() -> InstableSprayLevelRow {
        InstableSprayLevelRow {
            level_id: 101,
            gallery_id: 46001,
            buff_id_list: vec![22, 23, 40, 33],
            buff_weight_list: vec![40, 40, 10, 10],
            trail_avatar_list: Vec::new(),
        }
    }

    fn stage(stage: u32, stage_end_time: u32, weights: [u32; 4]) -> InstableSprayGachaRow {
        InstableSprayGachaRow {
            stage,
            stage_end_time,
            buff_count_weight_list: weights.to_vec(),
        }
    }

    fn stages() -> Table<InstableSprayGachaRow> {
        let rows = vec![
            stage(1, 40, [80, 20, 0, 0]),
            stage(2, 80, [40, 60, 0, 0]),
            stage(3, 120, [0, 40, 60, 0]),
        ];
        Table::from_rows("InstableSprayGacha.json", rows).unwrap()
    }

    #[test]
    fn the_stage_is_the_first_whose_end_is_not_past_and_none_after_the_last() {
        let rows = stages();

        let picked: Vec<u32> = [0, 40, 41, 80, 120, 121]
            .into_iter()
            .map(|elapsed_s| gacha_stage(&rows, elapsed_s))
            .collect();

        assert_eq!(picked, [1, 1, 2, 2, 3, 0]);
    }

    #[test]
    fn a_roll_draws_the_weighed_count_of_distinct_level_buffs() {
        let mut rng = WorldRng::from_seed(5);
        let three = stage(3, 120, [0, 0, 1, 0]);
        let four = stage(3, 120, [0, 0, 0, 1]);

        for _ in 0..50 {
            let buffs = roll(&level(), &three, &[], &mut rng).unwrap();
            let mut distinct = buffs.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!((buffs.len(), distinct.len()), (3, 3));
            assert!(buffs.iter().all(|buff| level().buff_id_list.contains(buff)));
        }
        let mut all = roll(&level(), &four, &[], &mut rng).unwrap();
        all.sort_unstable();
        assert_eq!(all, [22, 23, 33, 40]);
    }

    #[test]
    fn a_roll_fails_without_a_count_weight_or_with_more_buffs_than_weights() {
        let mut rng = WorldRng::from_seed(5);
        let no_count = stage(1, 40, [0, 0, 0, 0]);
        let five = InstableSprayGachaRow {
            buff_count_weight_list: vec![0, 0, 0, 0, 1],
            ..stage(1, 40, [0; 4])
        };

        assert_eq!(roll(&level(), &no_count, &[], &mut rng), None);
        assert_eq!(roll(&level(), &five, &[], &mut rng), None);
    }

    #[test]
    fn the_last_rolls_buffs_weigh_half_as_much_next_time() {
        let mut rng = WorldRng::from_seed(9);
        let one = stage(1, 40, [1, 0, 0, 0]);
        let level = InstableSprayLevelRow {
            buff_id_list: vec![22, 23],
            buff_weight_list: vec![50, 50],
            ..level()
        };

        let mut repeats = 0;
        for _ in 0..3000 {
            if roll(&level, &one, &[22], &mut rng) == Some(vec![22]) {
                repeats += 1;
            }
        }

        // 25 against 50, so a third of the rolls.
        assert!((900..1100).contains(&repeats), "{repeats}");
    }

    #[test]
    fn a_previous_buff_outside_the_level_is_ignored() {
        let mut rng = WorldRng::from_seed(9);
        let four = stage(3, 120, [0, 0, 0, 1]);

        let buffs = roll(&level(), &four, &[99], &mut rng).unwrap();

        assert_eq!(buffs.len(), 4);
    }
}
