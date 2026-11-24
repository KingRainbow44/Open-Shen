//! Tavern characters, official `GCGTavernChallenge`: their unlocks and the invite to the table.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::item::{Cost, check_cost, pay};
use open_shen_proto::game::{
    ActionReasonType, GCGTCInviteReq, GCGTCInviteRsp, GCGTCTavernChallengeData,
    GCGTCTavernChallengeUpdateNotify,
};
use open_shen_resources::{GcgCharacterLevelRow, GcgTables};
use open_shen_types::{ItemCount, ItemId, Retcode, Uid};
use tracing::debug;

use crate::duel::enter_deck;
use crate::model::{GameId, GcgChallenges, GcgProgress, GcgTavern, GcgTavernInvite};
use crate::unlock::{can_start, named_by_finish_cond};

/// Official `OPEN_STATE_GCG_TAVERN_SCENE_BUILDER`.
pub const SCENE_BUILDER_OPEN_STATE: OpenStateId = OpenStateId(3309);
/// Official `OPEN_STATE_GCG_INVITE`.
pub const INVITE_OPEN_STATE: OpenStateId = OpenStateId(3301);

/// Official `tryUnlockLevel`: true when a normal level or the hard level joined `levels`.
pub fn unlock_levels(
    levels: &mut BTreeSet<GameId>,
    row: &GcgCharacterLevelRow,
    gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool,
) -> bool {
    let reached = row
        .normal_level_list
        .iter()
        .filter(|gated| gcg_level >= gated.gcg_level)
        .map(|gated| GameId(gated.level_id));

    let mut grown = false;
    for level in reached.chain([GameId(row.hard_level_id)]) {
        if !levels.contains(&level) && can_start(level) {
            grown |= levels.insert(level);
        }
    }

    grown
}

/// Official `tryUnlockAllCharacter`: each row without `isNeedUnlock` joins once with its levels.
pub fn unlock_free(
    tavern: &mut GcgTavern,
    tables: &GcgTables,
    gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool,
) -> Vec<u32> {
    let mut joined = Vec::new();
    for row in tables.character_levels.iter() {
        if row.is_need_unlock || tavern.characters.contains_key(&row.id) {
            continue;
        }
        let mut levels = BTreeSet::new();
        unlock_levels(&mut levels, row, gcg_level, can_start);
        tavern.characters.insert(row.id, levels);
        joined.push(row.id);
    }

    joined
}

/// Official `tryUnlockAllLevel`: the held characters whose level set grew.
pub fn unlock_all_levels(
    tavern: &mut GcgTavern,
    tables: &GcgTables,
    gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool,
) -> Vec<u32> {
    let mut grown = Vec::new();
    for (id, levels) in &mut tavern.characters {
        let Some(row) = tables.character_levels.get(*id) else {
            continue;
        };
        if unlock_levels(levels, row, gcg_level, can_start) {
            grown.push(*id);
        }
    }

    grown
}

/// Runs `change` on a copy of the player's tavern, kept only when it changed something.
fn update(
    world: &mut World,
    player: Entity,
    change: impl FnOnce(&mut GcgTavern, &GcgTables, u32, &dyn Fn(GameId) -> bool) -> Vec<u32>,
) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    let entity = world.entity(player);
    let progress = entity.get::<GcgProgress>().cloned().unwrap_or_default();
    let ch = entity.get::<GcgChallenges>().cloned().unwrap_or_default();
    let mut tavern = entity.get::<GcgTavern>().cloned().unwrap_or_default();

    let can_start = |level| can_start(&ch, data.gcg(), &progress, level);
    let changed = change(&mut tavern, data.gcg(), progress.level, &can_start);

    if !changed.is_empty() {
        world.entity_mut(player).insert(tavern);
    }

    changed
}

/// `GCGTCTavernChallengeUpdateNotify` per changed character.
fn notify_changed(world: &mut World, player: Entity, uid: Uid, characters: &[u32]) {
    let Some(tavern) = world.get::<GcgTavern>(player) else {
        return;
    };
    let notifies: Vec<GCGTCTavernChallengeUpdateNotify> = characters
        .iter()
        .filter_map(|id| {
            tavern
                .characters
                .get(id)
                .map(|levels| update_notify(*id, levels))
        })
        .collect();

    for notify in notifies {
        send(world, Recipient::Player(uid), notify);
    }
}

fn update_notify(character_id: u32, levels: &BTreeSet<GameId>) -> GCGTCTavernChallengeUpdateNotify {
    GCGTCTavernChallengeUpdateNotify {
        tavern_challenge: Some(challenge_data(character_id, levels)),
        ..GCGTCTavernChallengeUpdateNotify::default()
    }
}

