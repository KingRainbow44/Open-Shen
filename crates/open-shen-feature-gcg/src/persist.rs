//! The nine `feature-gcg/*` save parts, where `GcgDuelLink` is never saved.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::GCGLevelType;
use open_shen_protobuf::Message;
use open_shen_types::UnixMillis;

use crate::activity::pick::GcgPickLink;
use crate::model::{
    ArenaDeck, ArenaHistory, ArenaRun, BusinessType, ChallengeId, Deck, DeckSlot, GameId,
    GcgActiveDuel, GcgArena, GcgCardId, GcgChallenges, GcgDeckSystem, GcgPreLevel, GcgProgress,
    GcgPve, GcgTavern, MatchRecord, OwnedCard, PveBest, PveChoice, PveDuel, TavernScene, WeekGuest,
    WeekState,
};
use crate::proto::{
    GcgActiveDuelCompBin, GcgArenaCompBin, GcgArenaDeckBin, GcgArenaHistoryBin, GcgArenaRunBin,
    GcgBossBin, GcgCardBin, GcgChallengeCompBin, GcgDeckBin, GcgDeckSystemCompBin, GcgGuideBin,
    GcgLevelBin, GcgMatchRecordBin, GcgPickLinkCompBin, GcgPreLevelCompBin, GcgProgressCompBin,
    GcgPveCompBin, GcgPveInfiniteBestBin, GcgPveLevelBin, GcgPveRunBin, GcgTavernCharacterBin,
    GcgTavernCompBin, GcgTavernRegularBin, GcgTavernSceneBin, GcgWeekChallengeBin, GcgWeekGuestBin,
};

macro_rules! part {
    ($name:ident, $tag:literal, $component:ty, $bin:ty, $to:ident, $from:ident) => {
        pub const $name: PersistEntry = PersistEntry {
            tag: $tag,
            scope: PersistScope::Player,
            schema: SchemaVersion(1),
            steps: &[],
            changed: changed_on_root::<$component>,
            save: |cx, out| {
                if let Some(part) = cx.root().get::<$component>() {
                    $to(part).encode(out);
                }
                Ok(())
            },
            load: |cx, bytes| {
                // Empty for a part never saved, or one whose component was removed.
                if bytes.is_empty() {
                    return Ok(());
                }
                let root = cx.root();
                let part = $from(<$bin>::decode(bytes)?);
                cx.world().entity_mut(root).insert(part);
                Ok(())
            },
        };
    };
}

part!(
    DECK_SYSTEM,
    "feature-gcg/deck-system",
    GcgDeckSystem,
    GcgDeckSystemCompBin,
    deck_system_bin,
    deck_system
);
part!(
    PROGRESS,
    "feature-gcg/progress",
    GcgProgress,
    GcgProgressCompBin,
    progress_bin,
    progress
);
part!(
    CHALLENGES,
    "feature-gcg/challenges",
    GcgChallenges,
    GcgChallengeCompBin,
    challenges_bin,
    challenges
);
part!(
    TAVERN,
    "feature-gcg/tavern",
    GcgTavern,
    GcgTavernCompBin,
    tavern_bin,
    tavern
);
part!(
    ACTIVE_DUEL,
    "feature-gcg/active-duel",
    GcgActiveDuel,
    GcgActiveDuelCompBin,
    active_duel_bin,
    active_duel
);
part!(
    ARENA,
    "feature-gcg/arena",
    GcgArena,
    GcgArenaCompBin,
    arena_bin,
    arena
);

part!(PVE, "feature-gcg/pve", GcgPve, GcgPveCompBin, pve_bin, pve);
part!(
    PICK_LINK,
    "feature-gcg/pick-link",
    GcgPickLink,
    GcgPickLinkCompBin,
    pick_link_bin,
    pick_link
);
part!(
    PRE_LEVEL,
    "feature-gcg/pre-level",
    GcgPreLevel,
    GcgPreLevelCompBin,
    pre_level_bin,
    pre_level
);

