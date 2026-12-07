//! The chess play's card pools, offers, picks and refreshes.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::WorldRng;
use open_shen_proto::game::{ChessNormalCardInfo, ChessPickCardNotify, ChessPlayerInfo};
use open_shen_resources::{ChessCardQuality, ChessTables, ConstValues};
use open_shen_types::{Retcode, Uid};
use tracing::warn;

use super::chess::{CardEnv, ChessPlay, add_points};
use super::chess_effect::{self, PickedCard};
use crate::error::PlayError;

const CARD_CONFIG_CONST: &str = "CONST_VALUE_CHESS_CARD_CONFIG";

/// Const 425: the curse pick discount, the curse chance, then the teach map's offers.
#[derive(Clone, Debug, PartialEq)]
pub struct CardConfig {
    pub curse_discount: f32,
    /// Out of 1.
    pub curse_chance: f32,
    /// Each offer's cards and their curses, 0 for none: `12:0,14:0;12:102` is two offers.
    pub teach_offers: Vec<Vec<(u32, u32)>>,
}

impl Default for CardConfig {
    fn default() -> Self {
        Self {
            curse_discount: 1.0,
            curse_chance: 0.0,
            teach_offers: Vec::new(),
        }
    }
}

impl CardConfig {
    /// The default without the const, so a pack lacking it discounts, curses and teaches nothing.
    pub fn read(values: &ConstValues) -> Self {
        let Some(slots) = values.get(CARD_CONFIG_CONST) else {
            return Self::default();
        };

        let number = |slot: usize| slots.get(slot).and_then(|value| value.parse::<f32>().ok());
        let defaults = Self::default();
        let teach = slots.get(2).map_or("", String::as_str);

        Self {
            curse_discount: number(0).unwrap_or(defaults.curse_discount),
            curse_chance: number(1).unwrap_or(defaults.curse_chance),
            teach_offers: teach_offers(teach),
        }
    }
}

/// A pair that is not two numbers drops its whole offer.
fn teach_offers(text: &str) -> Vec<Vec<(u32, u32)>> {
    let pair = |pair: &str| {
        let (card, curse) = pair.split_once(':')?;
        Some((card.trim().parse().ok()?, curse.trim().parse().ok()?))
    };

    let offer = |offer: &str| offer.split(',').map(pair).collect::<Option<Vec<_>>>();

    text.split(';')
        .filter(|offer| !offer.trim().is_empty())
        .filter_map(|text| {
            let parsed = offer(text);
            if parsed.is_none() {
                warn!("chess teach offer {text:?} is not card:curse pairs");
            }
            parsed
        })
        .collect()
}

/// One card offered to a player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CandidateCard {
    pub card_id: u32,
    pub is_attach_curse: bool,
    pub is_picked: bool,
    /// The teach offer's own curse.
    ///
    /// 0 draws one by weight.
    pub curse_card_id: u32,
    pub is_free: bool,
}

/// One card a player picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectedCard {
    pub card_id: u32,
    pub round: u32,
    pub pick_index: u32,
    pub uid: Uid,
}

/// The card state of the chess play and its tower defense half.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChessCards {
    pub active_pools: BTreeMap<ChessCardQuality, Vec<u32>>,
    pub standby_pools: BTreeMap<ChessCardQuality, Vec<u32>>,
    pub curse_weights: BTreeMap<u32, u32>,
    pub quality_weights: BTreeMap<ChessCardQuality, u32>,
    pub selected: Vec<SelectedCard>,
    pub last_pick_index: u32,
    /// Picked cards by pick index.
    pub picked: BTreeMap<u32, PickedCard>,
    pub kill_points_factor: f64,
    pub kill_points_delta: f64,
    pub round_end_points: f64,
    /// By tower gadget id, 0 for every tower, and a gear built afterwards starts with them.
    pub server_global_values: BTreeMap<u32, BTreeMap<String, f32>>,
}

/// The card pools of the play's level, less the banned tags.
pub(super) fn init_pools(
    tables: &ChessTables,
    level: u32,
    ban_card_tags: &BTreeSet<u32>,
) -> Result<ChessCards, PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    let pools = tables.card_pools(level);
    if pools.is_empty() {
        return refused("the chess level has no card pool");
    }

    let curse_weights = tables.curse_weights(level);
    if curse_weights.is_empty() {
        return refused("the chess level has no curse card");
    }

    let Some(quality_weights) = tables.quality_weights(level) else {
        return refused("the chess level has no card fortunes");
    };

    let mut active_pools: BTreeMap<ChessCardQuality, Vec<u32>> = BTreeMap::new();
    for (quality, cards) in pools {
        for card_id in cards {
            let tag = tables.cards.get(card_id).map_or(0, |row| row.tag.code());
            if !ban_card_tags.contains(&tag) {
                active_pools.entry(quality).or_default().push(card_id);
            }
        }
    }

    Ok(ChessCards {
        active_pools,
        curse_weights,
        quality_weights,
        ..ChessCards::default()
    })
}

