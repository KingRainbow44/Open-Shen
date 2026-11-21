//! The card game, player side: cards, decks, level and exp, challenges, the duel link to multi.

pub mod challenge;
pub mod deck;
pub mod duel;
pub mod intent;
pub mod items;
pub mod login;
pub mod model;
mod persist;
pub mod progress;
pub mod proto;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::{CondKind, register_cond};
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::GCGOperationReq;
use open_shen_types::Uid;

use crate::deck::{DeckLimits, InitDeck};
use crate::model::{GcgDeckSystem, GcgProgress};

/// Opened by the card game's opening quest; the deck system starts with it.
pub const DECK_SYSTEM_OPEN_STATE: OpenStateId = OpenStateId(3300);

pub const PLUGIN: Plugin = Plugin {
    name: "feature-gcg",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.persist(persist::DECK_SYSTEM);
    r.persist(persist::PROGRESS);
    r.persist(persist::CHALLENGES);
    r.persist(persist::TAVERN);
    r.persist(persist::ACTIVE_DUEL);
    r.init_world(init);
    r.on_event::<PlayerEvent>(on_player_event);
    r.login_notify(login::RANK, login::notify_all);
    r.on_request(deck::on_deck_save);
    r.on_request(deck::on_change_deck_name);
    r.on_notify::<GCGOperationReq>(duel::on_operation);
    r.on_request(duel::on_settle_option);
}

fn init(world: &mut World, init: &WorldInit) {
    items::claim(world, init);
    register_cond(world, CondKind::GcgLevel, progress::level_cond);
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match &event.kind {
        PlayerEventKind::ItemsObtained { items, .. } => {
            let exp: u32 = items
                .iter()
                .filter(|item| item.item_id == progress::GCG_EXP)
                .map(|item| item.count)
                .sum();
            if exp > 0 {
                progress::gain_exp(world, event.player, event.uid, exp);
            }
        }
        PlayerEventKind::ItemUsed { .. } => items::on_player_event(world, event),
        PlayerEventKind::OpenStateChanged { id, value }
            if *id == DECK_SYSTEM_OPEN_STATE && *value != 0 =>
        {
            on_deck_system_opened(world, event.player, event.uid);
        }
        _ => {}
    }
}

fn on_deck_system_opened(world: &mut World, player: Entity, uid: Uid) {
    if !open_if_due(world, player) {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let sys = world
        .get::<GcgDeckSystem>(player)
        .cloned()
        .unwrap_or_default();
    let notify = login::ds_data_notify(&sys, data.gcg(), &limits);
    send(world, Recipient::Player(uid), notify);
}

/// Grants the initial deck once the deck system's open state is open; true when it did.
pub(crate) fn open_if_due(world: &mut World, player: Entity) -> bool {
    if !is_open(world, player, DECK_SYSTEM_OPEN_STATE) {
        return false;
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(init) = InitDeck::from_const_values(&data.item().const_values) else {
        return false;
    };
    let now = world.resource::<WallClock>().now();
    let mut entity = world.entity_mut(player);
    let mut sys = entity.entry::<GcgDeckSystem>().or_default().into_mut();
    if !deck::open_deck_system(&mut sys, &init, now) {
        return false;
    }
    let mut progress = entity.entry::<GcgProgress>().or_default().into_mut();
    progress.level = progress.level.max(1);
    true
}
