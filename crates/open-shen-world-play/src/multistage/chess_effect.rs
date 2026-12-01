//! Official `TowerDefensePlay`'s picked cards and the `CardEffectBase` effects they carry.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_proto::game::ChessCardInfo;
use open_shen_resources::{
    ChessCardEffectRow, ChessCardEffectType, ChessCardQuality, ChessCardRow, ChessCardTarget,
    ChessCardType,
};
use open_shen_types::Uid;
use tracing::warn;

use super::chess::{CardEnv, ChessPlay, add_points};

/// Official `CardInfo::MAIN_EFFECT_INDEX`: the card's own effect, the extras count from 1.
const MAIN_EFFECT: u32 = 0;
/// Official `countUniqueActiveCardsById`'s excluded types.
const UNCOUNTED_TYPES: [ChessCardType; 2] = [ChessCardType::Curse, ChessCardType::Challenge];
/// Card effect factors are in ten-thousandths.
const FACTOR_SCALE: f64 = 0.0001;
/// Official `modifyQualityWeightMapByEffect` bounds the good and perfect weights to this total.
const QUALITY_TOTAL: i64 = 100;

/// Official `CardInfo`, keyed by its pick index in `ChessCards::picked`.
#[derive(Clone, Debug, PartialEq)]
pub struct PickedCard {
    pub card_id: u32,
    pub uid: Uid,
    pub quality: ChessCardQuality,
    pub card_type: ChessCardType,
    pub is_show_on_pick: bool,
    pub pick_round: u32,
    pub stack: u32,
    pub effects: BTreeMap<u32, CardEffect>,
}

/// Official `CardEffectBase`; `started` is official's presence in `card_effect_map_`.
#[derive(Clone, Debug, PartialEq)]
pub struct CardEffect {
    pub kind: EffectKind,
    pub begin_round: u32,
    /// 0 never expires.
    pub end_round: u32,
    pub started: bool,
    pub expired: bool,
    pub instant: bool,
}

/// The built effect types; a type param the client enum lacks matches no card.
#[derive(Clone, Debug, PartialEq)]
pub enum EffectKind {
    SetSgv {
        key: String,
        value: f32,
        gadgets: BTreeSet<u32>,
    },
    ModKillPoints {
        factor: f64,
        delta: f64,
    },
    GrantPoints(u32),
    KillGears(u32),
    RandomRemove {
        card_type: Option<ChessCardType>,
        count: u32,
    },
    PointsOnRoundEnd(f64),
    PickCardLte {
        key: String,
        value: f32,
        max_cards: u32,
        last_stack: u32,
    },
    ModCardCost {
        factor: f64,
        card_type: Option<ChessCardType>,
    },
    TypeCountNoCost {
        card_type: Option<ChessCardType>,
        goal: u32,
        quality: Option<ChessCardQuality>,
        progress: u32,
    },
    ModCandidateCards(i32),
    ModQualityProb {
        perfect: i64,
        good: i64,
    },
    FreeCardRefresh {
        step: u32,
        refreshes: BTreeMap<Uid, u32>,
    },
    ModRefreshCost(f64),
    CardsCountStack {
        key: String,
        stack_value: f32,
        max_stack: u32,
        step: u32,
        last_stack: u32,
    },
    PointsStack {
        key: String,
        stack_points: u32,
        stack_value: f32,
        max_stack: u32,
        last_stack: u32,
    },
    CardTypeStack {
        card_type: Option<ChessCardType>,
        key: String,
        stack_value: f32,
        max_stack: u32,
        count: u32,
        last_stack: u32,
    },
    ForceCurse,
}