fn deck_system_bin(sys: &GcgDeckSystem) -> GcgDeckSystemCompBin {
    let cards = sys.cards.iter().map(|(id, owned)| GcgCardBin {
        card_id: id.0,
        num: owned.count,
        unlocked_faces: owned.faces.iter().copied().collect(),
        face: owned.face,
        proficiency: owned.proficiency,
        proficiency_rewards_taken: owned.proficiency_rewards.iter().copied().collect(),
        ..GcgCardBin::default()
    });
    let decks = sys.decks.iter().map(|(slot, deck)| GcgDeckBin {
        deck_id: slot.0,
        name: deck.name.clone(),
        character_cards: ids(&deck.characters),
        cards: ids(&deck.cards),
        card_back_id: deck.card_back,
        field_id: deck.field,
        create_time_ms: deck.created_at.0,
        save_time_ms: deck.saved_at.0,
        ..GcgDeckBin::default()
    });

    GcgDeckSystemCompBin {
        cards: cards.collect(),
        decks: decks.collect(),
        cur_deck_id: sys.current.map_or(0, |slot| slot.0),
        unlocked_deck_ids: sys.unlocked_slots.iter().map(|slot| slot.0).collect(),
        card_back_ids: sys.card_backs.iter().copied().collect(),
        field_ids: sys.fields.iter().copied().collect(),
        ..GcgDeckSystemCompBin::default()
    }
}

fn ids(cards: &[GcgCardId]) -> Vec<u32> {
    cards.iter().map(|card| card.0).collect()
}

fn cards(ids: Vec<u32>) -> Vec<GcgCardId> {
    ids.into_iter().map(GcgCardId).collect()
}

fn deck_system(bin: GcgDeckSystemCompBin) -> GcgDeckSystem {
    let owned = bin.cards.into_iter().map(|card| {
        let owned = OwnedCard {
            count: card.num,
            faces: card.unlocked_faces.into_iter().collect(),
            face: card.face,
            proficiency: card.proficiency,
            proficiency_rewards: card.proficiency_rewards_taken.into_iter().collect(),
        };
        (GcgCardId(card.card_id), owned)
    });

    let decks = bin.decks.into_iter().map(|deck| {
        let slot = DeckSlot(deck.deck_id);
        let deck = Deck {
            name: deck.name,
            characters: cards(deck.character_cards),
            cards: cards(deck.cards),
            card_back: deck.card_back_id,
            field: deck.field_id,
            created_at: UnixMillis(deck.create_time_ms),
            saved_at: UnixMillis(deck.save_time_ms),
        };

        (slot, deck)
    });

    GcgDeckSystem {
        cards: owned.collect(),
        decks: decks.collect(),
        current: (bin.cur_deck_id != 0).then_some(DeckSlot(bin.cur_deck_id)),
        unlocked_slots: bin.unlocked_deck_ids.into_iter().map(DeckSlot).collect(),
        card_backs: bin.card_back_ids.into_iter().collect(),
        fields: bin.field_ids.into_iter().collect(),
    }
}

fn progress_bin(progress: &GcgProgress) -> GcgProgressCompBin {
    let matches = progress
        .matches
        .iter()
        .map(|(&match_id, record)| GcgMatchRecordBin {
            match_id,
            refuse_count: record.refuse_count,
            punish_end_ms: record.punish_end.0,
            ..GcgMatchRecordBin::default()
        });

    GcgProgressCompBin {
        level: progress.level,
        exp: progress.exp,
        level_rewards_taken: progress.level_rewards.iter().copied().collect(),
        matches: matches.collect(),
        ban_match_until_ms: progress.ban_match_until.0,
        ban_invite_until_ms: progress.ban_invite_until.0,
        ..GcgProgressCompBin::default()
    }
}

fn progress(bin: GcgProgressCompBin) -> GcgProgress {
    let matches = bin.matches.into_iter().map(|record| {
        let kept = MatchRecord {
            refuse_count: record.refuse_count,
            punish_end: UnixMillis(record.punish_end_ms),
        };
        (record.match_id, kept)
    });

    GcgProgress {
        level: bin.level,
        exp: bin.exp,
        level_rewards: bin.level_rewards_taken.into_iter().collect(),
        matches: matches.collect(),
        ban_match_until: UnixMillis(bin.ban_match_until_ms),
        ban_invite_until: UnixMillis(bin.ban_invite_until_ms),
    }
}

