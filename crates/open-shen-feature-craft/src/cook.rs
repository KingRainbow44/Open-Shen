//! Cooking: recipes, proficiency, auto quality, specialty dishes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::{self, open_state::OpenStateId};
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::{
    ActionReasonType, AvatarEscoffierSkillCookReq, AvatarEscoffierSkillCookRsp, CookDataNotify,
    CookRecipeData, ItemParam, PlayerCookArgsReq, PlayerCookArgsRsp, PlayerCookReq, PlayerCookRsp,
    Retcode,
};
use open_shen_resources::{ConstValues, CookBonusRow, CookBonusType, CookRecipeRow, Table};
use open_shen_types::{AvatarId, ConfigId, DropId, GroupId, ItemCount, ItemId, Uid, UnixMillis};
use tracing::{error, warn};

use crate::life::{EffectTarget, LifeEffect};
use crate::roll;
use crate::watchers::{self, CookReport};

pub const OPEN_STATE: OpenStateId = OpenStateId(9);
const MAX_QUALITY: u32 = 3;
const PERFECT: u32 = 3;
/// Auto cook quality stops drawing here.
const AUTO_COOK_LIMIT: u32 = 1000;
/// `FLT_EPSILON` is added before truncating an extra dish count.
const EXTRA_EPSILON: f32 = 1.192_092_9e-7;
/// The 7.2 cook request names no avatar: Escoffier's held skill is its only sender.
const ESCOFFIER: AvatarId = AvatarId(10000112);
/// `60, 30, 10, 21600016, 21600017, 21600018` in 7.2: three weights, then their drop trees.
pub(crate) const COOK_DROP_PARAM: &str = "CONST_VALUE_AVATAR_ESCOFFIER_SKILL_COOK_DROP_PARAM";
const HOUR_MS: i64 = 3_600_000;

/// `[game.craft]`, where a 0 cap refuses every Escoffier cook until the real weekly cap is known.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CookRules {
    pub escoffier_weekly_cap: u32,
}

/// Escoffier's ability cooks counted in the week of `last_cook`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct EscoffierCooks {
    pub(crate) last_cook: UnixMillis,
    pub(crate) cooks: u32,
}

/// Recipes unlocked or cooked, with proficiency, where a default recipe needs no entry.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cooking {
    /// The client shows it, and nothing in 3.4 raises it.
    pub grade: u32,
    pub recipes: BTreeMap<u32, u32>,
}

impl Cooking {
    pub fn proficiency(&self, recipe: u32) -> u32 {
        self.recipes.get(&recipe).copied().unwrap_or(0)
    }

    /// The stored recipes and the default rows login adds.
    pub fn unlocked(&self, recipes: &Table<CookRecipeRow>) -> BTreeSet<u32> {
        let defaults = recipes
            .iter()
            .filter(|recipe| recipe.is_default_unlocked)
            .map(|recipe| recipe.id);
        self.recipes.keys().copied().chain(defaults).collect()
    }

    /// A stored recipe with no row is skipped.
    pub fn maxed(&self, recipes: &Table<CookRecipeRow>) -> u32 {
        let maxed = self.recipes.iter().filter(|&(&id, &proficiency)| {
            recipes
                .get(id)
                .is_some_and(|recipe| proficiency >= recipe.max_proficiency)
        });
        maxed.count() as u32
    }
}

/// Once per recipe learned, handed to the quests by the seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecipeUnlocked {
    pub uid: Uid,
    pub recipe_id: u32,
}

impl Event for RecipeUnlocked {}

/// Assumed: a dish cooked at a quest pot, the 7.2 request's pot gadget, handed on by the seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoodCooked {
    pub uid: Uid,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub item_id: ItemId,
}

impl Event for FoodCooked {}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CookResult {
    pub qte_quality: u32,
    pub count: u32,
    pub proficiency: u32,
    pub items: Vec<ItemCount>,
    pub extra: Vec<ItemCount>,
}

pub fn is_unlocked(world: &World, player: Entity, recipe: &CookRecipeRow) -> bool {
    recipe.is_default_unlocked
        || world
            .get::<Cooking>(player)
            .is_some_and(|cooking| cooking.recipes.contains_key(&recipe.id))
}

/// A recipe with no row is locked.
pub fn is_recipe_unlocked(world: &World, player: Entity, recipe_id: u32) -> bool {
    let data = &world.resource::<GameData>().0;
    data.craft()
        .recipes
        .get(recipe_id)
        .is_some_and(|recipe| is_unlocked(world, player, recipe))
}

