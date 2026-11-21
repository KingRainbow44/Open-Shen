//! The login data burst, in the official `PlayerGCGComp::notifyAllData` order.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GCGBossChallengeData, GCGDSCardData, GCGDSDataNotify, GCGDSDeckData, GCGGameBriefData,
    GCGGameBriefDataNotify, GCGLevelChallengeNotify, GCGLevelData, GCGTCTavernChallengeData,
    GCGTCTavernChallengeDataNotify,
};
use open_shen_resources::GcgTables;

use crate::deck::{self, DeckLimits};
use crate::model::{
    GcgActiveDuel, GcgCardId, GcgChallenges, GcgDeckSystem, GcgProgress, GcgTavern,
};
use crate::progress;

/// The official GCG component's slot, after the open state notify.
pub const RANK: LoginRank = LoginRank(6800);

/// A face row id is its card id times 100 plus the face type.
pub fn face_type(face_id: u32) -> u32 {
    face_id % 100
}

pub fn face_id(card: GcgCardId, face_type: u32) -> u32 {
    if face_type == 0 {
        0
    } else {
        card.0 * 100 + face_type
    }
}

pub(crate) fn notify_all(world: &mut World, player: Entity) {
    crate::open_if_due(world, player);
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
    let active = entity.get::<GcgActiveDuel>().cloned();

    let to = || Recipient::Player(uid);
    send(world, to(), progress::basic_notify(&progress));
    send(world, to(), level_challenge_notify(&ch));
    send(world, to(), ds_data_notify(&sys, data.gcg(), &limits));
    send(world, to(), tavern_notify(&tavern));
    if let Some(active) = active {
        send(world, to(), brief_notify(&active));
    }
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
        .map(|(id, levels)| GCGBossChallengeData {
            unlock_level_id_list: levels.iter().map(|level| level.0).collect(),
            id: *id,
            ..GCGBossChallengeData::default()
        });

    GCGLevelChallengeNotify {
        unlock_boss_challenge_list: bosses.collect(),
        level_list: levels.collect(),
        unlock_world_challenge_list: ch.world_unlocked.iter().copied().collect(),
        ..GCGLevelChallengeNotify::default()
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
        unlock_face_type_list: owned.faces.iter().map(|face| face_type(*face)).collect(),
        proficiency_reward_taken_idx_list: owned.proficiency_rewards.iter().copied().collect(),
        card_id: id.0,
        proficiency: owned.proficiency,
        num: owned.count,
        face_type: face_type(owned.face),
        ..GCGDSCardData::default()
    });

    GCGDSDataNotify {
        deck_list: decks.collect(),
        unlock_field_id_list: sys.fields.iter().copied().collect(),
        unlock_deck_id_list: sys.unlocked_slots.iter().map(|slot| slot.0).collect(),
        card_list: cards.collect(),
        unlock_card_back_id_list: sys.card_backs.iter().copied().collect(),
        cur_deck_id: sys.current.map_or(0, |slot| slot.0),
        ..GCGDSDataNotify::default()
    }
}

fn tavern_notify(tavern: &GcgTavern) -> GCGTCTavernChallengeDataNotify {
    let characters = tavern
        .characters
        .iter()
        .map(|(id, levels)| GCGTCTavernChallengeData {
            unlock_level_id_list: levels.iter().map(|level| level.0).collect(),
            character_id: *id,
            ..GCGTCTavernChallengeData::default()
        });

    GCGTCTavernChallengeDataNotify {
        tavern_challenge_list: characters.collect(),
        ..GCGTCTavernChallengeDataNotify::default()
    }
}

/// A relog mid-duel; multi fills the player briefs once the client asks to go back.
fn brief_notify(active: &GcgActiveDuel) -> GCGGameBriefDataNotify {
    let brief = GCGGameBriefData {
        game_uid: active.duel_id,
        verify_code: active.verify_code,
        business_type: active.business.wire(),
        game_id: active.game_id.0,
        ..GCGGameBriefData::default()
    };

    GCGGameBriefDataNotify {
        gcg_brief_data: Some(brief),
        is_new_game: false,
        ..GCGGameBriefDataNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_type_round_trips_through_its_row_id() {
        assert_eq!(face_type(130101), 1);
        assert_eq!(face_id(GcgCardId(1301), 1), 130101);
        assert_eq!(face_id(GcgCardId(1301), 0), 0);
        assert_eq!(face_type(0), 0);
    }
}
