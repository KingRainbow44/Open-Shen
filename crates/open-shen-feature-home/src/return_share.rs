//! The furniture return talent: the reading of its proud skill rows and the material share.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarDepots};
use open_shen_resources::{FurnitureMakeRow, ResourcePack};
use open_shen_types::{AvatarId, ItemCount, ItemId};
use tracing::warn;

const EFFECT: &str = "PROUD_EFFECT_FURNITURE_MAKE_RETURN_MATERIAL";
/// Added so a share of exactly one unit is not lost to rounding.
const RETURN_EPSILON: f32 = 1.192_092_9e-7;

#[derive(Clone, Debug, PartialEq)]
struct ReturnTalent {
    probability_per_10000: u32,
    categories: BTreeSet<u32>,
    ratio: f32,
}

fn parse(params: &[String]) -> Option<ReturnTalent> {
    let [probability, categories, ratio, ..] = params else {
        warn!("return talent wants 3 params, got {params:?}");
        return None;
    };

    let categories: Option<BTreeSet<u32>> = categories
        .split(',')
        .map(|category| category.trim().parse().ok())
        .collect();
    let (Ok(probability_per_10000), Some(categories), Ok(ratio)) = (
        probability.trim().parse::<u32>(),
        categories,
        ratio.trim().parse::<f32>(),
    ) else {
        warn!("return talent params {params:?} do not parse");
        return None;
    };

    Some(ReturnTalent { probability_per_10000, categories, ratio })
}

/// The best ratio among the talents that roll.
pub(crate) fn furniture_return(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    row: &FurnitureMakeRow,
) -> Vec<ItemCount> {
    let data = world.resource::<GameData>().0.clone();
    let Some(avatar) = avatar::by_id(world, player, avatar_id) else {
        return Vec::new();
    };

    let categories = furniture_categories(&data, row);
    let ratio = best_rolled_ratio(world, &data, avatar, &categories);
    if ratio <= 0.0 {
        return Vec::new();
    }

    let mut cost = BTreeMap::new();
    for line in &row.material_items {
        *cost.entry(line.item).or_insert(0u32) += line.count;
    }

    let mut rng = world.resource_mut::<WorldRng>();
    let Some(back) = share(&cost, ratio.min(1.0), &mut rng) else {
        warn!("furniture return ratio {ratio} is outside 0..=1");
        return Vec::new();
    };

    back.into_iter()
        .map(|(item, count)| ItemCount { item, count })
        .collect()
}

/// The type categories of the furniture a craft makes.
fn furniture_categories(data: &ResourcePack, row: &FurnitureMakeRow) -> BTreeSet<u32> {
    let home = data.home();

    home.furniture
        .get(row.furniture_item_id)
        .map(|furniture| &furniture.furn_types[..])
        .unwrap_or_default()
        .iter()
        .filter_map(|furn_type| home.furniture_types.get(*furn_type))
        .map(|furn_type| furn_type.type_category_id)
        .collect()
}

/// Rolls each of the avatar's return talents on `categories` and keeps the best ratio, 0 for none.
fn best_rolled_ratio(
    world: &mut World,
    data: &ResourcePack,
    avatar: Entity,
    categories: &BTreeSet<u32>,
) -> f32 {
    let skills: Vec<u32> = world
        .get::<AvatarDepots>(avatar)
        .and_then(AvatarDepots::current_state)
        .map(|state| state.inherent_proud.iter().map(|skill| skill.0).collect())
        .unwrap_or_default();
    let talents = skills
        .into_iter()
        .filter_map(|skill| data.avatar().proud_skills.get(skill))
        .filter(|skill| skill.life_effect_type == EFFECT)
        .filter_map(|skill| parse(&skill.life_effect_params));

    let mut rng = world.resource_mut::<WorldRng>();
    let mut ratio = 0.0_f32;
    for talent in talents {
        let matches = !talent.categories.is_disjoint(categories);
        if matches && rng.chance(talent.probability_per_10000, 10000) {
            ratio = ratio.max(talent.ratio);
        }
    }

    ratio
}

/// Rolls the extra items for one craft.
///
/// Craft's combine has its twin.
fn share(
    cost: &BTreeMap<ItemId, u32>,
    ratio: f32,
    rng: &mut WorldRng,
) -> Option<BTreeMap<ItemId, u32>> {
    if !(0.0..=1.0).contains(&ratio) {
        return None;
    }

    let total: u32 = cost
        .values()
        .fold(0, |sum, count| sum.saturating_add(*count));
    if total == 0 {
        return Some(BTreeMap::new());
    }

    let share = ratio * total as f32 + RETURN_EPSILON;
    let to_return = (share as u32).max(1);

    let mut back = BTreeMap::new();
    let mut weights = Vec::new();
    let mut given: u64 = 0;
    for (&item, &count) in cost {
        let scaled = u64::from(to_return) * u64::from(count);
        let whole = (scaled / u64::from(total)) as u32;
        back.insert(item, whole);
        weights.push((item, (scaled % u64::from(total)) as u32));
        given += u64::from(whole);
    }

    for _ in 0..cost.len() {
        let total_weight: u32 = weights.iter().map(|(_, weight)| weight).sum();
        if given >= u64::from(to_return) || total_weight == 0 {
            break;
        }

        let mut pick = rng.range(1..=total_weight);

        for (item, weight) in &mut weights {
            if pick <= *weight {
                *back.entry(*item).or_default() += 1;
                *weight = 0;
                given += 1;
                break;
            }

            pick -= *weight;
        }
    }

    back.retain(|_, count| *count > 0);

    Some(back)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_talent_reads_probability_categories_and_ratio() {
        let params = ["10000", "1,4,9", "0.5", "", ""].map(str::to_owned);

        let talent = parse(&params).unwrap();

        assert_eq!(talent.probability_per_10000, 10000);
        assert_eq!(talent.categories, BTreeSet::from([1, 4, 9]));
        assert_eq!(talent.ratio, 0.5);
    }

    #[test]
    fn a_share_below_one_unit_still_returns_one() {
        let cost = BTreeMap::from([(ItemId(1), 1)]);
        let mut rng = WorldRng::from_seed(5);

        let back = share(&cost, 0.5, &mut rng).unwrap();

        assert_eq!(back, BTreeMap::from([(ItemId(1), 1)]));
    }
}