impl EffectKind {
    /// Official `init`s: `None` where official refuses the params or never built the type.
    fn from_row(row: &ChessCardEffectRow) -> Option<(Self, bool)> {
        use ChessCardEffectType as Type;

        let [p1, p2, p3] = [row.effect_param1, row.effect_param2, row.effect_param3];
        let key = row.effect_str_param.clone();
        let count = |param: i32| u32::try_from(param).ok();
        let card_type = |param: i32| (param >= 0).then(|| ChessCardType::from_code(param));
        let kind = match row.effect_type {
            Type::None | Type::SetHomeHp => return None,
            Type::Unbuilt => {
                warn!("chess card effect {row:?} is not implemented");
                return None;
            }
            Type::SetSgv => {
                let targets = row.target_type == ChessCardTarget::Gadgets;
                let gadgets = targets.then(|| row.target_param_list.iter().copied().collect());
                Self::SetSgv {
                    key,
                    value: p1 as f32,
                    gadgets: gadgets.unwrap_or_default(),
                }
            }
            Type::ModKillPoints => Self::ModKillPoints {
                factor: p1.into(),
                delta: p2.into(),
            },
            Type::GrantPoints => return Some((Self::GrantPoints(positive(p1)?), true)),
            Type::KillGears => return Some((Self::KillGears(positive(p1)?), true)),
            Type::RandomRemove => {
                let remove = Self::RandomRemove {
                    card_type: card_type(p1)?,
                    count: positive(p2)?,
                };
                return Some((remove, true));
            }
            Type::PointsOnRoundEnd => Self::PointsOnRoundEnd(positive(p1)?.into()),
            Type::SgvPickCardLte => Self::PickCardLte {
                key,
                value: p1 as f32,
                max_cards: count(p2)?,
                last_stack: 0,
            },
            Type::ModCardCost => Self::ModCardCost {
                factor: p1.into(),
                card_type: card_type(p2)?,
            },
            Type::CardsTypeCountNoCost => Self::TypeCountNoCost {
                card_type: card_type(p1)?,
                goal: count(p2)?,
                quality: (p3 >= 0).then(|| ChessCardQuality::from_code(p3))?,
                progress: 0,
            },
            Type::ModCandidateCards => Self::ModCandidateCards(p1),
            Type::ModQualityProb => Self::ModQualityProb {
                perfect: count(p1)?.into(),
                good: count(p2)?.into(),
            },
            Type::FreeCardRefresh => Self::FreeCardRefresh {
                step: positive(p1)?,
                refreshes: BTreeMap::new(),
            },
            Type::ModRefreshCost => Self::ModRefreshCost(p1.into()),
            Type::CardsCountStackSgv => Self::CardsCountStack {
                key,
                stack_value: p1 as f32,
                max_stack: count(p2)?,
                step: positive(p3)?,
                last_stack: 0,
            },
            Type::PointsStackSgv => Self::PointsStack {
                key,
                stack_points: positive(p1)?,
                stack_value: p2 as f32,
                max_stack: positive(p3)?,
                last_stack: 0,
            },
            Type::CardTypeStackSgv => Self::CardTypeStack {
                card_type: card_type(p1)?,
                key,
                stack_value: p2 as f32,
                max_stack: positive(p3)?,
                count: 0,
                last_stack: 0,
            },
            Type::CardTypeForceCurse => {
                count(p1)?;
                Self::ForceCurse
            }
        };
        Some((kind, false))
    }
}

fn positive(param: i32) -> Option<u32> {
    u32::try_from(param).ok().filter(|value| *value > 0)
}

impl CardEffect {
    /// Official `CardEffectBase::isActive`.
    fn is_active(&self, round: u32) -> bool {
        !self.expired
            && !self.instant
            && self.begin_round <= round
            && (self.end_round == 0 || self.end_round >= round)
    }
}

impl PickedCard {
    /// Official `CardInfo::isActive`: its main effect's.
    fn is_active(&self, round: u32) -> bool {
        self.effects
            .get(&MAIN_EFFECT)
            .is_some_and(|effect| effect.is_active(round))
    }
}

/// Where an effect sits: its card's pick index and its own index on the card.
type EffectAt = (u32, u32);

fn effect_mut(chess: &mut ChessPlay, (pick, index): EffectAt) -> Option<&mut CardEffect> {
    chess.cards.picked.get_mut(&pick)?.effects.get_mut(&index)
}

/// The started effects, in pick then effect order, that `select` keeps.
fn started(chess: &ChessPlay, select: impl Fn(&EffectKind) -> bool) -> Vec<EffectAt> {
    let mut found = Vec::new();
    for (pick, card) in &chess.cards.picked {
        for (index, effect) in &card.effects {
            if effect.started && select(&effect.kind) {
                found.push((*pick, *index));
            }
        }
    }
    found
}

fn started_kinds(chess: &ChessPlay) -> impl Iterator<Item = &EffectKind> {
    let effects = chess
        .cards
        .picked
        .values()
        .flat_map(|card| card.effects.values());
    effects
        .filter(|effect| effect.started)
        .map(|effect| &effect.kind)
}

/// Official `takeCardEffect`; `false` for a card with no row.
pub(super) fn take_card(
    chess: &mut ChessPlay,
    uid: Uid,
    card_id: u32,
    pick_index: u32,
    env: &mut CardEnv,
) -> bool {
    let Some(row) = env.tables.cards.get(card_id) else {
        warn!("chess card {card_id} has no row");
        return false;
    };
    let round = chess.round;
    let rows = std::iter::once(&row.effect).chain(&row.extra_effect_list);
    let mut effects = BTreeMap::new();
    for (index, effect_row) in (MAIN_EFFECT..).zip(rows) {
        let Some((kind, instant)) = EffectKind::from_row(effect_row) else {
            continue;
        };
        let begin_round = effect_row.begin_round + round;
        let end_round = match effect_row.active_rounds {
            0 => 0,
            active => begin_round + active - 1,
        };
        let effect = CardEffect {
            kind,
            begin_round,
            end_round,
            started: false,
            expired: false,
            instant,
        };
        effects.insert(index, effect);
    }

    let indices: Vec<u32> = effects.keys().copied().collect();
    let card = PickedCard {
        card_id,
        uid,
        quality: row.card_quality_type,
        card_type: row.card_type,
        is_show_on_pick: row.is_show_on_pick,
        pick_round: round,
        stack: 0,
        effects,
    };
    chess.cards.picked.insert(pick_index, card);

    for index in indices {
        on_add(chess, (pick_index, index), env);
        let due = effect_mut(chess, (pick_index, index))
            .is_some_and(|effect| effect.begin_round <= round);
        if due {
            start(chess, (pick_index, index), env);
        }
    }
    env.out.taken.push((uid, pick_index, card_id));
    true
}