fn levels(levels: &BTreeSet<GameId>) -> Vec<u32> {
    levels.iter().map(|level| level.0).collect()
}

fn game_ids(ids: Vec<u32>) -> BTreeSet<GameId> {
    ids.into_iter().map(GameId).collect()
}

fn challenges_bin(ch: &GcgChallenges) -> GcgChallengeCompBin {
    let finished = ch.finished.iter().map(|(level, done)| GcgLevelBin {
        level_id: level.0,
        finished_challenges: done.iter().map(|id| id.0).collect(),
        ..GcgLevelBin::default()
    });
    let bosses = ch
        .boss_unlocked
        .iter()
        .map(|(&boss_id, unlocked)| GcgBossBin {
            boss_id,
            unlocked_levels: levels(unlocked),
            ..GcgBossBin::default()
        });
    let guides = ch
        .guide_progress
        .iter()
        .map(|(&group_id, &progress)| GcgGuideBin { group_id, progress, ..GcgGuideBin::default() });

    GcgChallengeCompBin {
        levels: finished.collect(),
        won_levels: levels(&ch.won),
        unlocked_world_levels: ch.world_unlocked.iter().copied().collect(),
        bosses: bosses.collect(),
        guides: guides.collect(),
        ..GcgChallengeCompBin::default()
    }
}

fn challenges(bin: GcgChallengeCompBin) -> GcgChallenges {
    let finished = bin.levels.into_iter().map(|level| {
        let done = level.finished_challenges.into_iter().map(ChallengeId);
        (GameId(level.level_id), done.collect())
    });
    let bosses = bin
        .bosses
        .into_iter()
        .map(|boss| (boss.boss_id, game_ids(boss.unlocked_levels)));

    GcgChallenges {
        finished: finished.collect(),
        won: game_ids(bin.won_levels),
        world_unlocked: bin.unlocked_world_levels.into_iter().collect(),
        boss_unlocked: bosses.collect(),
        guide_progress: bin
            .guides
            .into_iter()
            .map(|guide| (guide.group_id, guide.progress))
            .collect(),
    }
}

fn tavern_bin(tavern: &GcgTavern) -> GcgTavernCompBin {
    let characters =
        tavern
            .characters
            .iter()
            .map(|(&character_id, unlocked)| GcgTavernCharacterBin {
                character_id,
                unlocked_levels: levels(unlocked),
                ..GcgTavernCharacterBin::default()
            });

    GcgTavernCompBin {
        characters: characters.collect(),
        last_duel_won: tavern.last_duel_won,
        week: week_bin(&tavern.week),
        scene: scene_bin(&tavern.scene),
        ..GcgTavernCompBin::default()
    }
}

fn tavern(bin: GcgTavernCompBin) -> GcgTavern {
    let characters = bin
        .characters
        .into_iter()
        .map(|character| (character.character_id, game_ids(character.unlocked_levels)));

    GcgTavern {
        characters: characters.collect(),
        last_duel_won: bin.last_duel_won,
        week: bin.week.map(week).unwrap_or_default(),
        scene: bin.scene.map(scene).unwrap_or_default(),
    }
}

/// `None` for a tavern never seated, so its tavern part keeps its old bytes.
fn scene_bin(scene: &TavernScene) -> Option<GcgTavernSceneBin> {
    if *scene == TavernScene::default() {
        return None;
    }
    let regulars = scene
        .regulars
        .iter()
        .map(|(&npc_id, &scene_point_id)| GcgTavernRegularBin {
            npc_id,
            scene_point_id,
            ..GcgTavernRegularBin::default()
        });

    Some(GcgTavernSceneBin {
        distribution_id: scene.distribution_id,
        regulars: regulars.collect(),
        ..GcgTavernSceneBin::default()
    })
}

fn scene(bin: GcgTavernSceneBin) -> TavernScene {
    let regulars = bin
        .regulars
        .into_iter()
        .map(|regular| (regular.npc_id, regular.scene_point_id));
    TavernScene {
        distribution_id: bin.distribution_id,
        regulars: regulars.collect(),
    }
}