/// 0 when the quality has no card left anywhere.
fn fetch(cards: &mut ChessCards, quality: ChessCardQuality, rng: &mut WorldRng) -> u32 {
    let held = |pools: &BTreeMap<ChessCardQuality, Vec<u32>>| {
        pools.get(&quality).is_some_and(|pool| !pool.is_empty())
    };

    let real = if quality == ChessCardQuality::Normal
        || held(&cards.active_pools)
        || held(&cards.standby_pools)
    {
        quality
    } else {
        ChessCardQuality::Normal
    };

    let active = cards.active_pools.entry(real).or_default();
    if active.is_empty() {
        let standby = cards.standby_pools.entry(real).or_default();
        std::mem::swap(active, standby);
        standby.clear();
    }

    if active.is_empty() {
        warn!("chess card pool {real:?} is empty");
        return 0;
    }

    let len = u32::try_from(active.len()).unwrap_or(u32::MAX);
    let at = rng.below(len) as usize;

    active.remove(at)
}

/// Deals the player a new offer of candidate cards.
pub(super) fn refresh_offer(chess: &mut ChessPlay, uid: Uid, manual: bool, env: &mut CardEnv) {
    let Some(player) = chess.players.get_mut(&uid) else {
        return;
    };

    player.candidate_index += 1;
    let (index, level) = (player.candidate_index, player.level);
    return_offer(chess, uid, env.tables);

    let teach_offer = env.config.teach_offers.get(index as usize - 1);
    if let Some(offer) = teach_offer.filter(|_| chess.is_teach) {
        deal_teach_offer(chess, uid, offer, env.tables);
        return;
    }

    let Some(level_row) = env.tables.levels.get(level) else {
        warn!("chess level {level} of {uid} has no row");
        return;
    };

    let count = chess_effect::candidate_count(chess, level_row.card_count);
    let weights = chess_effect::quality_weights(chess, &chess.cards.quality_weights);
    let weights: Vec<(ChessCardQuality, u32)> = weights.into_iter().collect();
    let force_cursed = chess_effect::all_cursed(chess);
    let mut offer = Vec::new();
    let mut costed = Vec::new();
    for _ in 0..count {
        let quality = env.rng.pick_weighted(&weights).copied().unwrap_or_default();
        let card_id = fetch(&mut chess.cards, quality, env.rng);
        let Some(row) = env.tables.cards.get(card_id) else {
            warn!("chess card {card_id} has no row");
            continue;
        };

        if row.cost_points != 0 {
            costed.push(offer.len());
        }

        let cursable = row.is_can_attach_curse && !chess.cards.curse_weights.is_empty();
        let is_attach_curse = force_cursed || cursable && rolls(env.config.curse_chance, env.rng);
        offer.push(CandidateCard {
            card_id,
            is_attach_curse,
            ..CandidateCard::default()
        });
    }

    if manual && chess_effect::free_on_refresh(chess, uid) && !costed.is_empty() {
        let len = u32::try_from(costed.len()).unwrap_or(u32::MAX);
        let freed = costed[env.rng.below(len) as usize];
        offer[freed].is_free = true;
    }

    if let Some(player) = chess.players.get_mut(&uid) {
        player.candidates = offer;
    }
}

/// Rolls a chance out of 1.
fn rolls(chance: f32, rng: &mut WorldRng) -> bool {
    const SCALE: u32 = 1_000_000;
    let numerator = (chance.clamp(0.0, 1.0) * SCALE as f32) as u32;

    rng.chance(numerator, SCALE)
}

/// Each card leaves its active pool.
fn deal_teach_offer(chess: &mut ChessPlay, uid: Uid, offer: &[(u32, u32)], tables: &ChessTables) {
    for (card_id, _) in offer {
        let quality = tables.cards.get(*card_id).map(|row| row.card_quality_type);
        let pool = quality.map(|quality| chess.cards.active_pools.entry(quality).or_default());
        let at = pool
            .as_ref()
            .and_then(|pool| pool.iter().position(|pooled| pooled == card_id));
        match (pool, at) {
            (Some(pool), Some(at)) => {
                pool.remove(at);
            }
            _ => warn!("chess teach card {card_id} is in no active pool"),
        }
    }

    if let Some(player) = chess.players.get_mut(&uid) {
        player.candidates = offer
            .iter()
            .map(|(card_id, curse_card_id)| CandidateCard {
                card_id: *card_id,
                is_attach_curse: *curse_card_id != 0,
                curse_card_id: *curse_card_id,
                ..CandidateCard::default()
            })
            .collect();
    }
}

