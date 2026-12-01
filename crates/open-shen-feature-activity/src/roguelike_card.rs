//! Official `RoguelikeMiscMgr`'s cards and curses: draws, refreshes, picks and their effects.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, mirror::mirror_of};
use open_shen_player_watcher as watcher;
use open_shen_proto::game::{
    ClearRoguelikeCurseNotify, RogueCellState, RogueEffectRecord, RoguelikeCardGachaNotify,
    RoguelikeEffectDataNotify, RoguelikeResourceBonusPropUpdateNotify, RoguelikeRuneRecord,
    RoguelikeRuneRecordUpdateNotify,
};
use open_shen_resources::{
    CardDepot, RogueCellType, RogueMonsterDifficulty, RoguelikeCardType, RoguelikeEffect,
    RoguelikeEffectType, RoguelikeTables, WatcherTriggerType,
};
use open_shen_types::{Guid, Retcode};
use tracing::debug;

use crate::info::send_coin_info;
use crate::proto::RoguelikeStageBin;
use crate::record::write_detail;
use crate::roguelike::COIN_A;
use crate::roguelike_cell::{
    CellStateEvent, room_of_group, running_level, running_level_mut, state_event,
};
use crate::roguelike_run::{InRoguelikeLevel, SNAPSHOT, roguelike_detail};

const SUCCESS: u32 = RogueCellState::SUCCESS.0 as u32;
const FINISH: u32 = RogueCellState::FINISH.0 as u32;
const OFFER_SIZE: usize = 3;

/// Server global values a card or curse leaves: on the team entity, and on copies by guid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoguelikeValues {
    pub team: Vec<(String, f32)>,
    pub avatars: Vec<(Guid, String, f32)>,
}

