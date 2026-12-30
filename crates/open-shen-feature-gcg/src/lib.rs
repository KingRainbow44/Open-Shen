//! The card game, player side: cards, decks, level and exp, challenges, the duel link to multi.

pub mod activity;
pub mod challenge;
pub mod deck;
pub mod duel;
pub mod intent;
pub mod login;
pub mod model;
mod persist;
pub mod progress;
pub mod proto;
pub mod pvp;
pub mod tavern;
#[cfg(test)]
mod testing;
mod watchers;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::{CondKind, register_cond};
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_proto::game::GCGOperationReq;
use open_shen_types::Uid;

use crate::deck::{DeckLimits, InitDeck};
use crate::model::{GcgDeckSystem, GcgProgress};

/// Open state of the deck system, whose opening gives the initial deck.
pub const DECK_SYSTEM_OPEN_STATE: OpenStateId = OpenStateId(3304);
/// Open state of the card game level, whose opening gives Invokation level 1.
pub const LEVEL_OPEN_STATE: OpenStateId = OpenStateId(3300);

pub const PLUGIN: Plugin = Plugin { name: "feature-gcg", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(persist::DECK_SYSTEM);
    r.persist(persist::PROGRESS);
    r.persist(persist::CHALLENGES);
    r.persist(persist::TAVERN);
    r.persist(persist::ACTIVE_DUEL);
    r.persist(persist::ARENA);
    r.persist(persist::PVE);
    r.persist(persist::PICK_LINK);
    r.persist(persist::PRE_LEVEL);
    r.init_world(init);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_event::<ParentQuestStateChanged>(progress::on_parent_quest);
    r.on_event::<ParentQuestStateChanged>(challenge::unlock::on_parent_quest);
    r.on_event::<QuestStateChanged>(tavern::on_quest_state);
    r.on_event::<QuestStateChanged>(tavern::scene::on_quest_state);
    r.on_player(PlayerPhase::Spawned, pvp::arena::on_spawned);
    r.login_notify(login::RANK, login::notify_all);
    r.on_request(deck::on_deck_save);
    r.on_request(deck::on_change_deck_name);
    r.on_request(deck::on_deck_code);
    r.on_request(deck::on_import_deck_code);
    r.on_request(deck::on_delete_deck);
    r.on_request(deck::on_change_current);
    r.on_request(deck::on_change_card_back);
    r.on_request(deck::on_change_field);
    r.on_request(deck::on_change_card_face);
    r.on_request(progress::on_take_level_reward);
    r.on_request(tavern::on_invite);
    r.on_request(pvp::invite::on_invite_guest);
    r.on_request(pvp::invite::on_apply_invite);
    r.on_request(pvp::arena::on_schedule_info);
    r.on_request(pvp::arena::on_set_deck);
    r.on_request(pvp::arena::on_start);
    r.on_request(pvp::arena::on_cancel);
    r.on_request(pvp::arena::on_history);
    r.on_request(pvp::arena::on_history_deck);
    r.on_request(pvp::arena::on_honor);
    r.on_request(activity::auto_battle::on_choose);
    r.on_notify(activity::pick::on_select);
    r.on_notify(activity::pick::on_confirm);
    r.on_notify(activity::pick::on_detail);
    r.on_notify(activity::pick::on_give_up);
    r.login_notify(login::RANK, activity::pick::on_login);
    r.on_notify(duel::on_start);
    r.on_notify(duel::on_start_by_check_reward);
    r.on_notify(duel::on_start_infinite);
    r.on_notify(duel::on_start_puzzle);
    r.on_request(duel::on_init_finish);
    r.on_request(duel::on_prepare);
    r.on_notify(duel::on_ask);
    r.on_notify(duel::on_back);
    r.on_notify::<GCGOperationReq>(duel::on_operation);
}

fn init(world: &mut World, init: &WorldInit) {
    deck::items::claim(world, init);
    register_cond(world, CondKind::GcgLevel, progress::level_cond);
    progress::install_locks(world);
    watchers::install_refreshes(world);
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
        PlayerEventKind::ItemUsed { .. } => deck::items::on_player_event(world, event),
        PlayerEventKind::OpenStateChanged { id, value }
            if *id == DECK_SYSTEM_OPEN_STATE && *value != 0 =>
        {
            if open_if_due(world, event.player) {
                watchers::report_cards_added(world, event.player);
            }
            unlock_slots(world, event.player);
            send_deck_data(world, event.player, event.uid);
        }
        PlayerEventKind::OpenStateChanged { id, value }
            if *id == LEVEL_OPEN_STATE && *value != 0 =>
        {
            on_level_state_opened(world, event.player, event.uid);
        }
        PlayerEventKind::OpenStateChanged { id, value }
            if *id == tavern::week::WEEK_OPEN_STATE && *value != 0 =>
        {
            tavern::week::on_opened(world, event.player, event.uid);
        }
        PlayerEventKind::DailyRefresh { .. } => {
            tavern::week::on_daily_refresh(world, event.player, event.uid);
        }
        PlayerEventKind::OpenStateChanged { id, value } if *value != 0 => {
            challenge::unlock::on_open_state(world, event.player, event.uid, *id);
        }
        _ => {}
    }
}

/// Grants the initial deck once the deck system's open state is open, and says if it did.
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

    deck::open_deck_system(&mut sys, &init, now)
}