/// The offer goes back but a picked `isRemoveOnPick` card.
pub(super) fn return_offer(chess: &mut ChessPlay, uid: Uid, tables: &ChessTables) {
    let Some(player) = chess.players.get_mut(&uid) else {
        return;
    };

    let offer = std::mem::take(&mut player.candidates);

    for candidate in offer {
        let Some(row) = tables.cards.get(candidate.card_id) else {
            continue;
        };

        if candidate.is_picked && row.is_remove_on_pick {
            continue;
        }

        let standby = chess.cards.standby_pools.entry(row.card_quality_type);
        standby.or_default().push(candidate.card_id);
    }
}

/// Takes the card's cost, discounted for a curse, from the player's building points.
fn pay_for_card(
    chess: &mut ChessPlay,
    uid: Uid,
    candidate: &CandidateCard,
    card_cost: u32,
    env: &mut CardEnv,
) -> Result<(), Retcode> {
    let paid = if candidate.is_attach_curse {
        (card_cost as f32 * env.config.curse_discount) as i32
    } else {
        i32::try_from(card_cost).unwrap_or(i32::MAX)
    };

    let held = chess
        .players
        .get(&uid)
        .map_or(0, |player| player.building_points);
    if i64::from(held) < i64::from(paid) {
        return Err(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT);
    }

    add_points(chess, uid, -paid, env)?;

    Ok(())
}

/// Picks a card from the player's offer.
pub(super) fn pick(
    chess: &mut ChessPlay,
    uid: Uid,
    card_id: u32,
    card_index: u32,
    env: &mut CardEnv,
) -> Result<(), Retcode> {
    let player = chess.players.get(&uid).ok_or(Retcode::FAIL)?;
    let candidate = *player
        .candidates
        .get(card_index as usize)
        .ok_or(Retcode::FAIL)?;
    if candidate.card_id != card_id {
        return Err(Retcode::FAIL);
    }

    let row = env.tables.cards.get(card_id).ok_or(Retcode::FAIL)?;
    let card_cost = if candidate.is_free {
        0
    } else {
        chess_effect::card_cost(chess, row)
    };

    if !candidate.is_free {
        pay_for_card(chess, uid, &candidate, card_cost, env)?;
    }

    take(chess, uid, card_id, env);
    let picked = chess.players.get_mut(&uid);
    let picked = picked.and_then(|player| player.candidates.get_mut(card_index as usize));
    if let Some(candidate) = picked {
        candidate.is_picked = true;
    }

    let mut notify = ChessPickCardNotify {
        normal_card_info: Some(ChessNormalCardInfo {
            card_id,
            cost_points: card_cost,
            is_attach_curse: candidate.is_attach_curse,
            ..ChessNormalCardInfo::default()
        }),
        ..ChessPickCardNotify::default()
    };

    if candidate.is_attach_curse {
        notify.curse_card_id = attach_curse(chess, uid, candidate.curse_card_id, env);
    }

    env.out.picks.push((uid, notify));
    refresh_offer(chess, uid, false, env);
    env.out.player_infos.insert(uid);
    env.out.selected_cards = true;

    Ok(())
}

/// The curse taken with the card, drawn when the offer names none, and 0 for no curse.
fn attach_curse(chess: &mut ChessPlay, uid: Uid, named: u32, env: &mut CardEnv) -> u32 {
    let curse = match named {
        0 => draw_curse(chess, env.rng),
        curse => curse,
    };
    if curse != 0 {
        take(chess, uid, curse, env);
    }

    curse
}

/// The next pick index: the card is selected, takes effect, then counts as picked.
fn take(chess: &mut ChessPlay, uid: Uid, card_id: u32, env: &mut CardEnv) {
    chess.cards.last_pick_index += 1;
    let pick_index = chess.cards.last_pick_index;
    chess
        .cards
        .selected
        .push(SelectedCard { card_id, round: chess.round, pick_index, uid });

    chess_effect::take_card(chess, uid, card_id, pick_index, env);
    if let Some(row) = env.tables.cards.get(card_id) {
        chess_effect::on_select(chess, row, env);
    }
}