/// Official `onAdd`: only the instant effects act on being added.
fn on_add(chess: &mut ChessPlay, at: EffectAt, env: &mut CardEnv) {
    let Some(kind) = effect_mut(chess, at).map(|effect| effect.kind.clone()) else {
        return;
    };

    match kind {
        EffectKind::GrantPoints(points) => {
            let gain = i32::try_from(points).unwrap_or(i32::MAX);
            add_all_points(chess, gain, env);
        }
        EffectKind::KillGears(count) => {
            env.out.kill_gears = env.out.kill_gears.saturating_add(count);
        }
        EffectKind::RandomRemove { card_type, count } => {
            random_remove(chess, at.0, card_type, count, env);
        }
        _ => {}
    }
}

/// Official `addAllBuildingPoints`.
fn add_all_points(chess: &mut ChessPlay, gain: i32, env: &mut CardEnv) {
    let uids: Vec<Uid> = chess.players.keys().copied().collect();
    for uid in uids {
        if let Err(code) = add_points(chess, uid, gain, env) {
            warn!("chess card points for {uid} refused: {code:?}");
        }
    }
}

/// Official `EffectRandomRemove::onAdd`: never itself or a perfect card.
fn random_remove(
    chess: &mut ChessPlay,
    own_pick: u32,
    card_type: Option<ChessCardType>,
    count: u32,
    env: &mut CardEnv,
) {
    let mut candidates: Vec<u32> = chess
        .cards
        .picked
        .iter()
        .filter(|(pick, card)| {
            **pick != own_pick
                && card.quality != ChessCardQuality::Perfect
                && Some(card.card_type) == card_type
        })
        .map(|(pick, _)| *pick)
        .collect();

    for _ in 0..count {
        if candidates.is_empty() {
            break;
        }
        let len = u32::try_from(candidates.len()).unwrap_or(u32::MAX);
        let pick = candidates.swap_remove(env.rng.below(len) as usize);
        remove_card(chess, pick, env);
    }
}

/// Official `CardEffectBase::start`.
fn start(chess: &mut ChessPlay, at: EffectAt, env: &mut CardEnv) {
    if let Some(effect) = effect_mut(chess, at) {
        effect.started = true;
    }
    toggle(chess, at, 1.0, env);
}

/// Official `CardEffectBase::stop`, which disables even an effect never started.
fn stop(chess: &mut ChessPlay, at: EffectAt, env: &mut CardEnv) {
    if let Some(effect) = effect_mut(chess, at) {
        effect.started = false;
        effect.expired = true;
    }
    toggle(chess, at, -1.0, env);
}

/// Official `enable` for `sign` 1, `disable` for -1.
fn toggle(chess: &mut ChessPlay, at: EffectAt, sign: f64, env: &mut CardEnv) {
    let Some(kind) = effect_mut(chess, at).map(|effect| effect.kind.clone()) else {
        return;
    };
    let cards = &mut chess.cards;

    match kind {
        EffectKind::SetSgv {
            key,
            value,
            gadgets,
        } => add_sgv(chess, &gadgets, &key, value * sign as f32),
        EffectKind::ModKillPoints { factor, delta } => {
            cards.kill_points_factor += factor * sign;
            cards.kill_points_delta += delta * sign;
        }
        EffectKind::PointsOnRoundEnd(points) => cards.round_end_points += points * sign,
        EffectKind::PickCardLte { .. }
        | EffectKind::CardsCountStack { .. }
        | EffectKind::PointsStack { .. }
        | EffectKind::CardTypeStack { .. } => refresh_stack(chess, at, env),
        EffectKind::ModCandidateCards(_) | EffectKind::ModRefreshCost(_) => {
            env.out.all_player_infos = true;
        }
        _ => {}
    }
}

/// An empty gadget set is every tower, kept under gadget 0.
fn add_sgv(chess: &mut ChessPlay, gadgets: &BTreeSet<u32>, key: &str, delta: f32) {
    let every_tower = BTreeSet::from([0]);
    let gadgets = if gadgets.is_empty() {
        &every_tower
    } else {
        gadgets
    };

    for gadget in gadgets {
        let values = chess.cards.server_global_values.entry(*gadget).or_default();
        *values.entry(key.to_owned()).or_default() += delta;
    }
}

/// Official `countUniqueActiveCardsById`: a challenge card only in its pick round.
fn unique_active_cards(chess: &ChessPlay) -> u32 {
    let mut ids = BTreeSet::new();
    for card in chess.cards.picked.values() {
        if !shown(chess, card) || UNCOUNTED_TYPES.contains(&card.card_type) {
            continue;
        }
        ids.insert(card.card_id);
    }
    u32::try_from(ids.len()).unwrap_or(u32::MAX)
}