pub(crate) fn challenge_data(
    character_id: u32,
    levels: &BTreeSet<GameId>,
) -> GCGTCTavernChallengeData {
    GCGTCTavernChallengeData {
        unlock_level_id_list: levels.iter().map(|level| level.0).collect(),
        character_id,
        ..GCGTCTavernChallengeData::default()
    }
}

/// Official `GCGTavernChallenge::onLogin`; the login burst right after carries the result.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    update(world, player, |tavern, tables, gcg_level, can_start| {
        let mut changed = unlock_free(tavern, tables, gcg_level, can_start);
        changed.extend(unlock_all_levels(tavern, tables, gcg_level, can_start));
        changed
    });
}

/// Official `GCGTavernChallenge::onGCGLevelUp`.
pub(crate) fn on_level_up(world: &mut World, player: Entity, uid: Uid) {
    let grown = update(world, player, unlock_all_levels);
    notify_changed(world, player, uid, &grown);
}

/// Official `onGCGLevelSettleEvent` for a level a character's `FINISH_LEVEL_CHALLENGE` names.
pub(crate) fn on_win(world: &mut World, player: Entity, uid: Uid, level: GameId) {
    let data = world.resource::<GameData>().0.clone();
    let rows = data.gcg().character_levels.iter();
    let levels: Vec<u32> = rows
        .flat_map(|row| {
            let normal = row.normal_level_list.iter().map(|gated| gated.level_id);
            normal.chain([row.hard_level_id])
        })
        .collect();

    if named_by_finish_cond(data.gcg(), &levels, level) {
        on_level_up(world, player, uid);
    }
}

/// Official `GCGTavernChallenge::invite`; the character sits only once stage 3 places it.
pub(crate) fn on_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGTCInviteReq,
) -> GCGTCInviteRsp {
    let level = GameId(req.level_id);
    let retcode = match invite(world, ctx.player, ctx.uid, req.character_id, level) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => {
            debug!(
                "{} cannot invite character {}: {retcode:?}",
                ctx.uid, req.character_id
            );
            retcode
        }
    };

    GCGTCInviteRsp {
        character_id: req.character_id,
        retcode: retcode.0,
        ..GCGTCInviteRsp::default()
    }
}