/// Checks run in a fixed order, each with its own retcode.
pub fn cook(world: &mut World, player: Entity, req: &PlayerCookReq) -> Result<CookResult, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let craft = data.craft();
    let (recipe, effects) = check_cook(world, player, req, &craft.recipes)?;
    let count = req.cook_count.max(1);

    // Step 1: Pick the quality, rolling it for an auto cook.
    let (qte_quality, qualities) = pick_qualities(world, player, req, recipe, count)?;

    // Step 2: Price the cook and work out the dishes.
    let input = scaled(&recipe.input_vec, count).ok_or(Retcode::FAIL)?;
    let cost = item::check_cost(world, player, &Cost(input), ActionReasonType::COOK)
        .map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;

    let bonus = craft.bonuses.get((AvatarId(req.assist_avatar), recipe.id));
    let outputs = cook_outputs(world, recipe, bonus, &effects, &qualities)?;
    let reason = ActionReason::new(ActionReasonType::COOK);
    let mut granted = outputs.items.clone();
    granted.extend(outputs.extra.iter().copied());
    item::check_grant(world, player, &granted, reason)?;

    // Step 3: Pay, grant and add the proficiency.
    item::pay(world, cost);
    item::grant(world, player, &granted, reason);
    add_cook_proficiency(world, player, recipe, bonus, &effects, qte_quality);

    let proficiency = world
        .get::<Cooking>(player)
        .map_or(0, |cooking| cooking.proficiency(recipe.id));

    let report = CookReport { quality: qte_quality, count };
    watchers::cooked(world, player, &report);
    publish_pot_cook(world, player, req, &outputs.items);

    Ok(CookResult {
        qte_quality,
        count,
        proficiency,
        items: outputs.items,
        extra: outputs.extra,
    })
}

fn check_cook<'a>(
    world: &World,
    player: Entity,
    req: &PlayerCookReq,
    recipes: &'a Table<CookRecipeRow>,
) -> Result<(&'a CookRecipeRow, Vec<LifeEffect>), Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let Some(assist) = avatar::by_id(world, player, AvatarId(req.assist_avatar)) else {
        return Err(Retcode::CAN_NOT_FIND_AVATAR);
    };

    let Some(recipe) = recipes.get(req.recipe_id) else {
        return Err(Retcode::RECIPE_NOT_EXIST);
    };

    if !is_unlocked(world, player, recipe) {
        return Err(Retcode::RECIPE_LOCKED);
    }

    if req.qte_quality > MAX_QUALITY {
        warn!(
            "cook quality {} is past the max_qte_quality",
            req.qte_quality
        );
        return Err(Retcode::FAIL);
    }

    let effects = cook_effects(world, player, assist, recipe);
    if effects
        .iter()
        .any(|effect| matches!(effect, LifeEffect::CookCanNotCook))
    {
        return Err(Retcode::AVATAR_CAN_NOT_COOK);
    }

    Ok((recipe, effects))
}

fn pick_qualities(
    world: &mut World,
    player: Entity,
    req: &PlayerCookReq,
    recipe: &CookRecipeRow,
    count: u32,
) -> Result<(u32, BTreeMap<u32, u32>), Retcode> {
    let auto = req.qte_quality == 0 || count > 1;
    if !auto {
        return Ok((req.qte_quality, BTreeMap::from([(req.qte_quality, 1)])));
    }

    let old = world
        .get::<Cooking>(player)
        .map_or(0, |cooking| cooking.proficiency(recipe.id));
    if old < recipe.max_proficiency {
        return Err(Retcode::RECIPE_NOT_AUTO_QTE);
    }

    let rolled = roll_auto_qualities(&recipe.qte_quality_weight_vec, count, rng(world));
    if rolled.is_empty() {
        error!("recipe {} rolled no auto quality", recipe.id);
        return Err(Retcode::FAIL);
    }

    Ok((PERFECT, rolled))
}

fn add_cook_proficiency(
    world: &mut World,
    player: Entity,
    recipe: &CookRecipeRow,
    bonus: Option<&CookBonusRow>,
    effects: &[LifeEffect],
    qte_quality: u32,
) {
    if qte_quality == PERFECT {
        let extra = extra_proficiency(effects);
        add_proficiency(world, player, recipe, extra.saturating_add(1));
    }

    if let Some(bonus) = bonus.filter(|bonus| bonus.bonus_type == CookBonusType::Proficiency) {
        match bonus.param_vec.first() {
            Some(&amount) => add_proficiency(world, player, recipe, amount),
            None => warn!(
                "cook bonus for recipe {} has no proficiency param",
                recipe.id
            ),
        }
    }
}

/// One per dish line.
///
/// A cook naming no pot gadget raises none.
fn publish_pot_cook(world: &mut World, player: Entity, req: &PlayerCookReq, dishes: &[ItemCount]) {
    let group_id = GroupId(req.cooking_gadget_group_id);
    let config_id = ConfigId(req.cooking_gadget_config_id);
    if group_id.0 == 0 || config_id.0 == 0 {
        return;
    }

    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    for dish in dishes {
        let cooked = FoodCooked { uid, group_id, config_id, item_id: dish.item };
        emit(world, cooked);
    }
}