/// The filter official's selected list and unique count share.
fn shown(chess: &ChessPlay, card: &PickedCard) -> bool {
    if card.card_type == ChessCardType::Challenge {
        return card.pick_round == chess.round;
    }
    card.is_active(chess.round) && card.is_show_on_pick
}

fn total_points(chess: &ChessPlay) -> u32 {
    let points = chess.players.values().map(|player| player.building_points);
    points.fold(0, u32::saturating_add)
}

/// The `refreshStack`s: a changed stack moves its value on every tower by the difference.
fn refresh_stack(chess: &mut ChessPlay, at: EffectAt, env: &mut CardEnv) {
    let unique = unique_active_cards(chess);
    let points = total_points(chess);
    let Some(effect) = effect_mut(chess, at) else {
        return;
    };
    let expired = effect.expired;
    let (key, value, stack, last) = match &mut effect.kind {
        EffectKind::PickCardLte {
            key,
            value,
            max_cards,
            last_stack,
        } => {
            let stack = u32::from(!expired && unique <= *max_cards);
            (key.clone(), *value, stack, last_stack)
        }
        EffectKind::CardsCountStack {
            key,
            stack_value,
            max_stack,
            step,
            last_stack,
        } => {
            let unique = if expired { 0 } else { unique };
            let stack = (*max_stack).min(unique / *step);
            (key.clone(), *stack_value, stack, last_stack)
        }
        EffectKind::PointsStack {
            key,
            stack_points,
            stack_value,
            max_stack,
            last_stack,
        } => {
            let points = if expired { 0 } else { points };
            let stack = (*max_stack).min(points / *stack_points);
            (key.clone(), *stack_value, stack, last_stack)
        }
        EffectKind::CardTypeStack {
            key,
            stack_value,
            max_stack,
            count,
            last_stack,
            ..
        } => {
            let count = if expired { 0 } else { *count };
            (
                key.clone(),
                *stack_value,
                (*max_stack).min(count),
                last_stack,
            )
        }
        _ => return,
    };
    if stack == *last {
        return;
    }
    let delta = (i64::from(stack) - i64::from(*last)) as f32 * value;
    *last = stack;

    add_sgv(chess, &BTreeSet::new(), &key, delta);
    if at.1 == MAIN_EFFECT
        && let Some(card) = chess.cards.picked.get_mut(&at.0)
    {
        card.stack = stack;
    }
    env.out.selected_cards = true;
}

fn is_pick_count_stack(kind: &EffectKind) -> bool {
    matches!(
        kind,
        EffectKind::PickCardLte { .. } | EffectKind::CardsCountStack { .. }
    )
}

/// Official `onSelectCard`, after `take_card` for a uid in the play.
pub(super) fn on_select(chess: &mut ChessPlay, row: &ChessCardRow, env: &mut CardEnv) {
    for at in started(chess, is_pick_count_stack) {
        refresh_stack(chess, at, env);
    }
    for at in started(chess, |kind| {
        matches!(kind, EffectKind::TypeCountNoCost { .. })
    }) {
        let Some(effect) = effect_mut(chess, at) else {
            continue;
        };
        let EffectKind::TypeCountNoCost {
            card_type,
            progress,
            ..
        } = &mut effect.kind
        else {
            continue;
        };
        if *card_type != Some(row.card_type) {
            continue;
        }
        *progress += 1;
        if at.1 == MAIN_EFFECT
            && let Some(card) = chess.cards.picked.get_mut(&at.0)
        {
            card.stack += 1;
        }
    }
    for at in started(chess, |kind| {
        matches!(kind, EffectKind::CardTypeStack { .. })
    }) {
        let Some(effect) = effect_mut(chess, at) else {
            continue;
        };
        let EffectKind::CardTypeStack {
            card_type, count, ..
        } = &mut effect.kind
        else {
            continue;
        };
        if *card_type == Some(row.card_type) {
            *count += 1;
            refresh_stack(chess, at, env);
        }
    }
}

/// Official `removeCard`.
pub(super) fn remove_card(chess: &mut ChessPlay, pick_index: u32, env: &mut CardEnv) {
    let Some(card) = chess.cards.picked.get(&pick_index) else {
        return;
    };
    let indices: Vec<u32> = card.effects.keys().copied().collect();

    for index in indices {
        stop(chess, (pick_index, index), env);
    }
    chess.cards.picked.remove(&pick_index);
    for at in started(chess, is_pick_count_stack) {
        refresh_stack(chess, at, env);
    }
}