/// Official order: the unlock pays before the level and enter checks run.
fn invite(
    world: &mut World,
    player: Entity,
    uid: Uid,
    character_id: u32,
    level_id: GameId,
) -> Result<(), Retcode> {
    for state in [SCENE_BUILDER_OPEN_STATE, INVITE_OPEN_STATE] {
        if !is_open(world, player, state) {
            return Err(Retcode::OPEN_STATE_NOT_OPEN);
        }
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.gcg().character_levels.get(character_id);
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;

    unlock_character(world, player, uid, row)?;
    let tavern = world.get::<GcgTavern>(player);
    let levels = tavern.and_then(|tavern| tavern.characters.get(&character_id));
    if !levels.is_some_and(|levels| levels.contains(&level_id)) {
        return Err(Retcode::GCG_TC_LEVEL_LOCKED);
    }
    enter_deck(world, player, Some(level_id)).map_err(|error| error.retcode())?;

    let invite = GcgTavernInvite {
        character_id,
        level_id,
    };
    world.entity_mut(player).insert(invite);
    Ok(())
}

/// Official `tryUnlockCharacter` with its cost: a held character only reruns its levels.
fn unlock_character(
    world: &mut World,
    player: Entity,
    uid: Uid,
    row: &GcgCharacterLevelRow,
) -> Result<(), Retcode> {
    let held = world
        .get::<GcgTavern>(player)
        .is_some_and(|tavern| tavern.characters.contains_key(&row.id));
    if !held && row.is_need_unlock {
        let line = ItemCount {
            item: ItemId(row.cost_item_id),
            count: row.cost_count,
        };
        let reason = ActionReasonType::GCG_TAVERN_CHALLENGE_UNLOCK_CHARACTER;
        let token = check_cost(world, player, &Cost(vec![line]), reason);
        pay(world, token.map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?);
    }

    let changed = update(world, player, |tavern, _, gcg_level, can_start| {
        let levels = tavern.characters.entry(row.id).or_default();
        let grown = unlock_levels(levels, row, gcg_level, can_start);
        (grown || !held).then_some(row.id).into_iter().collect()
    });
    notify_changed(world, player, uid, &changed);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChallengeId, Deck, DeckSlot, GcgCardId, GcgDeckSystem};
    use crate::testing::{CHARACTER_UNLOCK_ITEM, Harness, UID, gcg_tables, test_pack};
    use open_shen_player_core::item::count;
    use open_shen_resources::{GcgGameRewardRow, GcgGameRow, GcgGatedLevel, GcgLevelCond, Table};

    const FREE: u32 = 4;
    const PAID: u32 = 5;

    fn gated(gcg_level: u32, level_id: u32) -> GcgGatedLevel {
        GcgGatedLevel {
            gcg_level,
            level_id,
        }
    }

    /// Levels 41 and 42 at Invokation 1 and 3, hard level 43.
    fn character(id: u32, is_need_unlock: bool) -> GcgCharacterLevelRow {
        let base = id * 10;
        GcgCharacterLevelRow {
            id,
            normal_level_list: vec![gated(1, base + 1), gated(3, base + 2)],
            hard_level_id: base + 3,
            is_need_unlock,
            cost_item_id: CHARACTER_UNLOCK_ITEM.0,
            cost_count: 1,
            ..GcgCharacterLevelRow::default()
        }
    }

    fn character_tables() -> GcgTables {
        let rows = vec![character(FREE, false), character(PAID, true)];
        GcgTables {
            character_levels: Table::from_rows("characters", rows).unwrap(),
            ..gcg_tables()
        }
    }

    fn ids(levels: &BTreeSet<GameId>) -> Vec<u32> {
        levels.iter().map(|level| level.0).collect()
    }

    #[test]
    fn levels_unlock_at_their_gcg_level_and_the_hard_level_once_it_can_start() {
        let row = character(FREE, false);
        let mut levels = BTreeSet::new();
        let never = |_: GameId| false;
        let always = |_: GameId| true;

        assert!(!unlock_levels(&mut levels, &row, 3, &never));
        assert!(unlock_levels(&mut levels, &row, 1, &always));
        assert_eq!(ids(&levels), [41, 43]);
        assert!(unlock_levels(&mut levels, &row, 3, &always));
        assert_eq!(ids(&levels), [41, 42, 43]);
        assert!(!unlock_levels(&mut levels, &row, 3, &always));
    }

    #[test]
    fn only_free_characters_join_and_each_once() {
        let tables = character_tables();
        let mut tavern = GcgTavern::default();
        let always = |_: GameId| true;

        let joined = unlock_free(&mut tavern, &tables, 1, &always);
        let again = unlock_free(&mut tavern, &tables, 3, &always);

        assert_eq!(joined, [FREE]);
        assert!(again.is_empty());
        assert_eq!(ids(&tavern.characters[&FREE]), [41, 43]);
        assert!(!tavern.characters.contains_key(&PAID));
    }

    #[test]
    fn a_level_up_grows_the_held_characters_only() {
        let tables = character_tables();
        let mut tavern = GcgTavern::default();
        let always = |_: GameId| true;
        unlock_free(&mut tavern, &tables, 1, &always);

        let grown = unlock_all_levels(&mut tavern, &tables, 3, &always);

        assert_eq!(grown, [FREE]);
        assert_eq!(ids(&tavern.characters[&FREE]), [41, 42, 43]);
        assert!(unlock_all_levels(&mut tavern, &tables, 3, &always).is_empty());
    }

    /// The character tables with a game and an open reward row for each of their levels.
    fn invite_harness() -> Harness {
        let mut harness = Harness::new();
        let mut pack = test_pack();
        let levels = [1, 41, 42, 43, 51, 52, 53];
        let games = levels.map(|id| GcgGameRow {
            id,
            ..GcgGameRow::default()
        });
        let rewards = levels.map(|level_id| GcgGameRewardRow {
            level_id,
            ..GcgGameRewardRow::default()
        });
        pack.set_gcg(GcgTables {
            games: Table::from_rows("games", games.to_vec()).unwrap(),
            game_rewards: Table::from_rows("rewards", rewards.to_vec()).unwrap(),
            ..character_tables()
        });
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
        harness
    }

    fn with_valid_deck(harness: &mut Harness) {
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let deck = Deck {
            characters: ids(&[1, 2]),
            cards: ids(&[101, 102, 103, 104]),
            ..Deck::default()
        };
        let mut sys = GcgDeckSystem::default();
        for card in [1, 2, 101, 102, 103, 104] {
            sys.cards.entry(GcgCardId(card)).or_default().count = 1;
        }
        sys.decks.insert(DeckSlot(1), deck);
        sys.current = Some(DeckSlot(1));
        harness.world.entity_mut(harness.player).insert(sys);
        let progress = GcgProgress {
            level: 1,
            ..GcgProgress::default()
        };
        harness.world.entity_mut(harness.player).insert(progress);
    }

    fn invite(harness: &mut Harness, character_id: u32, level_id: u32) -> Retcode {
        let req = GCGTCInviteReq {
            character_id,
            level_id,
            ..GCGTCInviteReq::default()
        };
        let ctx = harness.ctx(4);
        let rsp = on_invite(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!(rsp.character_id, character_id);
        Retcode(rsp.retcode)
    }

    fn invited(harness: &Harness) -> Option<GcgTavernInvite> {
        harness
            .world
            .get::<GcgTavernInvite>(harness.player)
            .copied()
    }

    #[test]
    fn an_invite_needs_both_open_states_and_a_known_character() {
        let mut harness = invite_harness();
        with_valid_deck(&mut harness);

        assert_eq!(invite(&mut harness, FREE, 41), Retcode::OPEN_STATE_NOT_OPEN);
        harness.open(SCENE_BUILDER_OPEN_STATE);
        assert_eq!(invite(&mut harness, FREE, 41), Retcode::OPEN_STATE_NOT_OPEN);
        harness.open(INVITE_OPEN_STATE);
        assert_eq!(invite(&mut harness, 9, 91), Retcode::NOT_FOUND_CONFIG);
        assert_eq!(invite(&mut harness, FREE, 42), Retcode::GCG_TC_LEVEL_LOCKED);
        assert_eq!(invited(&harness), None);
        assert_eq!(invite(&mut harness, FREE, 41), Retcode::SUCC);
        let expected = GcgTavernInvite {
            character_id: FREE,
            level_id: GameId(41),
        };
        assert_eq!(invited(&harness), Some(expected));
    }

    #[test]
    fn inviting_a_paid_character_pays_once_and_announces_it() {
        let mut harness = invite_harness();
        with_valid_deck(&mut harness);
        harness.open(SCENE_BUILDER_OPEN_STATE);
        harness.open(INVITE_OPEN_STATE);
        harness.sent();

        assert_eq!(
            invite(&mut harness, PAID, 51),
            Retcode::ITEM_COUNT_NOT_ENOUGH
        );
        harness.give(CHARACTER_UNLOCK_ITEM, 1);
        harness.sent();
        assert_eq!(invite(&mut harness, PAID, 51), Retcode::SUCC);
        assert_eq!(invite(&mut harness, PAID, 51), Retcode::SUCC);

        let held = count(&harness.world, harness.player, CHARACTER_UNLOCK_ITEM);
        assert_eq!(held, 0);
        let tavern = harness.world.get::<GcgTavern>(harness.player).unwrap();
        assert_eq!(ids(&tavern.characters[&PAID]), [51, 53]);
        let updates = harness.sent_of::<GCGTCTavernChallengeUpdateNotify>();
        let announced: Vec<u32> = updates
            .iter()
            .filter_map(|notify| notify.tavern_challenge.as_ref())
            .map(|data| data.character_id)
            .collect();
        assert_eq!(announced, [PAID]);
    }

    #[test]
    fn an_invite_without_a_valid_deck_is_refused_after_the_unlock() {
        let mut harness = invite_harness();
        harness.open(SCENE_BUILDER_OPEN_STATE);
        harness.open(INVITE_OPEN_STATE);
        let progress = GcgProgress {
            level: 1,
            ..GcgProgress::default()
        };
        harness.world.entity_mut(harness.player).insert(progress);

        let refused = invite(&mut harness, FREE, 41);

        assert_eq!(refused, Retcode::GCG_CUR_DECK_INVALID);
        assert_eq!(invited(&harness), None);
        let tavern = harness.world.get::<GcgTavern>(harness.player).unwrap();
        assert!(tavern.characters.contains_key(&FREE));
    }

    #[test]
    fn a_win_named_by_a_characters_finish_cond_grows_its_levels() {
        let mut harness = invite_harness();
        let mut pack = test_pack();
        let gated_hard = GcgGameRewardRow {
            level_id: 43,
            cond_list: vec![GcgLevelCond {
                cond_type: crate::challenge::FINISH_LEVEL_CHALLENGE.into(),
                param_list: vec![1, 1],
            }],
            ..GcgGameRewardRow::default()
        };
        let open = |level_id| GcgGameRewardRow {
            level_id,
            ..GcgGameRewardRow::default()
        };
        pack.set_gcg(GcgTables {
            game_rewards: Table::from_rows("rewards", vec![open(1), open(41), gated_hard]).unwrap(),
            ..character_tables()
        });
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
        with_valid_deck(&mut harness);
        on_login(&mut harness.world, harness.player);
        let before = harness.world.get::<GcgTavern>(harness.player).unwrap();
        assert_eq!(ids(&before.characters[&FREE]), [41]);
        let finished = [(GameId(1), BTreeSet::from([ChallengeId(1)]))].into();
        let challenges = GcgChallenges {
            finished,
            ..GcgChallenges::default()
        };
        harness.world.entity_mut(harness.player).insert(challenges);

        on_win(&mut harness.world, harness.player, UID, GameId(1));

        let after = harness.world.get::<GcgTavern>(harness.player).unwrap();
        assert_eq!(ids(&after.characters[&FREE]), [41, 43]);
        assert_eq!(
            harness.sent_of::<GCGTCTavernChallengeUpdateNotify>().len(),
            1
        );
    }
}
