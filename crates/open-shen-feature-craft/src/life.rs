//! Avatar life effects the crafts read, parsed as official `rewriteLifeEffectConfig`.

use std::str::FromStr;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{AvatarDepots, ProudSkillId};
use open_shen_resources::{CookFoodType, CookMethodType, CookRecipeRow, ProudSkillRow};
use tracing::warn;

/// Official `EffectTargetType`; only `Team` reaches past the avatar that holds the talent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectTarget {
    None,
    Solo,
    Team,
}

/// An empty list matches every food type or method, as official.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CookFilter {
    pub foods: Vec<CookFoodType>,
    pub methods: Vec<CookMethodType>,
}

impl CookFilter {
    pub fn matches(&self, recipe: &CookRecipeRow) -> bool {
        (self.foods.is_empty() || self.foods.contains(&recipe.food_type))
            && (self.methods.is_empty() || self.methods.contains(&recipe.cook_method))
    }
}

/// Probabilities are per 10000 where official keeps the raw param, a fraction where it divides.
#[derive(Clone, Debug, PartialEq)]
pub enum LifeEffect {
    CookExtraProficiency {
        amount: u32,
        filter: CookFilter,
        target: EffectTarget,
    },
    CookWidenJudgeArea {
        ratio: f32,
        filter: CookFilter,
        target: EffectTarget,
    },
    CookAddBonusProb {
        ratio: f32,
        filter: CookFilter,
        target: EffectTarget,
    },
    CookPerfectMultiOutput {
        probability: f32,
        filter: CookFilter,
        extra_ratio: f32,
    },
    CookProbMultiOutput {
        probability: f32,
        filter: CookFilter,
        extra_count: u32,
        qualities: Vec<u32>,
        extra_quality: u32,
    },
    CookCanNotCook,
    ForgeReduceTime {
        forge_types: Vec<u32>,
        ratio: f32,
    },
    CombineReturnMaterial {
        probability_per_10000: u32,
        combine_types: Vec<u32>,
        ratio: f32,
    },
    CombineMultiplyOutput {
        probability_per_10000: u32,
        combine_types: Vec<u32>,
        ratio: f32,
    },
}

impl LifeEffect {
    /// The target of an effect whose official config has no target param stays `None`.
    pub fn target(&self) -> EffectTarget {
        match self {
            Self::CookExtraProficiency { target, .. }
            | Self::CookWidenJudgeArea { target, .. }
            | Self::CookAddBonusProb { target, .. } => *target,
            _ => EffectTarget::None,
        }
    }

    pub fn cook_filter(&self) -> Option<&CookFilter> {
        match self {
            Self::CookExtraProficiency { filter, .. }
            | Self::CookWidenJudgeArea { filter, .. }
            | Self::CookAddBonusProb { filter, .. }
            | Self::CookPerfectMultiOutput { filter, .. }
            | Self::CookProbMultiOutput { filter, .. } => Some(filter),
            _ => None,
        }
    }
}

/// `None` for rows without a craft effect; a malformed row logs and is skipped.
pub fn parse(row: &ProudSkillRow) -> Option<LifeEffect> {
    let params = &row.life_effect_params;
    let effect = match row.life_effect_type.as_str() {
        "PROUD_EFFECT_COOK_CAN_NOT_COOK" => Some(LifeEffect::CookCanNotCook),
        "PROUD_EFFECT_COOK_EXTRA_PROFICIENCY" => parse_cook_extra_proficiency(params),
        "PROUD_EFFECT_COOK_WIDEN_JUDGE_AREA" => {
            parse_targeted(params).map(|(ratio, filter, target)| LifeEffect::CookWidenJudgeArea {
                ratio,
                filter,
                target,
            })
        }
        "PROUD_EFFECT_COOK_ADD_BONUS_PROB" => {
            parse_targeted(params).map(|(ratio, filter, target)| LifeEffect::CookAddBonusProb {
                ratio,
                filter,
                target,
            })
        }
        "PROUD_EFFECT_COOK_PERFECT_MULTI_OUTPUT" => parse_perfect_multi_output(params),
        "PROUD_EFFECT_COOK_PROB_MULTI_OUTPUT" => parse_prob_multi_output(params),
        "PROUD_EFFECT_FORGE_REDUCE_TIME" => parse_forge_reduce_time(params),
        "PROUD_EFFECT_COMBINE_RETURN_MATERIAL" => {
            parse_combine(params).map(|(probability_per_10000, combine_types, ratio)| {
                LifeEffect::CombineReturnMaterial {
                    probability_per_10000,
                    combine_types,
                    ratio,
                }
            })
        }
        "PROUD_EFFECT_COMBINE_MULTIPLY_OUTPUT" => {
            parse_combine(params).map(|(probability_per_10000, combine_types, ratio)| {
                LifeEffect::CombineMultiplyOutput {
                    probability_per_10000,
                    combine_types,
                    ratio,
                }
            })
        }
        _ => return None,
    };
    if effect.is_none() {
        warn!(
            "proud skill {} has malformed {} params {params:?}; skipped",
            row.proud_skill_id, row.life_effect_type
        );
    }
    effect
}