/// `None` for a week never refreshed, so its tavern part keeps its old bytes.
fn week_bin(week: &WeekState) -> Option<GcgWeekChallengeBin> {
    if *week == WeekState::default() {
        return None;
    }
    let guests = week.guests.iter().map(|guest| GcgWeekGuestBin {
        id: guest.id,
        level_id: guest.level_id.0,
        unlocked: guest.unlocked,
        finished_at_ms: guest.finished_at.0,
        scene_point_id: guest.scene_point,
        ..GcgWeekGuestBin::default()
    });

    Some(GcgWeekChallengeBin {
        refreshed_at_ms: week.refreshed_at.0,
        refresh_level: week.refresh_level,
        guests: guests.collect(),
        ..GcgWeekChallengeBin::default()
    })
}

fn week(bin: GcgWeekChallengeBin) -> WeekState {
    let guests = bin.guests.into_iter().map(|guest| WeekGuest {
        id: guest.id,
        level_id: GameId(guest.level_id),
        unlocked: guest.unlocked,
        finished_at: UnixMillis(guest.finished_at_ms),
        scene_point: guest.scene_point_id,
    });
    WeekState {
        refreshed_at: UnixMillis(bin.refreshed_at_ms),
        refresh_level: bin.refresh_level,
        guests: guests.collect(),
    }
}

fn active_duel_bin(duel: &GcgActiveDuel) -> GcgActiveDuelCompBin {
    GcgActiveDuelCompBin {
        duel_id: duel.duel_id,
        verify_code: duel.verify_code,
        business_type: u32::try_from(duel.business.wire().0).unwrap_or_default(),
        game_id: duel.game_id.0,
        custom_params: duel.custom_params.clone(),
        ..GcgActiveDuelCompBin::default()
    }
}

/// An unknown business type loads as `Other`.
///
/// The settle still names the real one.
fn active_duel(bin: GcgActiveDuelCompBin) -> GcgActiveDuel {
    GcgActiveDuel {
        duel_id: bin.duel_id,
        verify_code: bin.verify_code,
        business: BusinessType::from_wire(bin.business_type).unwrap_or(BusinessType::Other),
        game_id: GameId(bin.game_id),
        custom_params: bin.custom_params,
    }
}

fn pick_link_bin(link: &GcgPickLink) -> GcgPickLinkCompBin {
    GcgPickLinkCompBin { draft_id: link.0, ..GcgPickLinkCompBin::default() }
}

fn pick_link(bin: GcgPickLinkCompBin) -> GcgPickLink {
    GcgPickLink(bin.draft_id)
}

fn pre_level_bin(level: &GcgPreLevel) -> GcgPreLevelCompBin {
    GcgPreLevelCompBin {
        level_type: level.level_type.0,
        level_id: level.level_id.0,
        config_id: level.config_id,
        ..GcgPreLevelCompBin::default()
    }
}

fn pre_level(bin: GcgPreLevelCompBin) -> GcgPreLevel {
    GcgPreLevel {
        level_type: GCGLevelType(bin.level_type),
        level_id: GameId(bin.level_id),
        config_id: bin.config_id,
    }
}

fn arena_bin(arena: &GcgArena) -> GcgArenaCompBin {
    GcgArenaCompBin {
        schedule_id: arena.schedule_id,
        deck: arena.deck.as_ref().map(arena_deck_bin),
        is_in_challenge: arena.in_challenge,
        win_count: arena.wins,
        fail_count: arena.fails,
        best_win_count: arena.best_wins,
        runs: arena.runs.iter().map(arena_run_bin).collect(),
        history: arena.history.iter().map(arena_history_bin).collect(),
        ..GcgArenaCompBin::default()
    }
}

fn arena_deck_bin(deck: &ArenaDeck) -> GcgArenaDeckBin {
    GcgArenaDeckBin {
        name: deck.name.clone(),
        character_cards: ids(&deck.characters),
        cards: ids(&deck.cards),
        ..GcgArenaDeckBin::default()
    }
}

fn arena_run_bin(run: &ArenaRun) -> GcgArenaRunBin {
    GcgArenaRunBin {
        deck: Some(arena_deck_bin(&run.deck)),
        win_count: run.wins,
        ..GcgArenaRunBin::default()
    }
}