/// Official `onNewRound`, once `chess.round` rose.
pub(super) fn on_new_round(chess: &mut ChessPlay, env: &mut CardEnv) {
    if chess.cards.round_end_points > 0.0 {
        add_all_points(chess, chess.cards.round_end_points as i32, env);
    }
    let round = chess.round;
    let picks: Vec<u32> = chess.cards.picked.keys().copied().collect();

    for pick in picks {
        let effects = chess
            .cards
            .picked
            .get(&pick)
            .map(|card| card.effects.clone());
        let effects = effects.unwrap_or_default();
        for (index, effect) in &effects {
            let ends = effect.end_round != 0 && effect.end_round < round;
            if effect.begin_round <= round && !effect.expired && ends {
                stop(chess, (pick, *index), env);
            }
        }
        for (index, effect) in &effects {
            if effect.begin_round == round {
                start(chess, (pick, *index), env);
            }
        }
    }
    for at in started(chess, is_pick_count_stack) {
        refresh_stack(chess, at, env);
    }
}

/// Official `onBuildingPointsChange`.
pub(super) fn on_points_change(chess: &mut ChessPlay, env: &mut CardEnv) {
    for at in started(chess, |kind| matches!(kind, EffectKind::PointsStack { .. })) {
        refresh_stack(chess, at, env);
    }
}

/// A cost scaled by the summed ten-thousandth factors, floored at 0 and capped at `u32::MAX`.
fn scaled(value: u32, factor: f64) -> u32 {
    let scaled = f64::from(value) + f64::from(value) * FACTOR_SCALE * factor;
    scaled.max(0.0).min(f64::from(u32::MAX)) as u32
}

/// Official `modifyKillPointsByCards`.
pub(super) fn kill_points(chess: &ChessPlay, kill_score: u32) -> u32 {
    let factored = f64::from(scaled(kill_score, chess.cards.kill_points_factor));
    let points = (factored + chess.cards.kill_points_delta).max(0.0);
    points.min(f64::from(u32::MAX)) as u32
}

/// Official `getCardCost`.
pub(super) fn card_cost(chess: &ChessPlay, row: &ChessCardRow) -> u32 {
    let free = started_kinds(chess).any(|kind| match kind {
        EffectKind::TypeCountNoCost {
            goal,
            quality,
            progress,
            ..
        } => progress >= goal && *quality == Some(row.card_quality_type),
        _ => false,
    });
    if free {
        return 0;
    }

    let factor: f64 = started_kinds(chess)
        .map(|kind| match kind {
            EffectKind::ModCardCost { factor, card_type } if *card_type == Some(row.card_type) => {
                *factor
            }
            _ => 0.0,
        })
        .sum();
    scaled(row.cost_points, factor)
}

/// Official `procRefreshCost`.
pub(super) fn refresh_cost(chess: &ChessPlay, cost: u32) -> u32 {
    let factor: f64 = started_kinds(chess)
        .map(|kind| match kind {
            EffectKind::ModRefreshCost(factor) => *factor,
            _ => 0.0,
        })
        .sum();
    scaled(cost, factor)
}