fn on_level_state_opened(world: &mut World, player: Entity, uid: Uid) {
    if open_level_if_due(world, player) {
        progress::on_level_opened(world, player, uid);
    }
}

/// Level 0 becomes 1 once the level's open state is open.
pub(crate) fn open_level_if_due(world: &mut World, player: Entity) -> bool {
    if !is_open(world, player, LEVEL_OPEN_STATE) {
        return false;
    }

    let mut entity = world.entity_mut(player);
    let mut progress = entity.entry::<GcgProgress>().or_default().into_mut();
    if progress.level >= 1 {
        return false;
    }

    progress.level = 1;

    true
}

/// Unlocks the deck slots at the current level, and says if one opened.
pub(crate) fn unlock_slots(world: &mut World, player: Entity) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let level = world
        .get::<GcgProgress>(player)
        .map_or(0, |progress| progress.level);
    let mut entity = world.entity_mut(player);
    let mut sys = entity.entry::<GcgDeckSystem>().or_default().into_mut();

    !deck::try_unlock_slots(&mut sys, &data.gcg().deck_storages, level).is_empty()
}

/// `GCGDSDataNotify` again, for slots opened mid-session.
pub(crate) fn send_deck_data(world: &mut World, player: Entity, uid: Uid) {
    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let sys = world
        .get::<GcgDeckSystem>(player)
        .cloned()
        .unwrap_or_default();
    let notify = login::ds_data_notify(&sys, data.gcg(), &limits);
    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{GCGBasicDataNotify, GCGDSDataNotify, GCGGrowthLevelNotify};

    use open_shen_types::Retcode;

    use super::*;
    use crate::model::DeckSlot;
    use crate::model::GcgCardId;
    use crate::testing::Harness;

    fn slots(harness: &Harness) -> Vec<u32> {
        let sys = harness.world.get::<GcgDeckSystem>(harness.player).unwrap();
        sys.unlocked_slots.iter().map(|slot| slot.0).collect()
    }

    #[test]
    fn the_deck_system_opens_on_3304_and_the_level_on_3300() {
        let mut harness = Harness::new();

        harness.open(LEVEL_OPEN_STATE);
        let level = harness
            .world
            .get::<GcgProgress>(harness.player)
            .unwrap()
            .level;
        assert_eq!(level, 1);
        assert_eq!(harness.sent_of::<GCGBasicDataNotify>().len(), 1);
        let sys = harness.world.get::<GcgDeckSystem>(harness.player);
        assert!(sys.is_none_or(|sys| sys.decks.is_empty()));

        harness.open(DECK_SYSTEM_OPEN_STATE);
        let sys = harness.world.get::<GcgDeckSystem>(harness.player).unwrap();
        assert_eq!(sys.current, Some(DeckSlot(1)));
        assert_eq!(sys.owned(GcgCardId(101)), 2);
        assert_eq!(slots(&harness), [1, 2]);
        let notified = harness.sent_of::<GCGDSDataNotify>();
        assert_eq!(notified.len(), 1);
        assert_eq!(notified[0].unlock_deck_id_list, [1, 2]);
    }

    #[test]
    fn a_deck_save_before_3304_is_refused_and_the_initial_deck_still_comes() {
        let mut harness = Harness::new();
        unlock_slots(&mut harness.world, harness.player);
        let save = open_shen_proto::game::GCGDSDeckSaveReq { deck_id: 1, ..Default::default() };

        let ctx = harness.ctx(5);
        let refused = deck::on_deck_save(&mut harness.world, &ctx, save);

        assert_eq!(Retcode(refused.retcode), Retcode::OPEN_STATE_NOT_OPEN);
        harness.open(DECK_SYSTEM_OPEN_STATE);
        let sys = harness.world.get::<GcgDeckSystem>(harness.player).unwrap();
        assert_eq!(sys.current, Some(DeckSlot(1)));
        assert_eq!(sys.decks[&DeckSlot(1)].characters.len(), 2);
    }

    #[test]
    fn item_146_before_the_level_opens_adds_no_exp_and_sends_nothing() {
        let mut harness = Harness::new();

        harness.give(progress::GCG_EXP, 400);

        let progress = harness.world.get::<GcgProgress>(harness.player);
        assert!(progress.is_none_or(|progress| (progress.level, progress.exp) == (0, 0)));
        assert!(harness.sent_of::<GCGGrowthLevelNotify>().is_empty());
    }

    #[test]
    fn obtaining_item_146_adds_its_count_as_exp() {
        let mut harness = Harness::new();
        harness.open(LEVEL_OPEN_STATE);
        harness.sent();

        harness.give(progress::GCG_EXP, 400);

        let progress = harness.world.get::<GcgProgress>(harness.player).unwrap();
        assert_eq!((progress.level, progress.exp), (2, 100));
        let sent = harness.sent();
        let grown: Vec<_> = sent
            .iter()
            .cloned()
            .filter_map(|packet| GCGGrowthLevelNotify::try_from(packet).ok())
            .collect();
        assert_eq!(grown.len(), 1);
        assert_eq!((grown[0].level, grown[0].exp), (2, 100));
        assert_eq!(slots(&harness), [1, 2, 3]);
        let unlocked = sent
            .into_iter()
            .filter_map(|packet| GCGDSDataNotify::try_from(packet).ok())
            .next_back()
            .unwrap();
        assert_eq!(unlocked.unlock_deck_id_list, [1, 2, 3]);
    }
}