fn arena_history_bin(past: &ArenaHistory) -> GcgArenaHistoryBin {
    GcgArenaHistoryBin {
        schedule_id: past.schedule_id,
        best_win_count: past.best_wins,
        runs: past.runs.iter().map(arena_run_bin).collect(),
        ..GcgArenaHistoryBin::default()
    }
}

fn arena(bin: GcgArenaCompBin) -> GcgArena {
    GcgArena {
        schedule_id: bin.schedule_id,
        deck: bin.deck.map(arena_deck),
        in_challenge: bin.is_in_challenge,
        wins: bin.win_count,
        fails: bin.fail_count,
        best_wins: bin.best_win_count,
        runs: bin.runs.into_iter().map(arena_run).collect(),
        history: bin.history.into_iter().map(arena_history).collect(),
    }
}

fn arena_deck(bin: GcgArenaDeckBin) -> ArenaDeck {
    ArenaDeck {
        name: bin.name,
        characters: cards(bin.character_cards),
        cards: cards(bin.cards),
    }
}

fn arena_run(bin: GcgArenaRunBin) -> ArenaRun {
    ArenaRun {
        deck: bin.deck.map(arena_deck).unwrap_or_default(),
        wins: bin.win_count,
    }
}

fn arena_history(bin: GcgArenaHistoryBin) -> ArenaHistory {
    ArenaHistory {
        schedule_id: bin.schedule_id,
        best_wins: bin.best_win_count,
        runs: bin.runs.into_iter().map(arena_run).collect(),
    }
}

fn pve_bin(pve: &GcgPve) -> GcgPveCompBin {
    let levels = pve.bests.iter().map(|(level_id, best)| GcgPveLevelBin {
        level_id: *level_id,
        max_score: best.max_score,
        game_id: best.game_id.0,
        affixes: best.affixes.clone(),
        ..GcgPveLevelBin::default()
    });
    let running = pve.running.as_ref().map(|duel| GcgPveRunBin {
        duel_id: duel.duel_id,
        level_id: duel.choice.level_id,
        affixes: duel.choice.affixes.clone(),
        ..GcgPveRunBin::default()
    });
    let infinite_bests =
        pve.infinite_bests
            .iter()
            .map(|(&stage_id, &max_score)| GcgPveInfiniteBestBin {
                stage_id,
                max_score,
                ..GcgPveInfiniteBestBin::default()
            });

    GcgPveCompBin {
        levels: levels.collect(),
        running,
        infinite_bests: infinite_bests.collect(),
        puzzles_won: pve.puzzles_won.iter().copied().collect(),
        ..GcgPveCompBin::default()
    }
}