/// The widest `CookWidenJudgeArea`, 0 without one.
pub fn qte_range_ratio(
    world: &World,
    player: Entity,
    req: &PlayerCookArgsReq,
) -> Result<f32, Retcode> {
    let Some(assist) = avatar::by_id(world, player, AvatarId(req.assist_avatar)) else {
        return Err(Retcode::CAN_NOT_FIND_AVATAR);
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(recipe) = data.craft().recipes.get(req.recipe_id) else {
        return Err(Retcode::RECIPE_NOT_EXIST);
    };

    let mut widest = 0.0_f32;
    for effect in cook_effects(world, player, assist, recipe) {
        if let LifeEffect::CookWidenJudgeArea { ratio, .. } = effect {
            widest = widest.max(ratio);
        }
    }

    Ok(widest)
}

/// One weighted draw per dish, capped at 1000 draws.
pub fn roll_auto_qualities(weights: &[u32], count: u32, rng: &mut WorldRng) -> BTreeMap<u32, u32> {
    let total: u32 = weights.iter().sum();
    let quality = |index: usize| (index as u32 + 1).min(MAX_QUALITY);
    if let Some(index) = weights.iter().position(|&weight| weight == total) {
        return BTreeMap::from([(quality(index), count)]);
    }

    let choices: Vec<(usize, u32)> = weights.iter().copied().enumerate().collect();
    let mut qualities = BTreeMap::new();
    for _ in 0..count.min(AUTO_COOK_LIMIT) {
        let Some(&index) = rng.pick_weighted(&choices) else {
            break;
        };
        *qualities.entry(quality(index)).or_insert(0) += 1;
    }

    qualities
}

struct Outputs {
    items: Vec<ItemCount>,
    extra: Vec<ItemCount>,
}

fn cook_outputs(
    world: &mut World,
    recipe: &CookRecipeRow,
    bonus: Option<&CookBonusRow>,
    effects: &[LifeEffect],
    qualities: &BTreeMap<u32, u32>,
) -> Result<Outputs, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut items = BTreeMap::new();
    let mut extra = BTreeMap::new();
    for (&quality, &count) in qualities {
        let Some(default) = recipe.quality_output_vec.get(quality as usize - 1) else {
            error!("recipe {} has no output for quality {quality}", recipe.id);
            return Err(Retcode::FAIL);
        };

        let mut output = vec![ItemCount {
            item: default.item,
            count: default.count.saturating_mul(count),
        }];

        if let Some(bonus) = bonus {
            let known = |item: ItemId| data.item().materials.contains(item);
            if let Some(replaced) =
                replace_with_bonus(bonus, effects, quality, *default, count, known, rng(world))
            {
                output = replaced;
            }
        }

        for line in &output {
            roll::add(&mut items, line.item, line.count);
        }

        extra_on_quality(recipe, effects, quality, &output, &mut extra, rng(world));
    }

    Ok(Outputs {
        items: roll::lines(&items),
        extra: roll::lines(&extra),
    })
}

/// `None` keeps the default output.
fn replace_with_bonus(
    bonus: &CookBonusRow,
    effects: &[LifeEffect],
    quality: u32,
    default: ItemCount,
    count: u32,
    known: impl Fn(ItemId) -> bool,
    rng: &mut WorldRng,
) -> Option<Vec<ItemCount>> {
    if bonus.bonus_type != CookBonusType::Replace {
        return None;
    }

    let &percent = bonus.complex_param_vec.get(quality as usize - 1)?;
    let Some(&bonus_item) = bonus.param_vec.first() else {
        warn!("cook bonus of recipe {} names no dish", bonus.recipe_id);
        return None;
    };

    let bonus_item = ItemId(bonus_item);
    if !known(bonus_item) {
        warn!("cook bonus dish {bonus_item} has no material row");
        return None;
    }

    let percent = bonus_percent(percent, effects);
    let replaced = roll::binomial(rng, count, f64::from(percent) / 100.0);
    let mut output = Vec::new();
    if replaced > 0 {
        output.push(ItemCount {
            item: bonus_item,
            count: replaced.saturating_mul(default.count),
        });
    }

    if replaced < count {
        output.push(ItemCount {
            item: default.item,
            count: (count - replaced).saturating_mul(default.count),
        });
    }

    Some(output)
}

/// The largest ratio scales the percent, rounded.
fn bonus_percent(percent: u32, effects: &[LifeEffect]) -> u32 {
    let largest = effects
        .iter()
        .filter_map(|effect| match effect {
            LifeEffect::CookAddBonusProb { ratio, .. } => Some(*ratio),
            _ => None,
        })
        .fold(0.0_f32, f32::max);
    ((largest + 1.0) * percent as f32 + 0.5) as u32
}

fn extra_on_quality(
    recipe: &CookRecipeRow,
    effects: &[LifeEffect],
    quality: u32,
    output: &[ItemCount],
    extra: &mut BTreeMap<ItemId, u32>,
    rng: &mut WorldRng,
) {
    for effect in effects {
        match effect {
            LifeEffect::CookPerfectMultiOutput { probability, extra_ratio, .. }
                if quality == PERFECT =>
            {
                for line in output {
                    let hits = roll::binomial(rng, line.count, f64::from(*probability));
                    let count = (hits as f32 * (extra_ratio + EXTRA_EPSILON)) as u32;
                    roll::add(extra, line.item, count);
                }
            }
            LifeEffect::CookProbMultiOutput {
                probability,
                extra_count,
                qualities,
                extra_quality,
                ..
            } if qualities.contains(&quality) => {
                let index = extra_quality.saturating_sub(1) as usize;
                let Some(dish) = recipe.quality_output_vec.get(index) else {
                    warn!("recipe {} has no quality {extra_quality} dish", recipe.id);
                    continue;
                };

                let total = output
                    .iter()
                    .fold(0u32, |sum, line| sum.saturating_add(line.count));
                let hits = roll::binomial(rng, total, f64::from(*probability));
                roll::add(extra, dish.item, hits.saturating_mul(*extra_count));
            }
            _ => {}
        }
    }
}