/// Official `afterDrawCard`: the room goes to `FINISH`, then hears event 92 with its cell id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardRoomDone {
    pub cell_id: u32,
    pub group_id: u32,
    /// `None` when the room already stands at `FINISH` or its kind may not finish yet.
    pub state: Option<CellStateEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardsDrawn {
    pub cards: Vec<u32>,
    /// A store offer this draw replaced; its room is done.
    pub replaced: Option<CardRoomDone>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardPicked {
    pub room: CardRoomDone,
    pub values: RoguelikeValues,
}

/// The run's effect accumulators, rebuilt from its picked cards and curses.
#[derive(Default)]
struct Totals {
    team: BTreeMap<String, f32>,
    noheal: Vec<(String, f32)>,
    rune_free: u32,
    bonus: f32,
    type_weight: BTreeMap<RoguelikeCardType, u32>,
    room_first_weight: BTreeMap<RoguelikeCardType, u32>,
    refresh_sub: u32,
    curse_sub: u32,
    free_prob: u32,
    is_mist_clear: bool,
}

impl Totals {
    fn of(tables: &RoguelikeTables, stage: &RoguelikeStageBin) -> Self {
        let cards = stage.selected_cards.iter().filter_map(|(&id, &count)| {
            let card = tables.cards.get(id)?;
            Some((&card.effect_config, count))
        });
        let curses = stage.curses.iter().filter_map(|(&id, &count)| {
            let curse = tables.curses.get(id)?;
            Some((&curse.effect_config, count))
        });

        let mut totals = Self::default();
        for (effect, count) in cards.chain(curses) {
            (0..count).for_each(|_| totals.add(effect));
        }
        totals
    }

    /// Official `doRoguelikeEffectAndGetParamVec`'s sums; a percent that would pass 99 is skipped.
    fn add(&mut self, effect: &RoguelikeEffect) {
        let number = effect.number().unwrap_or(0);
        match effect.effect_type {
            RoguelikeEffectType::StaticCombat | RoguelikeEffectType::DynamicCombat => {
                let value = self.team.entry(effect.effect_key.clone()).or_default();
                *value += effect.float().unwrap_or(0.0);
            }
            RoguelikeEffectType::UseRuneProbNotSub => add_below_100(&mut self.rune_free, number),
            RoguelikeEffectType::AddResource => self.bonus += number as f32 / 100.0,
            RoguelikeEffectType::AddCardTypeWeight => add_type(&mut self.type_weight, effect),
            RoguelikeEffectType::AddCardTypeWeightRoomFirst => {
                add_type(&mut self.room_first_weight, effect);
            }
            RoguelikeEffectType::SubRefreshCardCost => add_below_100(&mut self.refresh_sub, number),
            RoguelikeEffectType::SubCurseProb => self.curse_sub += number,
            RoguelikeEffectType::ProbFreeRefreshCard => {
                let numbers = effect.numbers().unwrap_or_default();
                self.free_prob += numbers.first().copied().unwrap_or(0);
            }
            RoguelikeEffectType::ClearMist => self.is_mist_clear = true,
            RoguelikeEffectType::RandomAvatarNoheal => {
                let value = (effect.effect_key.clone(), effect.float().unwrap_or(0.0));
                if !self.noheal.contains(&value) {
                    self.noheal.push(value);
                }
            }
            _ => {}
        }
    }

    /// Official `randRoguelikeCardVec`'s odds, R doubled as official does, clipped to 100 in all.
    fn odds(&self, tables: &RoguelikeTables, depot_id: u32, room_first: bool) -> [u32; 3] {
        let base = tables.card_type_odds(depot_id);
        let base_of = |card_type| base.get(&card_type).copied().unwrap_or(0);
        let bonus = |card_type| {
            let first = room_first.then(|| self.room_first_weight.get(&card_type));
            let first = first.flatten().copied().unwrap_or(0);
            base_of(card_type) + self.type_weight.get(&card_type).copied().unwrap_or(0) + first
        };
        let ssr = bonus(RoguelikeCardType::Ssr);
        let sr = bonus(RoguelikeCardType::Sr);
        let r = base_of(RoguelikeCardType::R) * 2;

        [
            ssr.min(100),
            sr.min(100u32.saturating_sub(ssr)),
            r.min(100u32.saturating_sub(ssr + sr)),
        ]
    }
}

fn add_below_100(total: &mut u32, number: u32) {
    if *total + number <= 99 {
        *total += number;
    }
}

fn add_type(weights: &mut BTreeMap<RoguelikeCardType, u32>, effect: &RoguelikeEffect) {
    if let Some((card_type, weight)) = effect.card_type_weight() {
        *weights.entry(card_type).or_default() += weight;
    }
}

/// What applying one effect left to send once the save is written.
#[derive(Default)]
struct Applied {
    runes_changed: bool,
    bonus_changed: bool,
    cleared: Vec<ClearRoguelikeCurseNotify>,
    marked: Vec<u64>,
}

/// Official `doRoguelikeDungeonCardByLua`: the group's won room draws three cards of its depot.
pub fn draw_cards(world: &mut World, player: Entity, group_id: u32) -> Result<CardsDrawn, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    if world.get::<InRoguelikeLevel>(player).is_none() {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    let row = room_of_group(tables, stage, group_id).ok_or(Retcode::FAIL)?;
    let cell = stage.cells.iter().find(|cell| cell.cell_id == row.cell_id);
    let cell = cell
        .filter(|cell| cell.state == SUCCESS)
        .ok_or(Retcode::FAIL)?;
    let kind = RogueCellType::from_code(cell.cell_type).unwrap_or_default();
    let elite_hard = cell.elite_difficulty == RogueMonsterDifficulty::EliteHard.code();
    let depot_id = tables.card_depot_id(stage.dungeon_id, kind, elite_hard);
    if depot_id == 0 {
        return Err(Retcode::FAIL);
    }
    let is_store = kind == RogueCellType::Store;

    let mut replaced = None;
    if !stage.offered_cards.is_empty() {
        if stage.card_cell_id == row.cell_id {
            let cards = stage.offered_cards.clone();
            return Ok(CardsDrawn { cards, replaced });
        }
        if !stage.is_offer_refreshable || stage.drawn_cells.contains(&row.cell_id) {
            return Err(Retcode::FAIL);
        }
        replaced = Some(room_done(tables, stage, stage.card_cell_id));
        close_offer(stage);
    }
    if stage.drawn_cells.contains(&row.cell_id) {
        return Err(Retcode::FAIL);
    }

    let mask = element_mask(world, player, stage);
    let mut rng = world.resource_mut::<WorldRng>();
    let cards = roll_offer(&mut rng, tables, stage, depot_id, mask, is_store);
    let cards = cards.ok_or(Retcode::FAIL)?;
    stage.offered_cards = cards.clone();
    stage.offered_depot_id = depot_id;
    stage.is_offer_refreshable = is_store;
    stage.card_cell_id = row.cell_id;
    stage.drawn_cells.push(row.cell_id);

    write_detail(world, player, activity, &detail);
    let notify = RoguelikeCardGachaNotify {
        card_list: cards.clone(),
        ..RoguelikeCardGachaNotify::default()
    };
    crate::send_to(world, player, notify);
    Ok(CardsDrawn { cards, replaced })
}

/// Official `refreshRoguelikeCard`: a store offer drawn again for the dungeon's refresh cost.
pub fn refresh_cards(world: &mut World, player: Entity) -> Result<Vec<u32>, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    if world.get::<InRoguelikeLevel>(player).is_none() {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    let is_open = !stage.offered_cards.is_empty() && stage.offered_depot_id != 0;
    if !stage.is_offer_refreshable || !is_open {
        return Err(Retcode::FAIL);
    }
    let (item_id, count) = refresh_cost(tables, stage).ok_or(Retcode::FAIL)?;
    if item_id != COIN_A {
        debug!("roguelike refresh costs item {item_id}, only coin A is kept");
        return Err(Retcode::FAIL);
    }
    if detail.coin_a < count {
        return Err(Retcode::ROGUELIKE_COIN_A_NOT_ENOUGH);
    }

    let mask = element_mask(world, player, stage);
    let free_prob = Totals::of(tables, stage).free_prob;
    let mut rng = world.resource_mut::<WorldRng>();
    let is_free = rng.chance(free_prob, 100) && stage.free_refreshes < tables.max_free_refreshes();
    let depot_id = stage.offered_depot_id;
    let cards = roll_offer(&mut rng, tables, stage, depot_id, mask, false);
    let cards = cards.ok_or(Retcode::FAIL)?;
    if is_free {
        stage.free_refreshes += 1;
        debug!("roguelike refresh was free, the reminder has no 7.2 id");
    } else {
        detail.coin_a -= count;
    }
    stage.offered_cards = cards.clone();
    stage.refresh_count += 1;

    write_detail(world, player, activity, &detail);
    if !is_free {
        send_coin_info(world, player, activity);
    }
    Ok(cards)
}

/// Official `selectRoguelikeDungeonCard`; 7.2 and the base schema give its request no id.
pub fn select_card(world: &mut World, player: Entity, card_id: u32) -> Result<CardPicked, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    if world.get::<InRoguelikeLevel>(player).is_none() {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    let card = tables.cards.get(card_id).ok_or(Retcode::FAIL)?;
    if !stage.offered_cards.contains(&card_id) {
        return Err(Retcode::FAIL);
    }
    let before = Totals::of(tables, stage);

    let mut rng = world.resource_mut::<WorldRng>();
    let mut applied = Applied::default();
    apply(
        &mut rng,
        stage,
        &card.effect_config,
        Some(card_id),
        &mut applied,
    );
    *stage.selected_cards.entry(card_id).or_default() += 1;
    if stage.is_offer_refreshable {
        let (pool_id, shop_prob) = tables.curse_pool(stage.dungeon_id).unwrap_or_default();
        let sub = Totals::of(tables, stage).curse_sub;
        let prob = shop_prob.saturating_sub(sub);
        if rng.chance(prob, 100) {
            trigger_from_pool(&mut rng, tables, stage, pool_id, &mut applied);
        }
    }
    let room = room_done(tables, stage, stage.card_cell_id);
    close_offer(stage);
    let lifted = lift_noheal(tables, stage);

    let stage = stage.clone();
    write_detail(world, player, activity, &detail);
    let kind = WatcherTriggerType::RogueSelectCardNum;
    watcher::report(world, player, kind, card.card_type.code(), 1);
    let marks = Marks {
        marked: &applied.marked,
        lifted: &lifted,
    };
    let values = values(world, player, tables, &stage, &before, marks);
    send_applied(world, player, tables, &stage, applied);
    Ok(CardPicked { room, values })
}

/// Official `giveUpRoguelikeDungeonCard`; its request has no id either.
pub fn give_up_cards(world: &mut World, player: Entity) -> Result<CardRoomDone, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    if world.get::<InRoguelikeLevel>(player).is_none() {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    if stage.offered_cards.is_empty() {
        return Err(Retcode::FAIL);
    }

    let room = room_done(tables, stage, stage.card_cell_id);
    close_offer(stage);

    write_detail(world, player, activity, &detail);
    Ok(room)
}

/// Official `triggerRoguelikeCurseByLua`: a curse from the dungeon's pool, whatever the odds.
pub fn trigger_curse(world: &mut World, player: Entity) -> Result<RoguelikeValues, Retcode> {
    let (activity, mut detail) = roguelike_detail(world, player).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = running_level_mut(&mut detail.stages).ok_or(Retcode::FAIL)?;
    let (pool_id, _) = tables.curse_pool(stage.dungeon_id).ok_or(Retcode::FAIL)?;
    let before = Totals::of(tables, stage);

    let mut rng = world.resource_mut::<WorldRng>();
    let mut applied = Applied::default();
    if !trigger_from_pool(&mut rng, tables, stage, pool_id, &mut applied) {
        debug!("roguelike curse pool {pool_id} has no curse left to give");
        return Ok(RoguelikeValues::default());
    }

    let stage = stage.clone();
    write_detail(world, player, activity, &detail);
    let marks = Marks {
        marked: &applied.marked,
        lifted: &[],
    };
    let values = values(world, player, tables, &stage, &before, marks);
    send_applied(world, player, tables, &stage, applied);
    Ok(values)
}

/// Official `onPlayerEnterRoguelikeDungeon`: the effect and offer notifies, and the values to set.
pub fn entered_level(world: &mut World, player: Entity) -> RoguelikeValues {
    let Some((_, detail)) = roguelike_detail(world, player) else {
        return RoguelikeValues::default();
    };
    let Some(stage) = running_level(&detail.stages) else {
        return RoguelikeValues::default();
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let totals = Totals::of(tables, stage);

    let team = totals.team.clone().into_iter().collect();
    let avatars = noheal_values(world, player, stage, &stage.noheal_guids, &totals.noheal);
    let effects = effect_notify(world, player, tables, stage);
    crate::send_to(world, player, effects);
    if !stage.offered_cards.is_empty() {
        let notify = RoguelikeCardGachaNotify {
            card_list: stage.offered_cards.clone(),
            is_can_refresh: stage.is_offer_refreshable,
            ..RoguelikeCardGachaNotify::default()
        };
        crate::send_to(world, player, notify);
    }
    RoguelikeValues { team, avatars }
}

/// Official `clearRoguelikeDungeonLevelRelatedData` as the next level begins.
pub(crate) fn clear_level(tables: &RoguelikeTables, stage: &mut RoguelikeStageBin) {
    let card_stays = |id: &u32| {
        tables
            .cards
            .get(*id)
            .is_none_or(|row| !row.is_clear_at_next_level)
    };
    let curse_stays = |id: &u32| {
        tables
            .curses
            .get(*id)
            .is_none_or(|row| !row.is_clear_at_next_level)
    };
    stage.selected_cards.retain(|id, _| card_stays(id));
    stage.curses.retain(|id, _| curse_stays(id));
    lift_noheal(tables, stage);

    close_offer(stage);
    stage.drawn_cells.clear();
    stage.free_refreshes = 0;
}

/// Official `bonus_resource_prop_`: the share coin A rises by.
pub(crate) fn resource_bonus(tables: &RoguelikeTables, stage: &RoguelikeStageBin) -> f32 {
    Totals::of(tables, stage).bonus
}

/// Official `rune_free_prob_weight_`: the percent a rune's use is free.
pub(crate) fn rune_free_percent(tables: &RoguelikeTables, stage: &RoguelikeStageBin) -> u32 {
    Totals::of(tables, stage).rune_free
}

/// Official `is_mist_clear_` and `getDungeonCurRefreshCost` for `EnterRoguelikeDungeonNotify`.
pub(crate) fn is_mist_clear(tables: &RoguelikeTables, stage: &RoguelikeStageBin) -> bool {
    Totals::of(tables, stage).is_mist_clear
}

pub(crate) fn refresh_cost(
    tables: &RoguelikeTables,
    stage: &RoguelikeStageBin,
) -> Option<(u32, u32)> {
    let (item_id, count) = tables.refresh_cost(stage.dungeon_id)?;
    let sub = Totals::of(tables, stage).refresh_sub;
    let left = 100u32.checked_sub(sub).filter(|left| *left > 0)?;
    Some((item_id, (count * left).div_ceil(100)))
}

/// Official `card_depot_map_` of one depot after the run's picks.
pub(crate) fn run_depot(
    tables: &RoguelikeTables,
    depot_id: u32,
    stage: &RoguelikeStageBin,
    element_mask: u32,
) -> CardDepot {
    let runes: Vec<u32> = stage.runes.iter().map(|rune| rune.rune_id).collect();
    let mut depot = tables.depot_cards(depot_id, &runes, element_mask);

    for (&card_id, &count) in &stage.selected_cards {
        let Some(card) = tables.cards.get(card_id) else {
            continue;
        };
        let group = |id: u32, of: fn(&open_shen_resources::RoguelikeCardRow) -> u32| {
            tables.cards.get(id).map_or(0, of)
        };
        let leaves = |id: u32| {
            let is_used_up = id == card_id && count >= card.stack_limit();
            let exclusive = card.exclusive_group_id;
            let is_excluded = id != card_id
                && exclusive != 0
                && group(id, |row| row.exclusive_group_id) == exclusive;
            is_used_up || is_excluded
        };
        for cards in depot.values_mut() {
            cards.retain(|&id, _| !leaves(id));
        }
        if card.related_group_id == 0 {
            continue;
        }
        for cards in depot.values_mut() {
            let related = cards
                .iter_mut()
                .filter(|(id, _)| group(**id, |row| row.related_group_id) == card.related_group_id);
            related.for_each(|(_, weight)| *weight += card.related_add_weight);
        }
    }
    depot.retain(|_, cards| !cards.is_empty());

    depot
}

/// Official `randRoguelikeCardVec`: three distinct cards, or `None` when any pick fails.
fn roll_offer(
    rng: &mut WorldRng,
    tables: &RoguelikeTables,
    stage: &mut RoguelikeStageBin,
    depot_id: u32,
    element_mask: u32,
    room_first: bool,
) -> Option<Vec<u32>> {
    let odds = Totals::of(tables, stage).odds(tables, depot_id, room_first);
    if odds == [0; 3] {
        return None;
    }
    let guarantee = tables.stages.get(stage.stage_id);
    let guarantee = guarantee.map_or(0, |row| row.ssr_max_rand_count);
    let mut depot = run_depot(tables, depot_id, stage, element_mask);

    let mut without_ssr = stage.draws_without_ssr;
    let mut cards = Vec::with_capacity(OFFER_SIZE);
    for _ in 0..OFFER_SIZE {
        cards.push(roll_card(
            rng,
            &mut depot,
            odds,
            guarantee,
            &mut without_ssr,
        )?);
    }
    stage.draws_without_ssr = without_ssr;
    Some(cards)
}

/// Official `getRandRoguelikeCard`; the picked card leaves `depot` so the offer stays distinct.
fn roll_card(
    rng: &mut WorldRng,
    depot: &mut CardDepot,
    [ssr, sr, r]: [u32; 3],
    guarantee: u32,
    without_ssr: &mut u32,
) -> Option<u32> {
    use RoguelikeCardType::{R, Sr, Ssr};

    let has = |depot: &CardDepot, card_type| depot.get(&card_type).is_some_and(|c| !c.is_empty());
    let is_due = guarantee != 0 && guarantee <= *without_ssr + 1;
    let wanted = if is_due && has(depot, Ssr) {
        Ssr
    } else {
        *rng.pick_weighted(&[(Ssr, ssr), (Sr, sr), (R, r)])?
    };
    let order = match wanted {
        Ssr => [Ssr, Sr, R],
        Sr => [Sr, R, Ssr],
        _ => [R, Sr, Ssr],
    };
    let card_type = order.into_iter().find(|&card_type| has(depot, card_type))?;

    let cards = depot.get_mut(&card_type)?;
    let weighted: Vec<(u32, u32)> = cards.iter().map(|(&id, &weight)| (id, weight)).collect();
    let card = *rng.pick_weighted(&weighted)?;
    cards.remove(&card);
    *without_ssr = if card_type == Ssr {
        0
    } else {
        *without_ssr + 1
    };
    Some(card)
}

/// Official `triggetRoguelikeCurse`: a curse below its stack limit, by weight; false for none.
fn trigger_from_pool(
    rng: &mut WorldRng,
    tables: &RoguelikeTables,
    stage: &mut RoguelikeStageBin,
    pool_id: u32,
    applied: &mut Applied,
) -> bool {
    let open = tables
        .curse_weights(pool_id)
        .into_iter()
        .filter(|&(id, _)| {
            let held = stage.curses.get(&id).copied().unwrap_or(0);
            tables.curses.get(id).is_some_and(|row| held < row.level)
        });
    let open: Vec<(u32, u32)> = open.collect();
    let Some(&curse_id) = rng.pick_weighted(&open) else {
        return false;
    };
    let Some(curse) = tables.curses.get(curse_id) else {
        return false;
    };

    apply(rng, stage, &curse.effect_config, None, applied);
    *stage.curses.entry(curse_id).or_default() += 1;
    debug!("roguelike curse {curse_id} triggered, its notify has no 7.2 id");
    true
}

/// The parts of `doRoguelikeEffectAndGetParamVec` that change saved state rather than a sum.
fn apply(
    rng: &mut WorldRng,
    stage: &mut RoguelikeStageBin,
    effect: &RoguelikeEffect,
    card_id: Option<u32>,
    applied: &mut Applied,
) {
    let number = effect.number().unwrap_or(0);
    match effect.effect_type {
        RoguelikeEffectType::AddRuneMaxCount => {
            for rune in &mut stage.runes {
                rune.left_count += number;
                rune.max_count += number;
            }
            applied.runes_changed = true;
        }
        RoguelikeEffectType::AddRuneUseCount => {
            for rune in &mut stage.runes {
                rune.left_count = (rune.left_count + number).min(rune.max_count);
            }
            applied.runes_changed = true;
        }
        RoguelikeEffectType::FillRuneUseCount => {
            stage
                .runes
                .iter_mut()
                .for_each(|rune| rune.left_count = rune.max_count);
            applied.runes_changed = true;
        }
        RoguelikeEffectType::AddResource => applied.bonus_changed = true,
        RoguelikeEffectType::RandomClearACurse => {
            let Some(card_id) = card_id else {
                return;
            };
            let mut cleared = BTreeMap::new();
            let held: Vec<(u32, u32)> = stage.curses.iter().map(|(&id, &n)| (id, n)).collect();
            if let Some(&curse_id) = rng.pick_weighted(&held) {
                *cleared.entry(curse_id).or_default() += 1;
                let count = stage.curses.entry(curse_id).or_default();
                *count -= 1;
                stage.curses.retain(|_, count| *count > 0);
            }
            applied
                .cleared
                .push(clear_notify(stage, cleared, false, card_id));
        }
        RoguelikeEffectType::ClearAllCurse => {
            let cleared = std::mem::take(&mut stage.curses);
            let card_id = card_id.unwrap_or(0);
            applied
                .cleared
                .push(clear_notify(stage, cleared, true, card_id));
        }
        RoguelikeEffectType::RandomAvatarNoheal => {
            let unmarked = |guids: &[u64]| -> Vec<u64> {
                let free = guids
                    .iter()
                    .filter(|guid| !stage.noheal_guids.contains(guid));
                free.copied().collect()
            };
            let mut candidates = unmarked(&stage.onstage_guids);
            if candidates.is_empty() {
                candidates = unmarked(&stage.backstage_guids);
            }
            if candidates.is_empty() {
                return;
            }
            let guid = candidates[rng.below(candidates.len() as u32) as usize];
            stage.noheal_guids.push(guid);
            applied.marked.push(guid);
        }
        _ => {}
    }
}

fn clear_notify(
    stage: &RoguelikeStageBin,
    clear_curse_map: BTreeMap<u32, u32>,
    is_clear_all: bool,
    card_id: u32,
) -> ClearRoguelikeCurseNotify {
    ClearRoguelikeCurseNotify {
        clear_curse_map,
        is_curse_all_clear: stage.curses.is_empty(),
        is_clear_all,
        card_id,
        ..ClearRoguelikeCurseNotify::default()
    }
}

/// Official `afterDrawCard`: elite and normal rooms finish only once won.
fn room_done(tables: &RoguelikeTables, stage: &RoguelikeStageBin, cell_id: u32) -> CardRoomDone {
    let group_id = tables
        .cell(stage.dungeon_id, cell_id)
        .map_or(0, |row| row.group_id);
    let cell = stage.cells.iter().find(|cell| cell.cell_id == cell_id);
    let state = cell.and_then(|cell| {
        let may_finish = match RogueCellType::from_code(cell.cell_type).unwrap_or_default() {
            RogueCellType::Elite | RogueCellType::Normal => cell.state == SUCCESS,
            RogueCellType::Store | RogueCellType::Boss => true,
            _ => false,
        };
        if !may_finish {
            debug!(
                "roguelike room {cell_id} may not finish from state {}",
                cell.state
            );
            return None;
        }
        state_event(cell, group_id, FINISH, None)
    });

    CardRoomDone {
        cell_id,
        group_id,
        state,
    }
}

fn close_offer(stage: &mut RoguelikeStageBin) {
    stage.offered_cards.clear();
    stage.offered_depot_id = 0;
    stage.is_offer_refreshable = false;
    stage.card_cell_id = 0;
}

/// Official element pattern of the run's team: one bit per avatar's element code.
fn element_mask(world: &World, player: Entity, stage: &RoguelikeStageBin) -> u32 {
    let guids = stage.onstage_guids.iter().chain(&stage.backstage_guids);
    let avatars = guids.filter_map(|&guid| avatar::by_guid(world, player, Guid(guid)));
    avatars.fold(0, |mask, entity| {
        mask | 1 << avatar::element(world, entity).code()
    })
}

/// The run's guids a change marked with the no-heal curse, or freed once no such curse is left.
struct Marks<'a> {
    marked: &'a [u64],
    lifted: &'a [u64],
}

/// Official `clearRoguelikeEffect` of the no-heal curse: the marks go with the last such curse.
fn lift_noheal(tables: &RoguelikeTables, stage: &mut RoguelikeStageBin) -> Vec<u64> {
    if Totals::of(tables, stage).noheal.is_empty() {
        return std::mem::take(&mut stage.noheal_guids);
    }
    Vec::new()
}

/// The team sums after a change, a sum that left set back to 0, and the marked copies.
fn values(
    world: &World,
    player: Entity,
    tables: &RoguelikeTables,
    stage: &RoguelikeStageBin,
    before: &Totals,
    marks: Marks,
) -> RoguelikeValues {
    let after = Totals::of(tables, stage);
    let mut team = after.team.clone();
    for key in before.team.keys() {
        team.entry(key.clone()).or_insert(0.0);
    }

    let mut avatars = noheal_values(world, player, stage, marks.marked, &after.noheal);
    let lifted: Vec<_> = before
        .noheal
        .iter()
        .map(|(key, _)| (key.clone(), 0.0))
        .collect();
    avatars.extend(noheal_values(world, player, stage, marks.lifted, &lifted));
    RoguelikeValues {
        team: team.into_iter().collect(),
        avatars,
    }
}

/// Official `setAvatarSGV` for the no-heal curse, on fielded copies only.
fn noheal_values(
    world: &World,
    player: Entity,
    stage: &RoguelikeStageBin,
    guids: &[u64],
    noheal: &[(String, f32)],
) -> Vec<(Guid, String, f32)> {
    let fielded = guids
        .iter()
        .filter(|guid| stage.onstage_guids.contains(guid));
    let copies = fielded.filter_map(|&guid| mirror_of(world, player, Guid(guid), SNAPSHOT));
    let copies: Vec<Guid> = copies.collect();
    let values = copies.iter().flat_map(|&copy| {
        noheal
            .iter()
            .map(move |(key, value)| (copy, key.clone(), *value))
    });
    values.collect()
}

fn send_applied(
    world: &mut World,
    player: Entity,
    tables: &RoguelikeTables,
    stage: &RoguelikeStageBin,
    applied: Applied,
) {
    if applied.runes_changed {
        let rune = |rune: &crate::proto::RoguelikeRuneCountBin| RoguelikeRuneRecord {
            rune_id: rune.rune_id,
            left_count: rune.left_count,
            max_count: rune.max_count,
            ..RoguelikeRuneRecord::default()
        };
        let notify = RoguelikeRuneRecordUpdateNotify {
            rune_record_list: stage.runes.iter().map(rune).collect(),
            ..RoguelikeRuneRecordUpdateNotify::default()
        };
        crate::send_to(world, player, notify);
    }
    if applied.bonus_changed {
        let notify = RoguelikeResourceBonusPropUpdateNotify {
            bonus_resource_prop: resource_bonus(tables, stage),
            ..RoguelikeResourceBonusPropUpdateNotify::default()
        };
        crate::send_to(world, player, notify);
    }
    for notify in applied.cleared {
        crate::send_to(world, player, notify);
    }

    let effects = effect_notify(world, player, tables, stage);
    crate::send_to(world, player, effects);
}

/// Official `notifyRoguelikeEffectData`; 7.2 has no view request, so every entry stays new.
fn effect_notify(
    world: &World,
    player: Entity,
    tables: &RoguelikeTables,
    stage: &RoguelikeStageBin,
) -> RoguelikeEffectDataNotify {
    let totals = Totals::of(tables, stage);
    let avatar_ids: Vec<u32> = stage
        .noheal_guids
        .iter()
        .filter_map(|&guid| avatar::by_guid(world, player, Guid(guid)))
        .filter_map(|entity| world.get::<Avatar>(entity))
        .map(|avatar| avatar.avatar_id.0)
        .collect();
    let record = |source_id: u32, count: u32, effect: Option<&RoguelikeEffect>| {
        let extra_param_list = match effect {
            Some(effect) if effect.effect_type == RoguelikeEffectType::DynamicCombat => {
                let value = totals.team.get(&effect.effect_key).copied().unwrap_or(0.0);
                let shown = value as i32 + effect.display_offset;
                u32::try_from(shown).into_iter().collect()
            }
            Some(effect) if effect.effect_type == RoguelikeEffectType::RandomAvatarNoheal => {
                avatar_ids.clone()
            }
            _ => Vec::new(),
        };
        RogueEffectRecord {
            extra_param_list,
            count,
            source_id,
            is_new: true,
            ..RogueEffectRecord::default()
        }
    };

    let cards = stage.selected_cards.iter().map(|(&id, &count)| {
        let effect = tables.cards.get(id).map(|card| &card.effect_config);
        record(id, count, effect)
    });
    let curses = stage.curses.iter().map(|(&id, &count)| {
        let effect = tables.curses.get(id).map(|curse| &curse.effect_config);
        record(id, count, effect)
    });
    RoguelikeEffectDataNotify {
        card_list: cards.collect(),
        curse_list: curses.collect(),
        ..RoguelikeEffectDataNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::{self, mirror};
    use open_shen_proto::game::{
        ClearRoguelikeCurseNotify, RoguelikeCardGachaNotify, RoguelikeEffectDataNotify,
    };
    use open_shen_resources::{
        NewActivityRow, NewActivityType, ResourcePack, RogueCellType, RogueDungeonCellRow,
        RogueStageRow, RoguelikeCardPoolRow, RoguelikeCardRow, RoguelikeCardType,
        RoguelikeCursePoolRow, RoguelikeCurseRow, RoguelikeDungeonWeightRow, RoguelikeEffect,
        RoguelikeEffectType, Table, TypeName,
    };

    use super::*;
    use crate::ids::ActivityId;
    use crate::proto::{RoguelikeCellBin, RoguelikeDetailBin, RoguelikeRuneCountBin};
    use crate::record::{read_detail, write_detail};
    use crate::roguelike_run::{InRoguelikeLevel, SNAPSHOT};
    use crate::testing::*;

    const ROGUELIKE: u32 = 2008;
    const DUNGEON: u32 = 3017;
    const NOHEAL_DUNGEON: u32 = 3020;
    const NORMAL: u32 = 1;
    const ELITE: u32 = 2;
    const STORE: u32 = 3;
    const BOSS: u32 = 4;
    const CHEST: u32 = 5;
    const SUCCESS: u32 = 2;
    const FINISH: u32 = 3;
    const MONSTER_BUFF: &str = "SGV_ROGUECURSE_MONSTERBUFF";
    const NOHEAL: &str = "SGV_ROGUE_CURSE_NOHEAL";

    fn group(cell_id: u32) -> u32 {
        247_001_000 + cell_id
    }

    fn effect(effect_type: RoguelikeEffectType, key: &str, param: &str) -> RoguelikeEffect {
        RoguelikeEffect {
            effect_type,
            effect_key: key.into(),
            effect_param: param.into(),
            ..RoguelikeEffect::default()
        }
    }

    fn card(
        id: u32,
        card_type: RoguelikeCardType,
        effect_config: RoguelikeEffect,
    ) -> RoguelikeCardRow {
        RoguelikeCardRow {
            id,
            card_type,
            effect_config,
            ..RoguelikeCardRow::default()
        }
    }

    fn pack(ssr_max_rand_count: u32) -> ResourcePack {
        use RoguelikeCardType::{R, Sr, Ssr};
        use RoguelikeEffectType as E;

        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ROGUELIKE,
            activity_type: TypeName::Known(NewActivityType::RoguelikeDungeon),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let stage = RogueStageRow {
            stage_id: 1,
            max_level: 2,
            ssr_max_rand_count,
            ..RogueStageRow::default()
        };
        let weights = vec![
            RoguelikeDungeonWeightRow {
                id: 1,
                stage: 1,
                level: 1,
                dungeon_id: DUNGEON,
                weight: 100,
                normal_card_pool_id: 1,
                elite_card_pool_id: 2,
                elite_hard_card_pool_id: 3,
                shop_card_pool_id: 4,
                boss_card_pool_id: 5,
                curse_pool_id: 1,
                shop_curse_prob: 100,
                refresh_card_cost: vec![132, 120],
            },
            RoguelikeDungeonWeightRow {
                id: 2,
                stage: 1,
                level: 2,
                dungeon_id: NOHEAL_DUNGEON,
                curse_pool_id: 2,
                ..RoguelikeDungeonWeightRow::default()
            },
        ];
        let cell = |cell_id| RogueDungeonCellRow {
            id: cell_id + 100,
            dungeon_id: DUNGEON,
            cell_id,
            group_id: group(cell_id),
            ..RogueDungeonCellRow::default()
        };
        let static_combat = |key: &str, param: &str| effect(E::StaticCombat, key, param);
        let mut cards = vec![
            card(10, Ssr, static_combat("SGV_ROGUE_A", "1")),
            card(11, Sr, static_combat("SGV_ROGUE_B", "0.5")),
            card(12, R, effect(E::AddRuneUseCount, "", "1")),
            card(13, R, effect(E::FillRuneUseCount, "", "")),
            card(14, Sr, effect(E::AddResource, "", "50")),
            card(15, Sr, effect(E::ClearAllCurse, "", "")),
            card(16, Sr, effect(E::RandomClearACurse, "", "")),
            card(20, Sr, static_combat("SGV_ROGUE_C", "1")),
            card(21, Sr, static_combat("SGV_ROGUE_D", "1")),
            card(30, R, static_combat("SGV_ROGUE_E", "1")),
            card(31, R, static_combat("SGV_ROGUE_F", "1")),
            card(40, Sr, effect(E::DynamicCombat, "SGV_ROGUE_TRAPBLOCK", "2")),
        ];
        cards[1].stack_limit = 2;
        cards[5].is_clear_at_next_level = true;
        cards[7].exclusive_group_id = 1;
        cards[8].exclusive_group_id = 1;
        for card in &mut cards[9..11] {
            card.related_group_id = 5;
            card.related_add_weight = 40;
        }
        cards[11].is_clear_at_next_level = true;
        let mut pool_rows = Vec::new();
        let mut pool = |depot, card_type, prob, cards: &[u32]| {
            for &card_id in cards {
                pool_rows.push(RoguelikeCardPoolRow {
                    id: pool_rows.len() as u32 + 1,
                    card_pool_id: depot,
                    card_type,
                    prob,
                    card_id,
                    weight: 10,
                });
            }
        };
        pool(1, Sr, 100, &[11, 14, 15]);
        pool(3, Ssr, 0, &[10]);
        pool(3, Sr, 100, &[11, 14, 16]);
        pool(4, R, 100, &[12, 13, 30, 31]);
        pool(5, Sr, 100, &[11, 20, 21, 40]);
        let curse = |group_id, level, effect_config| RoguelikeCurseRow {
            group_id,
            level,
            effect_config,
            is_clear_at_next_level: true,
        };
        let curses = vec![
            curse(3, 2, static_combat(MONSTER_BUFF, "1")),
            curse(4, 2, effect(E::RandomAvatarNoheal, NOHEAL, "1")),
        ];
        let curse_pool = |id, pool_id, group_id| RoguelikeCursePoolRow {
            id,
            pool_id,
            group_id,
            weight: 10,
        };
        tables.roguelike = RoguelikeTables {
            stages: Table::from_rows("stages", vec![stage]).unwrap(),
            weights: Table::from_rows("weights", weights).unwrap(),
            cells: Table::from_rows("cells", (NORMAL..=CHEST).map(cell).collect()).unwrap(),
            cards: Table::from_rows("cards", cards).unwrap(),
            card_pools: Table::from_rows("card pools", pool_rows).unwrap(),
            curses: Table::from_rows("curses", curses).unwrap(),
            curse_pools: Table::from_rows(
                "curse pools",
                vec![curse_pool(1, 1, 3), curse_pool(2, 2, 4)],
            )
            .unwrap(),
            ..RoguelikeTables::default()
        };

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    /// Stage 1's level 1 running with every room won and the player in it, one copy onstage.
    fn in_level(ssr_max_rand_count: u32) -> (Harness, Guid) {
        let mut harness = Harness::open_in(ROGUELIKE, pack(ssr_max_rand_count));
        let player = harness.player;
        let avatar_id = EXPEDITION_AVATARS[0];
        harness.obtain_avatar(avatar_id, 80);
        let avatar = avatar::by_id(&harness.world, player, avatar_id).unwrap();
        let source = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let copy = mirror::snapshot(&mut harness.world, player, source, SNAPSHOT).unwrap();
        let kinds = [
            (NORMAL, RogueCellType::Normal),
            (ELITE, RogueCellType::Elite),
            (STORE, RogueCellType::Store),
            (BOSS, RogueCellType::Boss),
            (CHEST, RogueCellType::Chest),
        ];
        let cells = kinds.map(|(cell_id, kind)| RoguelikeCellBin {
            cell_id,
            cell_type: kind.code(),
            state: SUCCESS,
            elite_difficulty: 2,
            ..RoguelikeCellBin::default()
        });
        let stage = RoguelikeStageBin {
            stage_id: 1,
            is_in_combat: true,
            cur_level: 1,
            weight_id: 1,
            dungeon_id: DUNGEON,
            onstage_guids: vec![source.0],
            runes: vec![RoguelikeRuneCountBin {
                rune_id: 101,
                left_count: 0,
                max_count: 2,
                ..RoguelikeRuneCountBin::default()
            }],
            cells: cells.to_vec(),
            ..RoguelikeStageBin::default()
        };
        edit(&mut harness, |detail| detail.stages = vec![stage]);
        harness.world.entity_mut(player).insert(InRoguelikeLevel);

        (harness, copy)
    }

    fn edit(harness: &mut Harness, change: impl FnOnce(&mut RoguelikeDetailBin)) {
        let activity = ActivityId(ROGUELIKE);
        let player = harness.player;
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, player, activity);
        let mut detail = detail.unwrap_or_default();
        change(&mut detail);
        write_detail(&mut harness.world, player, activity, &detail);
    }

    fn detail(harness: &Harness) -> RoguelikeDetailBin {
        let activity = ActivityId(ROGUELIKE);
        let detail = read_detail::<RoguelikeDetailBin>(&harness.world, harness.player, activity);
        detail.unwrap_or_default()
    }

    fn stage(harness: &Harness) -> RoguelikeStageBin {
        detail(harness).stages.remove(0)
    }

    fn offer(harness: &mut Harness, cell_id: u32, cards: &[u32], refreshable: bool) {
        edit(harness, |detail| {
            let stage = &mut detail.stages[0];
            stage.offered_cards = cards.to_vec();
            stage.offered_depot_id = 4;
            stage.is_offer_refreshable = refreshable;
            stage.card_cell_id = cell_id;
            stage.drawn_cells = vec![cell_id];
        });
    }

    fn pick(harness: &mut Harness, cell_id: u32, card_id: u32) -> Result<CardPicked, Retcode> {
        offer(harness, cell_id, &[card_id], false);
        let player = harness.player;
        select_card(&mut harness.world, player, card_id)
    }

    fn sorted(mut cards: Vec<u32>) -> Vec<u32> {
        cards.sort_unstable();
        cards
    }

    #[test]
    fn a_won_room_draws_three_distinct_cards_of_its_depot_and_keeps_the_offer() {
        let (mut harness, _) = in_level(0);
        let player = harness.player;

        let drawn = draw_cards(&mut harness.world, player, group(NORMAL)).unwrap();

        assert_eq!(sorted(drawn.cards.clone()), [11, 14, 15]);
        assert_eq!(drawn.replaced, None);
        let sent = harness.sent_of::<RoguelikeCardGachaNotify>();
        assert_eq!(sent.last().unwrap().card_list, drawn.cards);
        let saved = stage(&harness);
        assert_eq!(saved.offered_cards, drawn.cards);
        assert_eq!(
            (saved.card_cell_id, saved.drawn_cells),
            (NORMAL, vec![NORMAL])
        );
        assert!(!saved.is_offer_refreshable);
        let again = draw_cards(&mut harness.world, player, group(NORMAL)).unwrap();
        assert_eq!(again.cards, drawn.cards);
        let elsewhere = draw_cards(&mut harness.world, player, group(BOSS));
        assert_eq!(elsewhere, Err(Retcode::FAIL));
    }

    #[test]
    fn a_room_not_won_without_a_depot_or_out_of_the_level_draws_nothing() {
        let (mut harness, _) = in_level(0);
        let player = harness.player;
        edit(&mut harness, |detail| detail.stages[0].cells[0].state = 1);

        let world = &mut harness.world;
        assert_eq!(draw_cards(world, player, group(NORMAL)), Err(Retcode::FAIL));
        assert_eq!(draw_cards(world, player, group(CHEST)), Err(Retcode::FAIL));
        world.entity_mut(player).remove::<InRoguelikeLevel>();
        assert_eq!(draw_cards(world, player, group(BOSS)), Err(Retcode::FAIL));
    }

    #[test]
    fn the_ssr_guarantee_leads_a_draw_once_the_stage_count_is_reached() {
        let (mut harness, _) = in_level(1);
        let player = harness.player;

        let drawn = draw_cards(&mut harness.world, player, group(ELITE)).unwrap();

        assert_eq!(drawn.cards[0], 10);
        assert_eq!(sorted(drawn.cards[1..].to_vec()).len(), 2);
        assert_eq!(stage(&harness).draws_without_ssr, 2);
    }

    #[test]
    fn a_picked_card_counts_once_and_finishes_its_room() {
        let (mut harness, _) = in_level(0);
        let player = harness.player;
        let drawn = draw_cards(&mut harness.world, player, group(NORMAL)).unwrap();

        assert_eq!(
            select_card(&mut harness.world, player, 99),
            Err(Retcode::FAIL)
        );
        let picked = select_card(&mut harness.world, player, 14).unwrap();

        assert!(drawn.cards.contains(&14));
        assert_eq!(
            (picked.room.cell_id, picked.room.group_id),
            (NORMAL, group(NORMAL))
        );
        let state = picked.room.state.unwrap();
        assert_eq!((state.group_id, state.state), (group(NORMAL), FINISH));
        let saved = stage(&harness);
        assert_eq!(saved.selected_cards.get(&14), Some(&1));
        assert!(saved.offered_cards.is_empty());
        assert_eq!(
            select_card(&mut harness.world, player, 14),
            Err(Retcode::FAIL)
        );
        let effects = harness.sent_of::<RoguelikeEffectDataNotify>();
        let cards: Vec<_> = effects
            .last()
            .unwrap()
            .card_list
            .iter()
            .map(|card| (card.source_id, card.count))
            .collect();
        assert_eq!(cards, [(14, 1)]);
    }

    #[test]
    fn picked_cards_leave_the_depot_at_their_limit_or_with_their_group() {
        let pack = pack(0);
        let tables = &pack.activity().roguelike;
        let mut stage = RoguelikeStageBin::default();
        stage.selected_cards.insert(20, 1);
        stage.selected_cards.insert(11, 1);
        stage.selected_cards.insert(30, 1);

        let boss = run_depot(tables, 5, &stage, 0);
        let store = run_depot(tables, 4, &stage, 0);

        let cards = |depot: &open_shen_resources::CardDepot, card_type| -> Vec<(u32, u32)> {
            let cards = depot.get(&card_type).into_iter().flatten();
            cards.map(|(&card, &weight)| (card, weight)).collect()
        };
        assert_eq!(cards(&boss, RoguelikeCardType::Sr), [(11, 10), (40, 10)]);
        assert_eq!(
            cards(&store, RoguelikeCardType::R),
            [(12, 10), (13, 10), (31, 50)]
        );
        stage.selected_cards.insert(11, 2);
        let boss = run_depot(tables, 5, &stage, 0);
        assert_eq!(cards(&boss, RoguelikeCardType::Sr), [(40, 10)]);
    }

    #[test]
    fn a_store_offer_refreshes_for_coin_a_and_its_pick_brings_a_curse() {
        let (mut harness, _) = in_level(0);
        let player = harness.player;
        let drawn = draw_cards(&mut harness.world, player, group(STORE)).unwrap();
        assert!(stage(&harness).is_offer_refreshable);
        edit(&mut harness, |detail| detail.coin_a = 100);

        let short = refresh_cards(&mut harness.world, player);
        edit(&mut harness, |detail| detail.coin_a = 150);
        let refreshed = refresh_cards(&mut harness.world, player).unwrap();

        assert_eq!(short, Err(Retcode::ROGUELIKE_COIN_A_NOT_ENOUGH));
        assert_eq!(refreshed.len(), 3);
        assert_eq!(drawn.cards.len(), 3);
        assert_eq!(detail(&harness).coin_a, 30);
        let saved = stage(&harness);
        assert_eq!(
            (saved.refresh_count, saved.offered_cards.clone()),
            (1, refreshed.clone())
        );
        let picked = select_card(&mut harness.world, player, refreshed[0]).unwrap();
        assert_eq!(picked.room.cell_id, STORE);
        assert_eq!(stage(&harness).curses.get(&3), Some(&1));
        assert!(
            picked
                .values
                .team
                .contains(&(MONSTER_BUFF.to_string(), 1.0))
        );
    }

    #[test]
    fn only_a_store_offer_refreshes_and_a_new_room_closes_it() {
        let (mut harness, _) = in_level(0);
        let player = harness.player;
        draw_cards(&mut harness.world, player, group(NORMAL)).unwrap();
        assert_eq!(
            refresh_cards(&mut harness.world, player),
            Err(Retcode::FAIL)
        );
        offer(&mut harness, STORE, &[12, 13, 30], true);

        let drawn = draw_cards(&mut harness.world, player, group(BOSS)).unwrap();

        let replaced = drawn.replaced.unwrap();
        assert_eq!(
            (replaced.cell_id, replaced.state.unwrap().state),
            (STORE, FINISH)
        );
        assert_eq!(stage(&harness).card_cell_id, BOSS);
    }

    #[test]
    fn lua_curses_stack_to_their_limit_then_leave_the_pool() {
        let (mut harness, _) = in_level(0);
        let player = harness.player;

        let first = trigger_curse(&mut harness.world, player).unwrap();
        let second = trigger_curse(&mut harness.world, player).unwrap();
        let third = trigger_curse(&mut harness.world, player).unwrap();

        assert_eq!(first.team, [(MONSTER_BUFF.to_string(), 1.0)]);
        assert_eq!(second.team, [(MONSTER_BUFF.to_string(), 2.0)]);
        assert_eq!(third, RoguelikeValues::default());
        assert_eq!(stage(&harness).curses.get(&3), Some(&2));
        edit(&mut harness, |detail| detail.stages[0].dungeon_id = 3999);
        assert_eq!(
            trigger_curse(&mut harness.world, player),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_noheal_curse_marks_a_fielded_copy() {
        let (mut harness, copy) = in_level(0);
        let player = harness.player;
        edit(&mut harness, |detail| {
            detail.stages[0].dungeon_id = NOHEAL_DUNGEON
        });

        let values = trigger_curse(&mut harness.world, player).unwrap();

        assert_eq!(values.avatars, [(copy, NOHEAL.to_string(), 1.0)]);
        let saved = stage(&harness);
        assert_eq!(saved.noheal_guids, saved.onstage_guids);
        let again = trigger_curse(&mut harness.world, player).unwrap();
        assert!(again.avatars.is_empty());
    }

    #[test]
    fn combat_and_rune_cards_set_the_team_values_and_the_rune_counts() {
        let (mut harness, _) = in_level(0);

        let combat = pick(&mut harness, NORMAL, 10).unwrap();
        pick(&mut harness, NORMAL, 12).unwrap();
        let one_more = stage(&harness).runes[0].left_count;
        pick(&mut harness, NORMAL, 13).unwrap();

        assert_eq!(combat.values.team, [("SGV_ROGUE_A".to_string(), 1.0)]);
        assert_eq!(one_more, 1);
        assert_eq!(stage(&harness).runes[0].left_count, 2);
    }

    #[test]
    fn clear_curse_cards_clear_one_curse_or_every_curse() {
        let (mut harness, _) = in_level(0);
        edit(&mut harness, |detail| {
            detail.stages[0].curses.insert(3, 2);
        });

        let one = pick(&mut harness, NORMAL, 16).unwrap();
        let cleared_one = harness.sent_of::<ClearRoguelikeCurseNotify>();
        let all = pick(&mut harness, NORMAL, 15).unwrap();
        let cleared_all = harness.sent_of::<ClearRoguelikeCurseNotify>();

        assert_eq!(one.values.team, [(MONSTER_BUFF.to_string(), 1.0)]);
        let notify = cleared_one.last().unwrap();
        assert_eq!(
            (notify.card_id, notify.clear_curse_map.get(&3)),
            (16, Some(&1))
        );
        assert!(!notify.is_clear_all);
        assert_eq!(all.values.team, [(MONSTER_BUFF.to_string(), 0.0)]);
        let notify = cleared_all.last().unwrap();
        assert!(notify.is_clear_all && notify.is_curse_all_clear);
        assert!(stage(&harness).curses.is_empty());
    }

    #[test]
    fn giving_up_the_offer_finishes_its_room() {
        let (mut harness, _) = in_level(0);
        let player = harness.player;
        assert_eq!(
            give_up_cards(&mut harness.world, player),
            Err(Retcode::FAIL)
        );
        draw_cards(&mut harness.world, player, group(BOSS)).unwrap();

        let done = give_up_cards(&mut harness.world, player).unwrap();

        assert_eq!((done.cell_id, done.state.unwrap().state), (BOSS, FINISH));
        assert!(stage(&harness).offered_cards.is_empty());
        assert!(stage(&harness).selected_cards.is_empty());
    }

    #[test]
    fn a_new_level_drops_the_offer_and_the_level_bound_cards_and_curses() {
        let pack = pack(0);
        let tables = &pack.activity().roguelike;
        let mut stage = RoguelikeStageBin {
            offered_cards: vec![12],
            card_cell_id: STORE,
            drawn_cells: vec![STORE],
            free_refreshes: 1,
            ..RoguelikeStageBin::default()
        };
        stage.selected_cards.insert(10, 1);
        stage.selected_cards.insert(15, 1);
        stage.selected_cards.insert(40, 1);
        stage.curses.insert(3, 1);

        clear_level(tables, &mut stage);

        let kept: Vec<_> = stage.selected_cards.keys().copied().collect();
        assert_eq!(kept, [10]);
        assert!(stage.curses.is_empty() && stage.offered_cards.is_empty());
        assert!(stage.drawn_cells.is_empty());
        assert_eq!((stage.card_cell_id, stage.free_refreshes), (0, 0));
    }

    #[test]
    fn entering_a_level_sends_the_effects_and_the_open_offer_and_lists_the_values() {
        let (mut harness, copy) = in_level(0);
        let player = harness.player;
        edit(&mut harness, |detail| {
            let stage = &mut detail.stages[0];
            stage.selected_cards.insert(14, 2);
            stage.selected_cards.insert(40, 1);
            stage.curses.insert(4, 1);
            stage.noheal_guids = stage.onstage_guids.clone();
        });
        offer(&mut harness, STORE, &[12, 13, 30], true);

        let values = entered_level(&mut harness.world, player);

        assert_eq!(values.team, [("SGV_ROGUE_TRAPBLOCK".to_string(), 2.0)]);
        assert_eq!(values.avatars, [(copy, NOHEAL.to_string(), 1.0)]);
        let sent = harness.sent();
        let effects = sent.iter().cloned();
        let mut effects =
            effects.filter_map(|packet| RoguelikeEffectDataNotify::try_from(packet).ok());
        let effects = effects.next_back().unwrap();
        let trap = effects
            .card_list
            .iter()
            .find(|card| card.source_id == 40)
            .unwrap();
        assert_eq!(trap.extra_param_list, [2]);
        let offer = sent.into_iter();
        let mut offer = offer.filter_map(|packet| RoguelikeCardGachaNotify::try_from(packet).ok());
        let offer = offer.next_back().unwrap();
        assert_eq!(offer.card_list, [12, 13, 30]);
        assert!(offer.is_can_refresh);
        let pack = pack(0);
        let tables = &pack.activity().roguelike;
        assert_eq!(resource_bonus(tables, &stage(&harness)), 1.0);
    }
}