fn pve(bin: GcgPveCompBin) -> GcgPve {
    let bests = bin.levels.into_iter().map(|level| {
        let best = PveBest {
            max_score: level.max_score,
            game_id: GameId(level.game_id),
            affixes: level.affixes,
        };
        (level.level_id, best)
    });

    let running = bin.running.map(|run| PveDuel {
        duel_id: run.duel_id,
        choice: PveChoice { level_id: run.level_id, affixes: run.affixes },
    });

    let infinite_bests = bin
        .infinite_bests
        .into_iter()
        .map(|best| (best.stage_id, best.max_score));

    GcgPve {
        bests: bests.collect(),
        running,
        infinite_bests: infinite_bests.collect(),
        puzzles_won: bin.puzzles_won.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::testing::Harness;

    fn round_trip<C, B>(part: &C, to: fn(&C) -> B, from: fn(B) -> C, golden: &[u8])
    where
        C: PartialEq + std::fmt::Debug,
        B: Message + Default,
    {
        let bytes = to(part).encode_to_vec();
        assert_eq!(bytes, golden);
        assert_eq!(&from(B::decode(golden).unwrap()), part);
    }

    #[test]
    fn every_gcg_save_message_encoding_matches_the_golden_bytes() {
        let card = OwnedCard { count: 1, ..OwnedCard::default() };
        let deck = Deck {
            name: "a".into(),
            characters: vec![GcgCardId(1301)],
            created_at: UnixMillis(1000),
            ..Deck::default()
        };

        let sys = GcgDeckSystem {
            cards: BTreeMap::from([(GcgCardId(1301), card)]),
            decks: BTreeMap::from([(DeckSlot(1), deck)]),
            current: Some(DeckSlot(1)),
            unlocked_slots: BTreeSet::from([DeckSlot(1)]),
            ..GcgDeckSystem::default()
        };

        round_trip(
            &sys,
            deck_system_bin,
            deck_system,
            &[
                0x0A, 0x05, 0x08, 0x95, 0x0A, 0x10, 0x01, 0x12, 0x0C, 0x08, 0x01, 0x12, 0x01, 0x61,
                0x1A, 0x02, 0x95, 0x0A, 0x38, 0xE8, 0x07, 0x18, 0x01, 0x22, 0x01, 0x01,
            ],
        );

        let record = MatchRecord { refuse_count: 1, punish_end: UnixMillis(0) };
        let progress_part = GcgProgress {
            level: 2,
            exp: 5,
            level_rewards: BTreeSet::from([1]),
            matches: BTreeMap::from([(1, record)]),
            ban_match_until: UnixMillis(0),
            ban_invite_until: UnixMillis(0),
        };

        let golden = [
            0x08, 0x02, 0x10, 0x05, 0x1A, 0x01, 0x01, 0x22, 0x04, 0x08, 0x01, 0x10, 0x01,
        ];
        round_trip(&progress_part, progress_bin, progress, &golden);

        let ch = GcgChallenges {
            finished: BTreeMap::from([(GameId(5), BTreeSet::from([ChallengeId(1)]))]),
            won: BTreeSet::from([GameId(5)]),
            boss_unlocked: BTreeMap::from([(2, BTreeSet::from([GameId(7)]))]),
            ..GcgChallenges::default()
        };

        let golden = [
            0x0A, 0x05, 0x08, 0x05, 0x12, 0x01, 0x01, 0x12, 0x01, 0x05, 0x22, 0x05, 0x08, 0x02,
            0x12, 0x01, 0x07,
        ];
        round_trip(&ch, challenges_bin, challenges, &golden);

        let tavern_part = GcgTavern {
            characters: BTreeMap::from([(3, BTreeSet::from([GameId(8)]))]),
            last_duel_won: true,
            ..GcgTavern::default()
        };

        let golden = [0x0A, 0x05, 0x08, 0x03, 0x12, 0x01, 0x08, 0x10, 0x01];
        round_trip(&tavern_part, tavern_bin, tavern, &golden);

        let guest = WeekGuest {
            id: 201,
            level_id: GameId(2011),
            unlocked: true,
            finished_at: UnixMillis(2000),
            scene_point: 0,
        };

        let week_part = GcgTavern {
            week: WeekState {
                refreshed_at: UnixMillis(1000),
                refresh_level: 3,
                guests: vec![guest],
            },
            ..GcgTavern::default()
        };

        let golden = [
            0x1A, 0x12, 0x08, 0xE8, 0x07, 0x10, 0x03, 0x1A, 0x0B, 0x08, 0xC9, 0x01, 0x10, 0xDB,
            0x0F, 0x18, 0x01, 0x20, 0xD0, 0x0F,
        ];
        round_trip(&week_part, tavern_bin, tavern, &golden);

        let seated = WeekGuest { scene_point: 111, ..WeekGuest::new(202) };
        let scene_part = GcgTavern {
            week: WeekState { guests: vec![seated], ..WeekState::default() },
            scene: TavernScene {
                distribution_id: 2,
                regulars: BTreeMap::from([(1, 101)]),
            },
            ..GcgTavern::default()
        };

        let golden = [
            0x1A, 0x07, 0x1A, 0x05, 0x08, 0xCA, 0x01, 0x28, 0x6F, 0x22, 0x08, 0x08, 0x02, 0x12,
            0x04, 0x08, 0x01, 0x10, 0x65,
        ];
        round_trip(&scene_part, tavern_bin, tavern, &golden);

        let duel = GcgActiveDuel {
            duel_id: 3,
            verify_code: 4,
            business: BusinessType::WorldChallenge,
            game_id: GameId(11002),
            custom_params: vec![1],
        };

        let golden = [
            0x08, 0x03, 0x10, 0x04, 0x18, 0x06, 0x20, 0xFA, 0x55, 0x2A, 0x01, 0x01,
        ];
        round_trip(&duel, active_duel_bin, active_duel, &golden);
    }

    #[test]
    fn the_pick_link_part_encoding_matches_the_golden_bytes() {
        round_trip(&GcgPickLink(9), pick_link_bin, pick_link, &[0x08, 0x09]);
    }

    #[test]
    fn the_pre_level_part_encoding_matches_the_golden_bytes() {
        let level = GcgPreLevel {
            level_type: GCGLevelType::GUIDE_GROUP,
            level_id: GameId(300),
            config_id: 5,
        };

        let golden = [0x08, 0x08, 0x10, 0xAC, 0x02, 0x18, 0x05];
        round_trip(&level, pre_level_bin, pre_level, &golden);
    }

    #[test]
    fn the_arena_part_encoding_matches_the_golden_bytes() {
        let deck = ArenaDeck {
            name: "a".into(),
            characters: vec![GcgCardId(1301)],
            cards: vec![GcgCardId(311)],
        };

        let run = ArenaRun {
            deck: ArenaDeck {
                characters: vec![GcgCardId(1301)],
                ..ArenaDeck::default()
            },
            wins: 4,
        };

        let past = ArenaHistory { schedule_id: 6, best_wins: 1, runs: Vec::new() };
        let part = GcgArena {
            schedule_id: 7,
            deck: Some(deck),
            in_challenge: true,
            wins: 2,
            fails: 1,
            best_wins: 4,
            runs: vec![run],
            history: vec![past],
        };

        let golden = [
            0x08, 0x07, 0x12, 0x0B, 0x0A, 0x01, 0x61, 0x12, 0x02, 0x95, 0x0A, 0x1A, 0x02, 0xB7,
            0x02, 0x18, 0x01, 0x20, 0x02, 0x28, 0x01, 0x30, 0x04, 0x3A, 0x08, 0x0A, 0x04, 0x12,
            0x02, 0x95, 0x0A, 0x10, 0x04, 0x42, 0x04, 0x08, 0x06, 0x10, 0x01,
        ];
        round_trip(&part, arena_bin, arena, &golden);
    }

    #[test]
    fn the_pve_part_encoding_matches_the_golden_bytes() {
        let running = PveDuel {
            duel_id: 5,
            choice: PveChoice { level_id: 1001, affixes: vec![101, 0] },
        };

        let best = PveBest {
            max_score: 3500,
            game_id: GameId(60112),
            affixes: vec![102, 100_121],
        };

        let part = GcgPve {
            bests: BTreeMap::from([(1001, best)]),
            running: Some(running),
            ..GcgPve::default()
        };

        let golden = [
            0x0A, 0x10, 0x08, 0xE9, 0x07, 0x10, 0xAC, 0x1B, 0x18, 0xD0, 0xD5, 0x03, 0x22, 0x04,
            0x66, 0x99, 0x8E, 0x06, 0x12, 0x09, 0x08, 0x05, 0x10, 0xE9, 0x07, 0x1A, 0x02, 0x65,
            0x00,
        ];
        round_trip(&part, pve_bin, pve, &golden);
    }

    #[test]
    fn the_pve_part_keeps_endless_swarm_bests_and_won_puzzles_in_its_golden_bytes() {
        let part = GcgPve {
            infinite_bests: BTreeMap::from([(1001, 2300)]),
            puzzles_won: [1002, 1011].into(),
            ..GcgPve::default()
        };

        let golden = [
            0x1A, 0x06, 0x08, 0xE9, 0x07, 0x10, 0xFC, 0x11, 0x22, 0x04, 0xEA, 0x07, 0xF3, 0x07,
        ];
        round_trip(&part, pve_bin, pve, &golden);
    }

    #[test]
    fn a_player_without_saved_card_game_parts_loads_none_of_them() {
        let harness = Harness::new();
        let player = harness.world.entity(harness.player);

        assert!(!player.contains::<GcgActiveDuel>());
        assert!(!player.contains::<GcgDeckSystem>());
        assert!(!player.contains::<GcgProgress>());
    }
}