fn extra_proficiency(effects: &[LifeEffect]) -> u32 {
    effects
        .iter()
        .filter_map(|effect| match effect {
            LifeEffect::CookExtraProficiency { amount, .. } => Some(*amount),
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

/// Capped at the recipe's max.
///
/// The entry is created if missing.
fn add_proficiency(world: &mut World, player: Entity, recipe: &CookRecipeRow, delta: u32) {
    let mut entity = world.entity_mut(player);
    let mut cooking = entity.entry::<Cooking>().or_default().into_mut();
    let proficiency = cooking.recipes.entry(recipe.id).or_insert(0);
    let old = *proficiency;
    *proficiency = old.saturating_add(delta).min(recipe.max_proficiency);

    if old < recipe.max_proficiency && *proficiency >= recipe.max_proficiency {
        watchers::skilled(world, player);
    }
}

/// A non-team talent counts only on the assist avatar.
fn cook_effects(
    world: &World,
    player: Entity,
    assist: Entity,
    recipe: &CookRecipeRow,
) -> Vec<LifeEffect> {
    let mut holders: Vec<Entity> = world
        .get::<ActiveTeam>(player)
        .map(|team| team.avatars.clone())
        .unwrap_or_default();
    holders.push(assist);

    let mut by_skill = BTreeMap::new();
    for holder in holders {
        for (skill, effect) in crate::life::effects_of(world, holder) {
            let from_assist = holder == assist;
            let entry = by_skill.entry(skill).or_insert((effect, false));
            entry.1 |= from_assist;
        }
    }

    by_skill
        .into_values()
        .filter(|(effect, from_assist)| *from_assist || effect.target() == EffectTarget::Team)
        .filter(|(effect, _)| {
            effect
                .cook_filter()
                .is_none_or(|filter| filter.matches(recipe))
        })
        .map(|(effect, _)| effect)
        .collect()
}

fn scaled(lines: &[ItemCount], count: u32) -> Option<Vec<ItemCount>> {
    lines
        .iter()
        .map(|line| {
            Some(ItemCount {
                item: line.item,
                count: line.count.checked_mul(count)?,
            })
        })
        .collect()
}

fn rng(world: &mut World) -> &mut WorldRng {
    world.resource_mut::<WorldRng>().into_inner()
}

pub(crate) fn item_params(lines: &[ItemCount]) -> Vec<ItemParam> {
    lines
        .iter()
        .map(|line| ItemParam {
            item_id: line.item.0,
            count: line.count,
            ..ItemParam::default()
        })
        .collect()
}

pub(crate) fn on_player_cook(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerCookReq,
) -> PlayerCookRsp {
    match cook(world, ctx.player, &req) {
        Ok(result) => PlayerCookRsp {
            recipe_data: Some(CookRecipeData {
                recipe_id: req.recipe_id,
                proficiency: result.proficiency,
                ..CookRecipeData::default()
            }),
            item_list: item_params(&result.items),
            extra_item_list: item_params(&result.extra),
            cook_count: result.count,
            qte_quality: result.qte_quality,
            ..PlayerCookRsp::default()
        },
        Err(retcode) => PlayerCookRsp { retcode: retcode.0, ..PlayerCookRsp::default() },
    }
}

pub(crate) fn on_player_cook_args(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerCookArgsReq,
) -> PlayerCookArgsRsp {
    match qte_range_ratio(world, ctx.player, &req) {
        Ok(qte_range_ratio) => {
            PlayerCookArgsRsp { qte_range_ratio, ..PlayerCookArgsRsp::default() }
        }
        Err(retcode) => PlayerCookArgsRsp { retcode: retcode.0, ..PlayerCookArgsRsp::default() },
    }
}

/// Stored recipes, then default ones never cooked at 0.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let cooking = world.get::<Cooking>(player).cloned().unwrap_or_default();
    let mut recipe_data_list: Vec<CookRecipeData> = cooking
        .recipes
        .iter()
        .map(|(&recipe_id, &proficiency)| CookRecipeData {
            recipe_id,
            proficiency,
            ..CookRecipeData::default()
        })
        .collect();
    let defaults = data
        .craft()
        .recipes
        .iter()
        .filter(|row| row.is_default_unlocked && !cooking.recipes.contains_key(&row.id));
    recipe_data_list.extend(
        defaults.map(|row| CookRecipeData { recipe_id: row.id, ..CookRecipeData::default() }),
    );

    let notify = CookDataNotify {
        recipe_data_list,
        grade: cooking.grade,
        ..CookDataNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Rolls one const row tree for an owned avatar under the weekly cap.
///
/// A gap in the data fails with `FAIL`.
pub fn ability_cook(
    world: &mut World,
    player: Entity,
    avatar: AvatarId,
) -> Result<Vec<ItemCount>, Retcode> {
    if avatar::by_id(world, player, avatar).is_none() {
        return Err(Retcode::CAN_NOT_FIND_AVATAR);
    }

    let cap = world.resource::<CookRules>().escoffier_weekly_cap;
    if cooks_this_week(world, player) >= cap {
        return Err(Retcode::ESCOFFIER_SKILL_COOK_OVER_LIMIT);
    }

    let data = world.resource::<GameData>().0.clone();
    let drops = cook_drops(&data.item().const_values);
    let drop = drops.and_then(|drops| {
        let mut rng = world.resource_mut::<WorldRng>();
        pick_drop(&drops, &mut |bound| rng.below(bound))
    });

    let Some(drop) = drop else {
        return Err(cook_refused(avatar, "its const row has no drop to pick"));
    };

    let level = basic::level(world, player);
    let reason = ActionReason::new(ActionReasonType::COOK);
    let items = item::roll_drop(world, player, drop, 1, level, reason.item_limit)
        .map_err(|error| cook_refused(avatar, &error.to_string()))?;
    item::check_grant(world, player, &items, reason)?;
    item::grant(world, player, &items, reason);
    count_cook(world, player);

    Ok(items)
}

/// A count from an earlier week is none.
///
/// One stamped at a later clock holds through its week.
fn cooks_this_week(world: &World, player: Entity) -> u32 {
    let Some(cooks) = world.get::<EscoffierCooks>(player).copied() else {
        return 0;
    };
    let now = world.resource::<WallClock>().now();

    if week_of(world, cooks.last_cook) >= week_of(world, now) {
        cooks.cooks
    } else {
        0
    }
}

fn count_cook(world: &mut World, player: Entity) {
    let cooks = cooks_this_week(world, player) + 1;
    let now = world.resource::<WallClock>().now();
    let mut entity = world.entity_mut(player);
    let mut counted = entity.entry::<EscoffierCooks>().or_default().into_mut();

    *counted = EscoffierCooks { last_cook: counted.last_cook.max(now), cooks };
}

/// The local day of the Monday whose daily reset opens `at`'s week.
fn week_of(world: &World, at: UnixMillis) -> i64 {
    let rules = *world.resource::<DailyRules>();
    let reset_ms = i64::from(rules.reset_hour) * HOUR_MS;

    rules.timezone.monday(at, reset_ms)
}

fn cook_refused(avatar: AvatarId, why: &str) -> Retcode {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!(
            "ability cook for avatar {} refused ({count} so far): {why}",
            avatar.0
        );
    }

    Retcode::FAIL
}

/// The const row's (weight, tree) pairs.
///
/// `None` unless all six slots parse.
fn cook_drops(constants: &ConstValues) -> Option<[(u32, DropId); 3]> {
    let slot = |at| constants.u32_at(COOK_DROP_PARAM, at);
    let pair = |at| Some((slot(at)?, DropId(slot(at + 3)?)));

    Some([pair(0)?, pair(1)?, pair(2)?])
}

/// `below(total)` lands in one pair's share.
///
/// `None` for a zero or overflowing total.
fn pick_drop(drops: &[(u32, DropId)], below: &mut dyn FnMut(u32) -> u32) -> Option<DropId> {
    let total = drops
        .iter()
        .try_fold(0u32, |total, &(weight, _)| total.checked_add(weight))?;
    if total == 0 {
        return None;
    }

    let mut drawn = below(total);
    for &(weight, drop) in drops {
        if drawn < weight {
            return Some(drop);
        }
        drawn -= weight;
    }

    None
}

/// AstaPS's 7.x handling: the dish in `item_list`, or only a retcode when none is granted.
pub(crate) fn on_escoffier_cook(
    world: &mut World,
    ctx: &HandlerCtx,
    _: AvatarEscoffierSkillCookReq,
) -> AvatarEscoffierSkillCookRsp {
    match ability_cook(world, ctx.player, ESCOFFIER) {
        Ok(items) => AvatarEscoffierSkillCookRsp {
            item_list: item_params(&items),
            ..AvatarEscoffierSkillCookRsp::default()
        },
        Err(retcode) => AvatarEscoffierSkillCookRsp {
            retcode: retcode.0,
            ..AvatarEscoffierSkillCookRsp::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::open_state;
    use open_shen_resources::{ConstValueRow, WatcherTriggerType};

    use super::*;
    use crate::testing::*;

    const WEEK_SECS: u64 = 7 * 24 * 60 * 60;

    fn req(recipe_id: u32, qte_quality: u32, cook_count: u32) -> PlayerCookReq {
        PlayerCookReq {
            recipe_id,
            qte_quality,
            cook_count,
            assist_avatar: COOK.0,
            ..PlayerCookReq::default()
        }
    }

    #[test]
    fn a_zero_count_cooks_one_dish() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);

        let result = cook(&mut harness.world, harness.player, &req(RECIPE, 3, 0)).unwrap();

        assert_eq!(result.count, 1);
        assert_eq!(result.items, [line(PERFECT_DISH, 1)]);
        assert_eq!(harness.count(RICE), 8);
    }

    #[test]
    fn an_unknown_assist_avatar_is_refused_first() {
        let mut harness = Harness::new();
        let mut request = req(42, 3, 1);
        request.assist_avatar = 1;

        let result = cook(&mut harness.world, harness.player, &request);

        assert_eq!(result, Err(Retcode::CAN_NOT_FIND_AVATAR));
    }

    #[test]
    fn a_closed_cook_state_is_refused_before_any_payment() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        open_state::set(&mut harness.world, harness.player, OPEN_STATE, 0);

        let result = cook(&mut harness.world, harness.player, &req(RECIPE, 3, 1));

        assert_eq!(result, Err(Retcode::OPEN_STATE_NOT_OPEN));
        assert_eq!(harness.count(RICE), 10);
    }

    #[test]
    fn a_locked_recipe_is_refused_before_any_payment() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);

        let result = cook(
            &mut harness.world,
            harness.player,
            &req(LOCKED_RECIPE, 3, 1),
        );

        assert_eq!(result, Err(Retcode::RECIPE_LOCKED));
        assert_eq!(harness.count(RICE), 10);
    }

    #[test]
    fn a_quality_above_perfect_fails() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);

        let result = cook(&mut harness.world, harness.player, &req(RECIPE, 4, 1));

        assert_eq!(result, Err(Retcode::FAIL));
    }

    #[test]
    fn auto_cooking_below_max_proficiency_is_refused() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);

        let by_zero_quality = cook(&mut harness.world, harness.player, &req(RECIPE, 0, 1));
        let by_count = cook(&mut harness.world, harness.player, &req(RECIPE, 3, 2));

        assert_eq!(by_zero_quality, Err(Retcode::RECIPE_NOT_AUTO_QTE));
        assert_eq!(by_count, Err(Retcode::RECIPE_NOT_AUTO_QTE));
    }

    #[test]
    fn a_short_ingredient_is_item_count_not_enough() {
        let mut harness = Harness::new();
        harness.give(RICE, 1);

        let result = cook(&mut harness.world, harness.player, &req(RECIPE, 3, 1));

        assert_eq!(result, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
    }

    #[test]
    fn only_a_perfect_cook_raises_proficiency() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);

        let failed = cook(&mut harness.world, harness.player, &req(RECIPE, 1, 1)).unwrap();
        let normal = cook(&mut harness.world, harness.player, &req(RECIPE, 2, 1)).unwrap();
        let perfect = cook(&mut harness.world, harness.player, &req(RECIPE, 3, 1)).unwrap();

        assert_eq!(failed.proficiency, 0);
        assert_eq!(normal.proficiency, 0);
        assert_eq!(normal.items, [line(NORMAL_DISH, 1)]);
        assert_eq!(perfect.proficiency, 1);
    }

    #[test]
    fn proficiency_never_exceeds_the_recipe_max() {
        let mut harness = Harness::new();
        harness.give(RICE, 20);

        for _ in 0..4 {
            cook(&mut harness.world, harness.player, &req(RECIPE, 3, 1)).unwrap();
        }

        let cooking = harness.world.get::<Cooking>(harness.player).unwrap();
        assert_eq!(cooking.proficiency(RECIPE), RECIPE_MAX_PROFICIENCY);
    }

    #[test]
    fn auto_cooking_at_max_proficiency_answers_perfect_with_the_rolled_dishes() {
        let mut harness = Harness::new();
        harness.give(RICE, 20);
        harness.set_proficiency(RECIPE, RECIPE_MAX_PROFICIENCY);

        let result = cook(&mut harness.world, harness.player, &req(RECIPE, 0, 5)).unwrap();

        assert_eq!(result.qte_quality, 3);
        assert_eq!(result.count, 5);
        assert_eq!(result.items, [line(PERFECT_DISH, 5)]);
        assert_eq!(harness.count(PERFECT_DISH), 5);
        assert_eq!(harness.count(RICE), 10);
    }

    #[test]
    fn each_dish_cooked_at_a_pot_is_published_with_the_pot() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        let mut request = req(RECIPE, 2, 1);
        request.cooking_gadget_group_id = 133601030;
        request.cooking_gadget_config_id = 30001;

        cook(&mut harness.world, harness.player, &request).unwrap();
        harness.settle();

        let cooked = FoodCooked {
            uid: UID,
            group_id: GroupId(133601030),
            config_id: ConfigId(30001),
            item_id: NORMAL_DISH,
        };

        assert_eq!(harness.world.resource::<PotCooks>().0, [cooked]);
    }

    #[test]
    fn a_cook_naming_no_pot_publishes_nothing() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);

        cook(&mut harness.world, harness.player, &req(RECIPE, 3, 1)).unwrap();
        harness.settle();

        assert!(harness.world.get_resource::<PotCooks>().is_none());
    }

    #[test]
    fn auto_qualities_follow_the_weight_vector() {
        let mut rng = WorldRng::from_seed(3);

        let certain = roll_auto_qualities(&[0, 0, 100], 7, &mut rng);
        let mixed = roll_auto_qualities(&[0, 50, 50], 2000, &mut rng);

        assert_eq!(certain, BTreeMap::from([(3, 7)]));
        assert_eq!(mixed.values().sum::<u32>(), AUTO_COOK_LIMIT);
        assert!(!mixed.contains_key(&1));
        assert!((400..600).contains(&mixed[&2]), "{mixed:?}");
    }

    #[test]
    fn a_specialty_replaces_dishes_of_every_quality_at_that_qualitys_percent() {
        let certain = CookBonusRow {
            bonus_type: CookBonusType::Replace,
            param_vec: vec![SPECIALTY.0],
            complex_param_vec: vec![0, 100, 0],
            ..CookBonusRow::default()
        };

        let mut rng = WorldRng::from_seed(1);
        let normal = line(NORMAL_DISH, 2);

        let at_normal = replace_with_bonus(&certain, &[], 2, normal, 3, |_| true, &mut rng);
        let at_perfect = replace_with_bonus(&certain, &[], 3, normal, 3, |_| true, &mut rng);

        assert_eq!(at_normal, Some(vec![line(SPECIALTY, 6)]));
        assert_eq!(at_perfect, Some(vec![line(NORMAL_DISH, 6)]));
    }

    #[test]
    fn a_specialty_with_an_unknown_dish_replaces_nothing() {
        let bonus = CookBonusRow {
            bonus_type: CookBonusType::Replace,
            param_vec: vec![SPECIALTY.0],
            complex_param_vec: vec![100, 100, 100],
            ..CookBonusRow::default()
        };

        let mut rng = WorldRng::from_seed(1);

        let result = replace_with_bonus(
            &bonus,
            &[],
            3,
            line(PERFECT_DISH, 1),
            1,
            |_| false,
            &mut rng,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn add_bonus_prob_scales_the_specialty_percent_by_the_largest_ratio() {
        let effect = |ratio| LifeEffect::CookAddBonusProb {
            ratio,
            filter: Default::default(),
            target: EffectTarget::Team,
        };

        assert_eq!(bonus_percent(15, &[]), 15);
        assert_eq!(bonus_percent(15, &[effect(0.5), effect(1.0)]), 30);
        assert_eq!(bonus_percent(15, &[effect(0.1)]), 17);
    }

    #[test]
    fn add_bonus_prob_counts_team_talents_of_the_team_and_solo_ones_of_the_assist() {
        let mut harness = Harness::new();
        let cook_avatar = avatar::by_id(&harness.world, harness.player, COOK).unwrap();
        let no_cook = avatar::by_id(&harness.world, harness.player, NO_COOK).unwrap();
        let doubler = avatar::by_id(&harness.world, harness.player, DOUBLER).unwrap();

        add_proud_skill(&mut harness.world, no_cook, ADD_BONUS_TEAM);
        add_proud_skill(&mut harness.world, doubler, ADD_BONUS_SOLO);

        let data = harness.world.resource::<GameData>().0.clone();
        let recipe = data.craft().recipes.get(RECIPE).unwrap();
        let percent = |world: &World, assist| {
            bonus_percent(10, &cook_effects(world, harness.player, assist, recipe))
        };

        let off_team = percent(&harness.world, cook_avatar);
        let team = ActiveTeam { avatars: vec![no_cook, doubler], current: no_cook };
        harness.world.entity_mut(harness.player).insert(team);
        let in_team = percent(&harness.world, cook_avatar);
        let solo_on_assist = percent(&harness.world, doubler);

        assert_eq!(off_team, 10);
        assert_eq!(in_team, 15);
        assert_eq!(solo_on_assist, 20);
    }

    #[test]
    fn the_assists_specialty_is_cooked_by_the_req() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        harness.set_proficiency(SPECIALTY_RECIPE, 0);

        let result = cook(
            &mut harness.world,
            harness.player,
            &req(SPECIALTY_RECIPE, 3, 1),
        )
        .unwrap();

        assert_eq!(result.items, [line(SPECIALTY, 1)]);
        assert!(result.extra.is_empty());
    }

    #[test]
    fn an_avatar_that_cannot_cook_is_refused() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        let mut request = req(RECIPE, 3, 1);
        request.assist_avatar = NO_COOK.0;

        let result = cook(&mut harness.world, harness.player, &request);

        assert_eq!(result, Err(Retcode::AVATAR_CAN_NOT_COOK));
        assert_eq!(harness.count(RICE), 10);
    }

    #[test]
    fn a_perfect_multi_output_talent_adds_extra_dishes_only_on_perfect() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        let mut request = req(RECIPE, 3, 1);
        request.assist_avatar = DOUBLER.0;

        let perfect = cook(&mut harness.world, harness.player, &request).unwrap();
        request.qte_quality = 2;
        let normal = cook(&mut harness.world, harness.player, &request).unwrap();

        assert_eq!(perfect.extra, [line(PERFECT_DISH, 1)]);
        assert!(normal.extra.is_empty());
        assert_eq!(harness.count(PERFECT_DISH), 2);
    }

    #[test]
    fn the_args_ratio_is_zero_without_a_widening_talent() {
        let mut harness = Harness::new();
        let args = PlayerCookArgsReq {
            recipe_id: RECIPE,
            assist_avatar: COOK.0,
            ..PlayerCookArgsReq::default()
        };

        let missing = PlayerCookArgsReq { recipe_id: 42, ..args.clone() };

        assert_eq!(
            qte_range_ratio(&harness.world, harness.player, &args),
            Ok(0.0)
        );
        assert_eq!(
            qte_range_ratio(&harness.world, harness.player, &missing),
            Err(Retcode::RECIPE_NOT_EXIST)
        );
        harness.settle();
    }

    #[test]
    fn escoffier_cook_drops_read_three_weights_then_their_trees() {
        let row = |value: &[&str]| ConstValueRow {
            name: COOK_DROP_PARAM.to_owned(),
            value: value.iter().map(|slot| slot.to_string()).collect(),
        };

        let read = |value: &[&str]| {
            let constants = ConstValues::from_rows("constants", vec![row(value)]).unwrap();
            cook_drops(&constants)
        };

        let drops = read(&["60", "30", "10", "21600016", "21600017", "21600018"]);
        let short = read(&["60", "30", "10", "21600016", "21600017"]);

        let expected = [
            (60, DropId(21600016)),
            (30, DropId(21600017)),
            (10, DropId(21600018)),
        ];
        assert_eq!(drops, Some(expected));
        assert_eq!(short, None);
    }

    #[test]
    fn the_cook_tree_is_picked_by_its_weight() {
        let drops = [(60, DropId(1)), (30, DropId(2)), (10, DropId(3))];
        let pick = |drawn: u32| pick_drop(&drops, &mut |bound| drawn.min(bound - 1));

        let picked = [0, 59, 60, 89, 90, 99].map(pick);
        let nothing = pick_drop(&[(0, DropId(1))], &mut |_| 0);
        let overflowing = pick_drop(&[(u32::MAX, DropId(1)), (1, DropId(2))], &mut |_| 0);

        let trees = [1, 1, 2, 2, 3, 3].map(|tree| Some(DropId(tree)));
        assert_eq!(picked, trees);
        assert_eq!(nothing, None);
        assert_eq!(overflowing, None);
    }

    fn cap_cooks(harness: &mut Harness, cap: u32) {
        let rules = CookRules { escoffier_weekly_cap: cap };
        harness.world.insert_resource(rules);
    }

    #[test]
    fn an_ability_cook_grants_the_picked_trees_dish() {
        let mut harness = Harness::new();
        cap_cooks(&mut harness, 1);

        let result = ability_cook(&mut harness.world, harness.player, COOK);

        assert_eq!(result, Ok(vec![line(DROPPED_DISH, 1)]));
        assert_eq!(harness.count(DROPPED_DISH), 1);
    }

    #[test]
    fn an_ability_cook_for_an_avatar_the_player_lacks_is_refused() {
        let mut harness = Harness::new();

        let result = ability_cook(&mut harness.world, harness.player, ESCOFFIER);

        assert_eq!(result, Err(Retcode::CAN_NOT_FIND_AVATAR));
    }

    #[test]
    fn an_ability_cook_is_refused_over_limit_while_the_weekly_cap_is_unset() {
        let mut harness = Harness::new();

        let result = ability_cook(&mut harness.world, harness.player, COOK);

        assert_eq!(result, Err(Retcode::ESCOFFIER_SKILL_COOK_OVER_LIMIT));
        assert_eq!(harness.count(DROPPED_DISH), 0);
    }

    #[test]
    fn the_weekly_cook_cap_refuses_until_the_next_week() {
        let mut harness = Harness::new();
        cap_cooks(&mut harness, 1);

        let first = ability_cook(&mut harness.world, harness.player, COOK);
        let capped = ability_cook(&mut harness.world, harness.player, COOK);
        harness.advance_secs(WEEK_SECS);
        let next_week = ability_cook(&mut harness.world, harness.player, COOK);

        assert!(first.is_ok() && next_week.is_ok());
        assert_eq!(capped, Err(Retcode::ESCOFFIER_SKILL_COOK_OVER_LIMIT));
        assert_eq!(harness.count(DROPPED_DISH), 2);
    }

    #[test]
    fn a_cook_counts_its_dishes_toward_do_cook() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        harness.set_proficiency(RECIPE, RECIPE_MAX_PROFICIENCY);
        let watcher = harness.watch(1, WatcherTriggerType::DoCook, ["1", ""]);

        cook(&mut harness.world, harness.player, &req(RECIPE, 0, 5)).unwrap();

        assert_eq!(harness.watched(watcher), 5);
    }

    #[test]
    fn reaching_full_proficiency_counts_toward_skilled_at_recipe() {
        let mut harness = Harness::new();
        harness.give(RICE, 20);
        harness.set_proficiency(RECIPE, RECIPE_MAX_PROFICIENCY - 1);
        let watcher = harness.watch(1, WatcherTriggerType::SkilledAtRecipe, ["", ""]);
        let before = harness.watched(watcher);

        cook(&mut harness.world, harness.player, &req(RECIPE, 3, 1)).unwrap();

        assert_eq!((before, harness.watched(watcher)), (0, 1));
    }
}