/// The proud skills of the avatar's current depot, which official `getProudSkills` lists.
pub fn proud_skills(world: &World, avatar: Entity) -> Vec<ProudSkillId> {
    world
        .get::<AvatarDepots>(avatar)
        .and_then(AvatarDepots::current_state)
        .map(|state| state.inherent_proud.iter().copied().collect())
        .unwrap_or_default()
}

/// Every craft effect the avatar holds, in proud skill id order.
pub fn effects_of(world: &World, avatar: Entity) -> Vec<(ProudSkillId, LifeEffect)> {
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.avatar().proud_skills;
    proud_skills(world, avatar)
        .into_iter()
        .filter_map(|skill| Some((skill, parse(rows.get(skill.0)?)?)))
        .collect()
}

fn num<T: FromStr>(params: &[String], index: usize) -> Option<T> {
    params.get(index)?.trim().parse().ok()
}

/// Official `splitToSet` on `,`; an empty param is an empty list.
fn list(params: &[String], index: usize) -> Option<Vec<u32>> {
    let param = params.get(index)?.trim();
    if param.is_empty() {
        return Some(Vec::new());
    }
    param
        .split(',')
        .map(|part| part.trim().parse().ok())
        .collect()
}

fn foods(params: &[String], index: usize) -> Option<Vec<CookFoodType>> {
    list(params, index)?
        .into_iter()
        .map(CookFoodType::from_number)
        .collect()
}

fn methods(params: &[String], index: usize) -> Option<Vec<CookMethodType>> {
    list(params, index)?
        .into_iter()
        .map(CookMethodType::from_number)
        .collect()
}

fn target(params: &[String], index: usize) -> Option<EffectTarget> {
    match params.get(index)?.trim() {
        "EFFECT_TARGET_NONE" => Some(EffectTarget::None),
        "EFFECT_TARGET_SOLO" => Some(EffectTarget::Solo),
        "EFFECT_TARGET_TEAM" => Some(EffectTarget::Team),
        _ => None,
    }
}

fn parse_cook_extra_proficiency(params: &[String]) -> Option<LifeEffect> {
    let filter = CookFilter {
        foods: foods(params, 1)?,
        methods: methods(params, 2)?,
    };
    Some(LifeEffect::CookExtraProficiency {
        amount: num(params, 0)?,
        filter,
        target: target(params, 3)?,
    })
}

fn parse_targeted(params: &[String]) -> Option<(f32, CookFilter, EffectTarget)> {
    let filter = CookFilter {
        foods: foods(params, 1)?,
        methods: methods(params, 2)?,
    };
    Some((num(params, 0)?, filter, target(params, 3)?))
}

fn parse_perfect_multi_output(params: &[String]) -> Option<LifeEffect> {
    let filter = CookFilter {
        foods: foods(params, 1)?,
        methods: Vec::new(),
    };
    Some(LifeEffect::CookPerfectMultiOutput {
        probability: per_10000(num(params, 0)?),
        filter,
        extra_ratio: num(params, 2)?,
    })
}

fn parse_prob_multi_output(params: &[String]) -> Option<LifeEffect> {
    let filter = CookFilter {
        foods: foods(params, 1)?,
        methods: Vec::new(),
    };
    Some(LifeEffect::CookProbMultiOutput {
        probability: per_10000(num(params, 0)?),
        filter,
        extra_count: num(params, 2)?,
        qualities: list(params, 3)?,
        extra_quality: num(params, 4)?,
    })
}

fn parse_forge_reduce_time(params: &[String]) -> Option<LifeEffect> {
    Some(LifeEffect::ForgeReduceTime {
        forge_types: list(params, 0)?,
        ratio: num(params, 1)?,
    })
}

fn parse_combine(params: &[String]) -> Option<(u32, Vec<u32>, f32)> {
    Some((num(params, 0)?, list(params, 1)?, num(params, 2)?))
}