/// Official `modifyCandidateCardsNumByEffect`.
pub(super) fn candidate_count(chess: &ChessPlay, count: u32) -> u32 {
    let delta: i64 = started_kinds(chess)
        .map(|kind| match kind {
            EffectKind::ModCandidateCards(delta) => i64::from(*delta),
            _ => 0,
        })
        .sum();
    let count = (i64::from(count) + delta).max(1);
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Official `modifyQualityWeightMapByEffect`: normal takes what good and perfect leave of 100.
pub(super) fn quality_weights(
    chess: &ChessPlay,
    base: &BTreeMap<ChessCardQuality, u32>,
) -> BTreeMap<ChessCardQuality, u32> {
    let weight = |quality| base.get(&quality).copied().map_or(0, i64::from);
    let (mut perfect, mut good) = (
        weight(ChessCardQuality::Perfect),
        weight(ChessCardQuality::Good),
    );
    for kind in started_kinds(chess) {
        if let EffectKind::ModQualityProb {
            perfect: more_perfect,
            good: more_good,
        } = kind
        {
            perfect += more_perfect;
            good += more_good;
        }
    }

    let perfect = perfect.clamp(0, QUALITY_TOTAL);
    let good = good.clamp(0, QUALITY_TOTAL - perfect);
    let normal = QUALITY_TOTAL - perfect - good;
    let weight = |value: i64| u32::try_from(value).unwrap_or(0);
    BTreeMap::from([
        (ChessCardQuality::Normal, weight(normal)),
        (ChessCardQuality::Good, weight(good)),
        (ChessCardQuality::Perfect, weight(perfect)),
    ])
}

/// Official `isTriggerFreeCardOnRefresh`: every such effect counts the refresh.
pub(super) fn free_on_refresh(chess: &mut ChessPlay, uid: Uid) -> bool {
    if !chess.players.contains_key(&uid) {
        return false;
    }
    let mut free = false;

    for card in chess.cards.picked.values_mut() {
        for effect in card.effects.values_mut().filter(|effect| effect.started) {
            if let EffectKind::FreeCardRefresh { step, refreshes } = &mut effect.kind {
                let count = refreshes.entry(uid).or_default();
                *count += 1;
                free |= *count % *step == 0;
            }
        }
    }
    free
}

/// Official `isAllCardsCursed`.
pub(super) fn all_cursed(chess: &ChessPlay) -> bool {
    started_kinds(chess).any(|kind| matches!(kind, EffectKind::ForceCurse))
}

/// Official `fillActiveCardInfoList`.
pub(super) fn selected_card_infos(chess: &ChessPlay) -> Vec<ChessCardInfo> {
    chess
        .cards
        .picked
        .values()
        .filter(|card| shown(chess, card))
        .map(|card| ChessCardInfo {
            card_id: card.card_id,
            effect_stack: card.stack,
            ..ChessCardInfo::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::WorldRng;
    use open_shen_resources::ChessTables;
    use open_shen_resources::Table as ResourceTable;

    use super::*;
    use crate::multistage::chess::{ChessPlayer, Outbox};
    use crate::multistage::chess_card::CardConfig;

    const PICKER: Uid = Uid(1);
    const MATE: Uid = Uid(2);
    const START: u32 = 5000;

    const WATER: u32 = 10;
    const FIRE: u32 = 11;
    const COUNT_STACK: u32 = 20;
    const FEW_CARDS: u32 = 21;
    const POINTS_STACK: u32 = 22;
    const CURSE_STACK: u32 = 23;
    const CURSE: u32 = 30;
    const CHALLENGE: u32 = 40;
    const FORTUNE: u32 = 41;
    const FREE_REFRESH: u32 = 42;
    const CHALLENGE_FREES_PERFECT: u32 = 43;
    const FORCE_CURSE: u32 = 44;
    const GRANT_AND_REMOVE: u32 = 45;
    const CHEAP_STRENGTHEN: u32 = 46;
    const ROUND_END: u32 = 47;
    const GUARDED: u32 = 48;
    const KILL_GEARS: u32 = 49;

    fn effect(effect_type: ChessCardEffectType, params: [i32; 3]) -> ChessCardEffectRow {
        ChessCardEffectRow {
            effect_type,
            effect_param1: params[0],
            effect_param2: params[1],
            effect_param3: params[2],
            ..ChessCardEffectRow::default()
        }
    }

    fn keyed(row: ChessCardEffectRow, key: &str) -> ChessCardEffectRow {
        ChessCardEffectRow {
            effect_str_param: key.to_owned(),
            ..row
        }
    }

    fn card(id: u32, card_type: ChessCardType, quality: ChessCardQuality) -> ChessCardRow {
        ChessCardRow {
            id,
            card_type,
            card_quality_type: quality,
            cost_points: 300,
            is_show_on_pick: true,
            ..ChessCardRow::default()
        }
    }

    fn with(row: ChessCardRow, effect: ChessCardEffectRow) -> ChessCardRow {
        ChessCardRow { effect, ..row }
    }

    fn cards() -> Vec<ChessCardRow> {
        use ChessCardEffectType as E;
        use ChessCardQuality::{Good, Normal, Perfect};
        use ChessCardType::{Challenge, Curse, Mechanism, Strengthen};

        let to_all = |row| keyed(row, "SGV_A");
        let mut challenge = effect(E::ModKillPoints, [1000, 0, 0]);
        challenge.begin_round = 1;
        challenge.active_rounds = 1;
        let mut fortune = with(
            card(FORTUNE, Mechanism, Good),
            effect(E::ModQualityProb, [4, 12, 0]),
        );
        fortune.extra_effect_list = vec![
            ChessCardEffectRow::default(),
            effect(E::ModCandidateCards, [-2, 0, 0]),
        ];
        let mut grant = card(GRANT_AND_REMOVE, Mechanism, Normal);
        grant.effect = effect(E::GrantPoints, [400, 0, 0]);
        grant.extra_effect_list = vec![effect(E::RandomRemove, [3, 1, 0])];
        let mut guarded = with(
            card(GUARDED, Strengthen, Perfect),
            to_all(effect(E::SetSgv, [1, 0, 0])),
        );
        guarded.effect.effect_str_param = "SGV_G".to_owned();
        vec![
            with(
                card(WATER, Strengthen, Normal),
                to_all(effect(E::SetSgv, [1, 0, 0])),
            ),
            with(
                card(FIRE, Strengthen, Normal),
                to_all(effect(E::SetSgv, [2, 0, 0])),
            ),
            with(
                card(COUNT_STACK, Mechanism, Good),
                keyed(effect(E::CardsCountStackSgv, [1, 5, 2]), "SGV_B"),
            ),
            with(
                card(FEW_CARDS, Mechanism, Perfect),
                keyed(effect(E::SgvPickCardLte, [1, 2, 0]), "SGV_C"),
            ),
            with(
                card(POINTS_STACK, Mechanism, Perfect),
                keyed(effect(E::PointsStackSgv, [1000, 1, 99]), "SGV_D"),
            ),
            with(
                card(CURSE_STACK, Mechanism, Good),
                keyed(effect(E::CardTypeStackSgv, [0, 1, 99]), "SGV_E"),
            ),
            ChessCardRow {
                is_show_on_pick: false,
                ..card(CURSE, Curse, Normal)
            },
            with(card(CHALLENGE, Challenge, Normal), challenge),
            fortune,
            with(
                card(FREE_REFRESH, Mechanism, Perfect),
                effect(E::FreeCardRefresh, [3, 0, 0]),
            ),
            with(
                card(CHALLENGE_FREES_PERFECT, Mechanism, Perfect),
                effect(E::CardsTypeCountNoCost, [2, 1, 2]),
            ),
            with(
                card(FORCE_CURSE, Mechanism, Perfect),
                effect(E::CardTypeForceCurse, [3, 0, 0]),
            ),
            grant,
            with(
                card(CHEAP_STRENGTHEN, Mechanism, Good),
                effect(E::ModCardCost, [-5000, 3, 0]),
            ),
            with(
                card(ROUND_END, Mechanism, Good),
                effect(E::PointsOnRoundEnd, [500, 0, 0]),
            ),
            guarded,
            with(
                card(KILL_GEARS, Mechanism, Normal),
                effect(E::KillGears, [2, 0, 0]),
            ),
        ]
    }

    struct Bench {
        chess: ChessPlay,
        tables: ChessTables,
        config: CardConfig,
        rng: WorldRng,
        present: BTreeSet<Uid>,
    }

    impl Bench {
        fn new() -> Self {
            let player = ChessPlayer {
                building_points: START,
                ..ChessPlayer::default()
            };
            let chess = ChessPlay {
                players: BTreeMap::from([(PICKER, player.clone()), (MATE, player)]),
                ..ChessPlay::default()
            };
            let tables = ChessTables {
                cards: ResourceTable::from_rows("cards", cards()).unwrap(),
                ..ChessTables::default()
            };
            Self {
                chess,
                tables,
                config: CardConfig::default(),
                rng: WorldRng::from_seed(7),
                present: BTreeSet::from([PICKER, MATE]),
            }
        }

        fn run<R>(&mut self, step: impl FnOnce(&mut ChessPlay, &mut CardEnv) -> R) -> R {
            let mut env = CardEnv {
                tables: &self.tables,
                config: &self.config,
                rng: &mut self.rng,
                present: &self.present,
                mp_factor: 1.0,
                out: Outbox::default(),
            };
            step(&mut self.chess, &mut env)
        }

        /// `pickCard`'s order: the card takes effect, then the pick is counted.
        fn take(&mut self, card_id: u32) -> u32 {
            self.chess.cards.last_pick_index += 1;
            let pick_index = self.chess.cards.last_pick_index;
            let row = self.tables.cards.get(card_id).unwrap().clone();
            self.run(|chess, env| {
                assert!(take_card(chess, PICKER, card_id, pick_index, env));
                on_select(chess, &row, env);
            });
            pick_index
        }

        fn round(&mut self, round: u32) {
            self.run(|chess, env| {
                chess.round = round;
                on_new_round(chess, env);
            });
        }

        fn sgv(&self, gadget: u32, key: &str) -> f32 {
            let values = self.chess.cards.server_global_values.get(&gadget);
            values
                .and_then(|values| values.get(key))
                .copied()
                .unwrap_or(0.0)
        }

        fn points(&self, uid: Uid) -> u32 {
            self.chess.players[&uid].building_points
        }

        fn row(&self, card_id: u32) -> ChessCardRow {
            self.tables.cards.get(card_id).unwrap().clone()
        }
    }

    #[test]
    fn a_kill_gears_card_asks_for_its_count_of_towers_on_its_pick() {
        let mut bench = Bench::new();

        let kills = bench.run(|chess, env| {
            assert!(take_card(chess, PICKER, KILL_GEARS, 1, env));
            env.out.kill_gears
        });

        assert_eq!(kills, 2);
    }

    #[test]
    fn a_set_sgv_card_adds_to_its_towers_and_a_removal_takes_it_back() {
        let mut bench = Bench::new();

        let water = bench.take(WATER);
        bench.take(FIRE);
        let both = bench.sgv(0, "SGV_A");
        bench.run(|chess, env| remove_card(chess, water, env));

        assert_eq!(both, 3.0);
        assert_eq!(bench.sgv(0, "SGV_A"), 2.0);
        assert!(!bench.chess.cards.picked.contains_key(&water));
    }

    #[test]
    fn the_pick_count_stacks_count_unique_shown_cards_but_curses_and_challenges() {
        let mut bench = Bench::new();

        bench.take(COUNT_STACK);
        bench.take(FEW_CARDS);
        let two = (bench.sgv(0, "SGV_B"), bench.sgv(0, "SGV_C"));
        bench.take(CURSE);
        bench.take(CHALLENGE);
        bench.take(WATER);
        bench.take(WATER);
        let three = (bench.sgv(0, "SGV_B"), bench.sgv(0, "SGV_C"));
        bench.take(FIRE);

        assert_eq!(two, (1.0, 1.0));
        assert_eq!(three, (1.0, 0.0));
        assert_eq!(bench.sgv(0, "SGV_B"), 2.0);
        let stack = |pick: u32| bench.chess.cards.picked[&pick].stack;
        assert_eq!((stack(1), stack(2)), (2, 0));
    }

    #[test]
    fn the_points_stack_follows_every_players_points() {
        let mut bench = Bench::new();

        bench.take(POINTS_STACK);
        let held = bench.sgv(0, "SGV_D");
        bench
            .run(|chess, env| add_points(chess, MATE, -4500, env))
            .unwrap();

        assert_eq!(held, 10.0);
        assert_eq!(bench.sgv(0, "SGV_D"), 5.0);
    }

    #[test]
    fn the_type_stack_counts_each_pick_of_its_type_after_it() {
        let mut bench = Bench::new();
        bench.take(CURSE);

        bench.take(CURSE_STACK);
        bench.take(CURSE);
        bench.take(WATER);
        bench.take(CURSE);

        assert_eq!(bench.sgv(0, "SGV_E"), 2.0);
    }

    #[test]
    fn a_challenge_starts_next_round_shows_in_its_pick_round_and_expires_after_one() {
        let mut bench = Bench::new();
        bench.take(ROUND_END);

        bench.take(CHALLENGE);
        let picked = (
            kill_points(&bench.chess, 100),
            selected_card_infos(&bench.chess).len(),
        );
        bench.round(1);
        let started = (
            kill_points(&bench.chess, 100),
            selected_card_infos(&bench.chess).len(),
        );
        bench.round(2);

        assert_eq!(picked, (100, 2));
        assert_eq!(started, (110, 1));
        assert_eq!(kill_points(&bench.chess, 100), 100);
        assert_eq!(bench.points(PICKER), START + 1000);
        assert_eq!(bench.points(MATE), START + 1000);
    }

    #[test]
    fn the_offer_and_cost_modifiers_read_the_started_effects() {
        let mut bench = Bench::new();
        let fortunes = BTreeMap::from([
            (ChessCardQuality::Normal, 88),
            (ChessCardQuality::Good, 10),
            (ChessCardQuality::Perfect, 2),
        ]);
        let water = bench.row(WATER);
        let free = bench.row(FREE_REFRESH);
        let before = (
            candidate_count(&bench.chess, 3),
            card_cost(&bench.chess, &water),
        );

        bench.take(FORTUNE);
        bench.take(CHEAP_STRENGTHEN);
        bench.take(FREE_REFRESH);
        let refreshes: Vec<bool> = (0..6)
            .map(|_| free_on_refresh(&mut bench.chess, PICKER))
            .collect();
        let costly = card_cost(&bench.chess, &free);
        bench.take(CHALLENGE_FREES_PERFECT);
        bench.take(CHALLENGE);

        assert_eq!(before, (3, 300));
        let weights = quality_weights(&bench.chess, &fortunes);
        let expected = [72, 22, 6].map(Some);
        let read = ChessCardQuality::ALL.map(|quality| weights.get(&quality).copied());
        assert_eq!(read, expected);
        assert_eq!(candidate_count(&bench.chess, 3), 1);
        assert_eq!(card_cost(&bench.chess, &water), 150);
        assert_eq!(refreshes, [false, false, true, false, false, true]);
        assert_eq!((costly, card_cost(&bench.chess, &free)), (300, 0));
        assert!(!all_cursed(&bench.chess));
        bench.take(FORCE_CURSE);
        assert!(all_cursed(&bench.chess));
    }

    #[test]
    fn grant_points_reach_every_player_and_random_remove_spares_itself_and_perfect_cards() {
        let mut bench = Bench::new();
        let water = bench.take(WATER);
        let guarded = bench.take(GUARDED);

        let grant = bench.take(GRANT_AND_REMOVE);

        assert_eq!(
            (bench.points(PICKER), bench.points(MATE)),
            (START + 400, START + 400)
        );
        let picked = &bench.chess.cards.picked;
        assert!(!picked.contains_key(&water));
        assert!(picked.contains_key(&guarded) && picked.contains_key(&grant));
        assert_eq!((bench.sgv(0, "SGV_A"), bench.sgv(0, "SGV_G")), (0.0, 1.0));
    }

    #[test]
    fn a_param_official_refuses_makes_no_effect() {
        let refused = [
            effect(ChessCardEffectType::GrantPoints, [0, 0, 0]),
            effect(ChessCardEffectType::RandomRemove, [3, 0, 0]),
            effect(ChessCardEffectType::CardsCountStackSgv, [1, 5, 0]),
            effect(ChessCardEffectType::SetHomeHp, [5, 0, 0]),
            effect(ChessCardEffectType::Unbuilt, [1, 0, 0]),
            ChessCardEffectRow::default(),
        ];

        for row in refused {
            assert!(EffectKind::from_row(&row).is_none(), "{row:?}");
        }
        let grant = EffectKind::from_row(&effect(ChessCardEffectType::GrantPoints, [400, 0, 0]));
        assert_eq!(grant, Some((EffectKind::GrantPoints(400), true)));
    }
}
