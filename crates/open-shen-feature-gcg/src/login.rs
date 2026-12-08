//! The login data burst, sent in a fixed order.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GCGBossChallengeData, GCGDSCardData, GCGDSDataNotify, GCGDSDeckData, GCGLevelChallengeNotify,
    GCGLevelData, GCGTCTavernChallengeDataNotify,
};
use open_shen_resources::GcgTables;

use crate::challenge::unlock;
use crate::deck::{self, DeckLimits};
use crate::model::{GameId, GcgChallenges, GcgDeckSystem, GcgProgress, GcgTavern};
use crate::{progress, pvp::arena, tavern};

/// The card game's slot in the login burst, after the open state notify.
pub const RANK: LoginRank = LoginRank(6800);

/// Id 0 is the default card back and field, listed after the owned ones.
const DEFAULT_APPEARANCE: u32 = 0;

pub(crate) fn notify_all(world: &mut World, player: Entity) {
    crate::open_level_if_due(world, player);
    crate::open_if_due(world, player);
    crate::unlock_slots(world, player);
    tavern::on_login(world, player);
    unlock::on_login(world, player);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let entity = world.entity(player);
    let progress = entity.get::<GcgProgress>().cloned().unwrap_or_default();
    let ch = entity.get::<GcgChallenges>().cloned().unwrap_or_default();
    let sys = entity.get::<GcgDeckSystem>().cloned().unwrap_or_default();
    let tavern = entity.get::<GcgTavern>().cloned().unwrap_or_default();

    let to = || Recipient::Player(uid);
    send(world, to(), progress::basic_notify(&progress));
    send(world, to(), level_challenge_notify(&ch));
    send(world, to(), ds_data_notify(&sys, data.gcg(), &limits));
    send(world, to(), tavern_notify(&tavern));
    crate::tavern::week::on_login(world, player, uid);
    let arena = arena::brief_notify(world, player);
    send(world, to(), arena);
}

fn level_challenge_notify(ch: &GcgChallenges) -> GCGLevelChallengeNotify {
    let levels = ch.finished.iter().map(|(level, finished)| GCGLevelData {
        finished_challenge_id_list: finished.iter().map(|id| id.0).collect(),
        level_id: level.0,
        ..GCGLevelData::default()
    });
    let bosses = ch
        .boss_unlocked
        .iter()
        .map(|(id, levels)| boss_data(*id, levels));

    GCGLevelChallengeNotify {
        unlock_boss_challenge_list: bosses.collect(),
        level_list: levels.collect(),
        unlock_world_challenge_list: ch.world_unlocked.iter().copied().collect(),
        ..GCGLevelChallengeNotify::default()
    }
}

pub(crate) fn boss_data(id: u32, levels: &BTreeSet<GameId>) -> GCGBossChallengeData {
    GCGBossChallengeData {
        unlock_level_id_list: levels.iter().map(|level| level.0).collect(),
        id,
        ..GCGBossChallengeData::default()
    }
}

pub(crate) fn ds_data_notify(
    sys: &GcgDeckSystem,
    tables: &GcgTables,
    limits: &DeckLimits,
) -> GCGDSDataNotify {
    let decks = sys.decks.iter().map(|(slot, deck)| GCGDSDeckData {
        name: deck.name.clone(),
        character_card_list: deck.characters.iter().map(|id| id.0).collect(),
        card_list: deck.cards.iter().map(|id| id.0).collect(),
        card_back_id: deck.card_back,
        is_valid: deck::is_valid(deck, tables, limits),
        field_id: deck.field,
        create_time: deck::secs(deck.created_at),
        id: slot.0,
        ..GCGDSDeckData::default()
    });
    let cards = sys.cards.iter().map(|(id, owned)| GCGDSCardData {
        unlock_face_type_list: owned.faces.iter().copied().collect(),
        proficiency_reward_taken_idx_list: owned.proficiency_rewards.iter().copied().collect(),
        card_id: id.0,
        proficiency: owned.proficiency,
        num: owned.count,
        face_type: owned.face,
        ..GCGDSCardData::default()
    });

    GCGDSDataNotify {
        deck_list: decks.collect(),
        unlock_field_id_list: unlocked_with_default(&sys.fields),
        unlock_deck_id_list: sys.unlocked_slots.iter().map(|slot| slot.0).collect(),
        card_list: cards.collect(),
        unlock_card_back_id_list: unlocked_with_default(&sys.card_backs),
        cur_deck_id: sys.current.map_or(0, |slot| slot.0),
        ..GCGDSDataNotify::default()
    }
}

fn unlocked_with_default(owned: &BTreeSet<u32>) -> Vec<u32> {
    owned.iter().copied().chain([DEFAULT_APPEARANCE]).collect()
}

fn tavern_notify(tavern: &GcgTavern) -> GCGTCTavernChallengeDataNotify {
    let characters = tavern
        .characters
        .iter()
        .map(|(id, levels)| tavern::challenge_data(*id, levels));

    GCGTCTavernChallengeDataNotify {
        tavern_challenge_list: characters.collect(),
        ..GCGTCTavernChallengeDataNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::GCGGameBriefDataNotify;

    use super::*;
    use crate::deck::tests::{limits, tables};
    use crate::model::{BusinessType, GcgActiveDuel};
    use crate::testing::Harness;

    #[test]
    fn the_deck_system_notify_lists_the_default_back_and_field_after_the_owned_ones() {
        let sys = GcgDeckSystem {
            card_backs: BTreeSet::from([2]),
            fields: BTreeSet::from([3]),
            ..GcgDeckSystem::default()
        };

        let notify = ds_data_notify(&sys, &tables(), &limits());

        assert_eq!(notify.unlock_card_back_id_list, [2, 0]);
        assert_eq!(notify.unlock_field_id_list, [3, 0]);
    }

    #[test]
    fn the_login_burst_leaves_the_duel_brief_to_the_scene_entry() {
        let mut harness = Harness::new();
        let player = harness.player;
        let active = GcgActiveDuel {
            duel_id: 5,
            verify_code: 7,
            business: BusinessType::WorldChallenge,
            game_id: GameId(1),
            custom_params: Vec::new(),
        };

        harness.world.entity_mut(player).insert(active);

        notify_all(&mut harness.world, player);

        assert!(harness.sent_of::<GCGGameBriefDataNotify>().is_empty());
    }
}