fn per_10000(raw: u32) -> f32 {
    raw as f32 / 10000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u32, kind: &str, params: [&str; 5]) -> ProudSkillRow {
        ProudSkillRow {
            proud_skill_id: id,
            life_effect_type: kind.to_owned(),
            life_effect_params: params.iter().map(|param| (*param).to_owned()).collect(),
            ..ProudSkillRow::default()
        }
    }

    #[test]
    fn combine_multiply_output_reads_probability_types_and_ratio_from_row_22301() {
        let row = row(
            22301,
            "PROUD_EFFECT_COMBINE_MULTIPLY_OUTPUT",
            ["1000", "2", "1", "1", ""],
        );

        let expected = LifeEffect::CombineMultiplyOutput {
            probability_per_10000: 1000,
            combine_types: vec![2],
            ratio: 1.0,
        };
        assert_eq!(parse(&row), Some(expected));
    }

    #[test]
    fn combine_return_material_reads_probability_types_and_ratio_from_row_42301() {
        let row = row(
            42301,
            "PROUD_EFFECT_COMBINE_RETURN_MATERIAL",
            ["2000", "4", "0.5", "", ""],
        );

        let expected = LifeEffect::CombineReturnMaterial {
            probability_per_10000: 2000,
            combine_types: vec![4],
            ratio: 0.5,
        };
        assert_eq!(parse(&row), Some(expected));
    }

    #[test]
    fn forge_reduce_time_reads_types_and_ratio_from_row_22501() {
        let row = row(
            22501,
            "PROUD_EFFECT_FORGE_REDUCE_TIME",
            ["1", "0.2", "", "", ""],
        );

        let expected = LifeEffect::ForgeReduceTime {
            forge_types: vec![1],
            ratio: 0.2,
        };
        assert_eq!(parse(&row), Some(expected));
    }

    #[test]
    fn cook_perfect_multi_output_reads_a_fraction_food_types_and_ratio_from_row_32301() {
        let row = row(
            32301,
            "PROUD_EFFECT_COOK_PERFECT_MULTI_OUTPUT",
            ["1200", "1", "1", "", ""],
        );

        let expected = LifeEffect::CookPerfectMultiOutput {
            probability: 0.12,
            filter: CookFilter {
                foods: vec![CookFoodType::Heal],
                methods: Vec::new(),
            },
            extra_ratio: 1.0,
        };
        assert_eq!(parse(&row), Some(expected));
    }

    #[test]
    fn cook_prob_multi_output_reads_every_param_from_row_462301() {
        let row = row(
            462301,
            "PROUD_EFFECT_COOK_PROB_MULTI_OUTPUT",
            ["1800", "1,2,3,4", "1", "3", "1"],
        );

        let expected = LifeEffect::CookProbMultiOutput {
            probability: 0.18,
            filter: CookFilter {
                foods: vec![
                    CookFoodType::Heal,
                    CookFoodType::Attack,
                    CookFoodType::Function,
                    CookFoodType::Defense,
                ],
                methods: Vec::new(),
            },
            extra_count: 1,
            qualities: vec![3],
            extra_quality: 1,
        };
        assert_eq!(parse(&row), Some(expected));
    }

    #[test]
    fn cook_can_not_cook_takes_no_params_from_row_522301() {
        let row = row(522301, "PROUD_EFFECT_COOK_CAN_NOT_COOK", [""; 5]);

        assert_eq!(parse(&row), Some(LifeEffect::CookCanNotCook));
    }

    #[test]
    fn cook_add_bonus_prob_reads_its_ratio_filters_and_team_target() {
        let row = row(
            1,
            "PROUD_EFFECT_COOK_ADD_BONUS_PROB",
            ["0.5", "", "4", "EFFECT_TARGET_TEAM", ""],
        );

        let expected = LifeEffect::CookAddBonusProb {
            ratio: 0.5,
            filter: CookFilter {
                foods: Vec::new(),
                methods: vec![CookMethodType::Bake],
            },
            target: EffectTarget::Team,
        };
        assert_eq!(parse(&row), Some(expected));
    }

    #[test]
    fn effects_of_other_features_and_malformed_rows_are_skipped() {
        let expedition = row(
            322301,
            "PROUD_EFFECT_EXPEDITION_SHORTEN_TIME",
            ["1", "0.25", "", "", ""],
        );
        let malformed = row(
            1,
            "PROUD_EFFECT_FORGE_REDUCE_TIME",
            ["1", "fast", "", "", ""],
        );

        assert_eq!(parse(&expedition), None);
        assert_eq!(parse(&malformed), None);
    }
}