fn draw_curse(chess: &ChessPlay, rng: &mut WorldRng) -> u32 {
    let weights: Vec<(u32, u32)> = chess
        .cards
        .curse_weights
        .iter()
        .map(|(card_id, weight)| (*card_id, *weight))
        .collect();
    rng.pick_weighted(&weights).copied().unwrap_or(0)
}

/// Refreshes the player's offer on request.
pub(super) fn manual_refresh(
    chess: &mut ChessPlay,
    uid: Uid,
    env: &mut CardEnv,
) -> Result<(), Retcode> {
    let player = chess.players.get_mut(&uid).ok_or(Retcode::FAIL)?;

    if player.free_refresh_count < player.free_refresh_limit {
        player.free_refresh_count += 1;
    } else {
        let level = env.tables.levels.get(player.level).ok_or(Retcode::FAIL)?;
        let cost = chess_effect::refresh_cost(chess, level.card_cost);
        let held = chess
            .players
            .get(&uid)
            .map_or(0, |player| player.building_points);
        if held < cost {
            return Err(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT);
        }

        add_points(chess, uid, -i32::try_from(cost).unwrap_or(i32::MAX), env)?;
    }

    refresh_offer(chess, uid, true, env);
    env.out.player_infos.insert(uid);

    Ok(())
}

/// The refresh cost, `u32::MAX` without the player's level row.
pub(super) fn refresh_cost(chess: &ChessPlay, uid: Uid, tables: &ChessTables) -> u32 {
    let level = chess.players.get(&uid).map_or(0, |player| player.level);
    let Some(row) = tables.levels.get(level) else {
        return u32::MAX;
    };

    chess_effect::refresh_cost(chess, row.card_cost)
}

/// The player's card state as the client's message.
pub(super) fn player_info(chess: &ChessPlay, uid: Uid, tables: &ChessTables) -> ChessPlayerInfo {
    let Some(player) = chess.players.get(&uid) else {
        return ChessPlayerInfo::default();
    };

    let candidate_card_info_list = player
        .candidates
        .iter()
        .map(|candidate| {
            let cost = tables
                .cards
                .get(candidate.card_id)
                .map_or(u32::MAX, |row| chess_effect::card_cost(chess, row));
            ChessNormalCardInfo {
                card_id: candidate.card_id,
                cost_points: if candidate.is_free { 0 } else { cost },
                is_attach_curse: candidate.is_attach_curse,
                ..ChessNormalCardInfo::default()
            }
        })
        .collect();

    ChessPlayerInfo {
        uid: uid.0,
        free_refresh_limit: player.free_refresh_limit,
        free_refresh_count: player.free_refresh_count,
        candidate_index: player.candidate_index,
        candidate_card_info_list,
        building_points: player.building_points,
        refresh_cost: refresh_cost(chess, uid, tables),
        ..ChessPlayerInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::WorldRng;
    use open_shen_resources::ConstValueRow;

    use super::*;

    #[test]
    fn the_card_config_reads_the_discount_curse_chance_and_teach_offers() {
        let row = ConstValueRow {
            name: CARD_CONFIG_CONST.to_owned(),
            value: ["0.5", "0.2", "12:0,14:0,15:0;12:102,1:0"]
                .map(str::to_owned)
                .to_vec(),
        };

        let values = ConstValues::from_rows("consts", vec![row]).unwrap();

        let config = CardConfig::read(&values);
        let missing = CardConfig::read(&ConstValues::default());

        assert_eq!((config.curse_discount, config.curse_chance), (0.5, 0.2));
        let offers = vec![vec![(12, 0), (14, 0), (15, 0)], vec![(12, 102), (1, 0)]];
        assert_eq!(config.teach_offers, offers);
        assert_eq!(missing, CardConfig::default());
    }

    #[test]
    fn a_quality_out_of_cards_draws_normal_and_an_empty_pool_takes_the_standby_one() {
        let mut rng = WorldRng::from_seed(3);
        let mut cards = ChessCards {
            active_pools: BTreeMap::from([(ChessCardQuality::Normal, vec![1])]),
            standby_pools: BTreeMap::from([(ChessCardQuality::Normal, vec![2, 2])]),
            ..ChessCards::default()
        };

        let perfect = fetch(&mut cards, ChessCardQuality::Perfect, &mut rng);
        let standby = fetch(&mut cards, ChessCardQuality::Normal, &mut rng);
        fetch(&mut cards, ChessCardQuality::Normal, &mut rng);
        let empty = fetch(&mut cards, ChessCardQuality::Normal, &mut rng);

        assert_eq!((perfect, standby, empty), (1, 2, 0));
        assert!(cards.standby_pools[&ChessCardQuality::Normal].is_empty());
    }
}
