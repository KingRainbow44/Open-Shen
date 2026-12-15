//! Tavern characters: their unlocks and the invite to the table.

pub mod scene;
pub mod week;

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{AvatarDepots, by_guid, choose_avatar};
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::item::{Cost, check_cost, pay};
use open_shen_player_quest::api;
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::state::QuestState;
use open_shen_proto::game::{
    ActionReasonType, GCGTCInviteReq, GCGTCInviteRsp, GCGTCTavernChallengeData,
    GCGTCTavernChallengeUpdateNotify, GCGTCTavernInfoNotify,
};
use open_shen_resources::{ConstValues, GcgCharacterLevelRow, GcgTables, ResourcePack};
use open_shen_types::{ElementType, ItemCount, ItemId, QuestId, Retcode, Uid};
use tracing::debug;

use crate::challenge::unlock::{can_start, named_by_finish_cond};
use crate::duel::{enter_deck, give_up_active};
use crate::intent::BroadcastTavernInfo;
use crate::model::{
    BusinessType, GameId, GcgActiveDuel, GcgChallenges, GcgProgress, GcgTavern, GcgTavernInvite,
};
use crate::tavern::week::is_busy;

/// Open state of the tavern scene builder.
pub const SCENE_BUILDER_OPEN_STATE: OpenStateId = OpenStateId(3309);
/// Open state of the tavern invite.
pub const INVITE_OPEN_STATE: OpenStateId = OpenStateId(3301);
/// Sit to stand pairs in its first value, `"1:2,4:5"`, and no other value is read.
const TAVERN_POINTS: &str = "CONST_VALUE_GCG_TAVERN_POINT_ID";
/// The 7.2 client shows the owner in a tavern duel only beside a character on 8 or 9.
pub(crate) const V72_SIT_POINT: u32 = 8;

/// True when a normal level or the hard level joined `levels`.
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

/// Each free row joins once with its levels, after its pre quest.
pub fn unlock_free(
    tavern: &mut GcgTavern,
    tables: &GcgTables,
    gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool,
    finished: &dyn Fn(QuestId) -> bool,
) -> Vec<u32> {
    let mut joined = Vec::new();
    for row in tables.character_levels.iter() {
        let waits = row.pre_quest_id != QuestId(0) && !finished(row.pre_quest_id);
        if row.is_need_unlock || waits || tavern.characters.contains_key(&row.id) {
            continue;
        }

        join(tavern, row, gcg_level, can_start);
        joined.push(row.id);
    }

    joined
}

/// The characters waiting on `quest` join, paid ones without paying.
pub fn unlock_by_quest(
    tavern: &mut GcgTavern,
    tables: &GcgTables,
    quest: QuestId,
    gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool,
) -> Vec<u32> {
    let mut joined = Vec::new();
    for row in tables.character_levels.iter() {
        if row.pre_quest_id != quest || tavern.characters.contains_key(&row.id) {
            continue;
        }
        join(tavern, row, gcg_level, can_start);
        joined.push(row.id);
    }

    joined
}

fn join(
    tavern: &mut GcgTavern,
    row: &GcgCharacterLevelRow,
    gcg_level: u32,
    can_start: &dyn Fn(GameId) -> bool,
) {
    let mut levels = BTreeSet::new();
    unlock_levels(&mut levels, row, gcg_level, can_start);
    tavern.characters.insert(row.id, levels);
}

/// No cond quest running, then a new character's pre quest.
pub fn quest_gate(
    row: &GcgCharacterLevelRow,
    held: bool,
    quests: &dyn Fn(QuestId) -> QuestState,
) -> Result<(), Retcode> {
    if is_busy(&row.cond_quest_list, quests) {
        return Err(Retcode::GCG_TC_COND_QUEST);
    }

    let waits = row.pre_quest_id != QuestId(0) && quests(row.pre_quest_id) != QuestState::Finished;
    if !held && waits {
        return Err(Retcode::GCG_TC_UNLOCK_CHARACTER_QUEST_NOT_FINISH);
    }

    Ok(())
}

/// The held characters whose level set grew.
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

/// Unlocks tavern characters on login.
///
/// The login burst right after carries the result.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let finished = finished_pre_quests(world, player);
    update(world, player, |tavern, tables, gcg_level, can_start| {
        let finished = |quest| finished.contains(&quest);
        let mut changed = unlock_free(tavern, tables, gcg_level, can_start, &finished);
        changed.extend(unlock_all_levels(tavern, tables, gcg_level, can_start));

        changed
    });
}

fn finished_pre_quests(world: &World, player: Entity) -> BTreeSet<QuestId> {
    let data = world.resource::<GameData>().0.clone();
    data.gcg()
        .character_levels
        .iter()
        .map(|row| row.pre_quest_id)
        .filter(|&quest| quest != QuestId(0) && api::is_quest_finished(world, player, quest))
        .collect()
}

/// Tavern unlocks on a quest start or finish.
pub(crate) fn on_quest_state(world: &mut World, event: &QuestStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    match event.state {
        QuestState::Unfinished => leave_for_cond_quest(world, player, event.uid, event.quest_id),
        QuestState::Finished => {
            let quest = event.quest_id;
            let joined = update(world, player, |tavern, tables, gcg_level, can_start| {
                unlock_by_quest(tavern, tables, quest, gcg_level, can_start)
            });
            notify_changed(world, player, event.uid, &joined);
        }
        _ => {}
    }
}

/// The invited character leaves, unless its duel is running.
fn leave_for_cond_quest(world: &mut World, player: Entity, uid: Uid, quest: QuestId) {
    let Some(invite) = world.get::<GcgTavernInvite>(player).copied() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let row = data.gcg().character_levels.get(invite.character_id);
    if !row.is_some_and(|row| row.cond_quest_list.contains(&quest)) || in_tavern_duel(world, player)
    {
        return;
    }

    dismiss(world, player, uid);
}

/// Whether the invited character's duel is running.
fn in_tavern_duel(world: &World, player: Entity) -> bool {
    world
        .get::<GcgActiveDuel>(player)
        .is_some_and(|active| active.business == BusinessType::TavernChallenge)
}

/// Unlocks the levels the new card game level opens.
pub(crate) fn on_level_up(world: &mut World, player: Entity, uid: Uid) {
    let grown = update(world, player, unlock_all_levels);
    notify_changed(world, player, uid, &grown);
}

/// A win of a level a character's `FINISH_LEVEL_CHALLENGE` names.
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

/// The sit point, 8 from the 7.2 client on, 0 before a seating.
pub fn sit_point(
    tavern: &GcgTavern,
    data: &ResourcePack,
    protocol: Option<&ProtocolVersion>,
) -> u32 {
    let seatings = &data.gcg().scene_distributions;
    let Some(row) = seatings.get(tavern.scene.distribution_id) else {
        return 0;
    };

    if is_older_client(protocol) {
        row.invite_scene_point
    } else {
        V72_SIT_POINT
    }
}

/// Only the pre-7.2 codecs read the 3.4 point; 7.2, 7.3 and an unnamed session read 8.
fn is_older_client(protocol: Option<&ProtocolVersion>) -> bool {
    protocol.is_some_and(|named| matches!(named.0.as_str(), "v65" | "v66" | "v70"))
}

/// The stand point paired with `sit`, else 0.
pub fn stand_point(values: &ConstValues, sit: u32) -> u32 {
    let Some(pairs) = values.get(TAVERN_POINTS).and_then(<[String]>::first) else {
        return 0;
    };

    for pair in pairs.split(',') {
        let Some((from, to)) = pair.split_once(':') else {
            continue;
        };
        if from.trim().parse::<u32>() == Ok(sit) {
            return to.trim().parse().unwrap_or(0);
        }
    }

    0
}

/// The owner's chosen avatar, the invited character and its duel flags.
pub(crate) fn info_of(world: &World, owner: Entity) -> GCGTCTavernInfoNotify {
    let (avatar_id, element_type) = chosen_avatar(world, owner).unwrap_or_default();
    let invite = world.get::<GcgTavernInvite>(owner);

    GCGTCTavernInfoNotify {
        avatar_id,
        element_type,
        character_id: invite.map_or(0, |invite| invite.character_id),
        level_id: invite.map_or(0, |invite| invite.level_id.0),
        point_id: invite.map_or(0, |invite| invite.point_id),
        is_owner_in_duel: invite.is_some_and(|invite| invite.owner_in_duel),
        is_last_duel_win: invite.is_some_and(|invite| invite.last_duel_won),
        ..GCGTCTavernInfoNotify::default()
    }
}

/// The chosen formal avatar: its id and element type.
fn chosen_avatar(world: &World, player: Entity) -> Option<(u32, u32)> {
    let avatar = by_guid(world, player, choose_avatar(world, player)?)?;
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let depots = world.get::<AvatarDepots>(avatar);
    let depot = depots.and_then(|depots| tables.skill_depots.get(depots.current));
    let skill = depot.and_then(|depot| tables.skills.get(depot.energy_skill));
    let element = skill.map_or(ElementType::None, |skill| skill.cost_elem_type);

    Some((avatar_id.0, element.code()))
}

/// The entering player hears the owner's invited character.
pub fn on_enter_tavern(world: &mut World, uid: Uid, owner: Entity) {
    let notify = info_of(world, owner);
    send(world, Recipient::Player(uid), notify);
}

/// A tavern duel's settle: the character stands up.
pub(crate) fn on_settle(world: &mut World, player: Entity, uid: Uid, is_win: bool) {
    let Some(mut invite) = world.get::<GcgTavernInvite>(player).copied() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tavern = world.get::<GcgTavern>(player);
    let protocol = world.get::<ProtocolVersion>(player);
    let sit = tavern.map_or(0, |tavern| sit_point(tavern, &data, protocol));

    invite.last_duel_won = is_win;
    invite.point_id = stand_point(&data.item().const_values, sit);
    world.entity_mut(player).insert(invite);
    broadcast(world, player, uid);
}

/// The owner entered the duel dungeon.
pub fn on_owner_enter_duel(world: &mut World, player: Entity, uid: Uid) {
    set_owner_in_duel(world, player, uid, true);
}

/// The owner left the duel dungeon.
pub fn on_owner_leave_duel(world: &mut World, player: Entity, uid: Uid) {
    set_owner_in_duel(world, player, uid, false);
}

/// Sends no NPC info broadcast here: the character stays where it is.
fn set_owner_in_duel(world: &mut World, player: Entity, uid: Uid, in_duel: bool) {
    let Some(mut invite) = world.get::<GcgTavernInvite>(player).copied() else {
        return;
    };

    invite.owner_in_duel = in_duel;
    world.entity_mut(player).insert(invite);
    broadcast_info(world, player, uid);
}

/// The character leaves, and its duel is given up.
pub fn on_owner_leave_tavern(world: &mut World, player: Entity, uid: Uid) {
    dismiss(world, player, uid);
    if in_tavern_duel(world, player) {
        give_up_active(world, player, uid);
    }
}

/// The invited character leaves and the owner's tavern hears it.
pub(crate) fn dismiss(world: &mut World, player: Entity, uid: Uid) {
    if world.entity_mut(player).take::<GcgTavernInvite>().is_some() {
        broadcast(world, player, uid);
    }
}

/// Brings everyone in the owner's tavern scene up to date.
fn broadcast(world: &mut World, owner: Entity, owner_uid: Uid) {
    broadcast_info(world, owner, owner_uid);
    scene::broadcast(world, owner, owner_uid);
}

fn broadcast_info(world: &mut World, owner: Entity, owner_uid: Uid) {
    let notify = info_of(world, owner);
    request(world, BroadcastTavernInfo { uid: owner_uid, notify });
}

/// Seats an invited character at the table.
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

/// The unlock pays before the level and enter checks run.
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
    let held = world
        .get::<GcgTavern>(player)
        .is_some_and(|tavern| tavern.characters.contains_key(&row.id));
    quest_gate(row, held, &|quest| api::state(world, player, quest))?;

    unlock_character(world, player, uid, row)?;
    let tavern = world.get::<GcgTavern>(player);
    let levels = tavern.and_then(|tavern| tavern.characters.get(&character_id));
    if !levels.is_some_and(|levels| levels.contains(&level_id)) {
        return Err(Retcode::GCG_TC_LEVEL_LOCKED);
    }

    enter_deck(world, player, Some(level_id)).map_err(|error| error.retcode())?;

    let tavern = world.get::<GcgTavern>(player);
    let protocol = world.get::<ProtocolVersion>(player);
    let last = world.get::<GcgTavernInvite>(player);
    let invite = GcgTavernInvite {
        character_id,
        level_id,
        point_id: tavern.map_or(0, |tavern| sit_point(tavern, &data, protocol)),
        owner_in_duel: false,
        last_duel_won: last.is_some_and(|last| last.last_duel_won),
    };

    world.entity_mut(player).insert(invite);
    broadcast(world, player, uid);

    Ok(())
}

/// Unlocks with its cost.
///
/// A held character only reruns its levels.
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
    use crate::challenge::FINISH_LEVEL_CHALLENGE;
    use crate::model::{ChallengeId, Deck, DeckSlot, GcgCardId, GcgDeckSystem};
    use crate::testing::{
        CHARACTER_UNLOCK_ITEM, Harness, INVITE_SIT, INVITE_STAND, UID, V72_STAND, gcg_tables,
        test_pack,
    };
    use open_shen_player_core::item::count;
    use open_shen_proto::game::GCGTavernNpcInfo;
    use open_shen_resources::{
        ConstValueRow, GcgGameRewardRow, GcgGameRow, GcgGatedLevel, GcgLevelCond, Table,
    };

    const FREE: u32 = 4;
    const PAID: u32 = 5;

    fn gated(gcg_level: u32, level_id: u32) -> GcgGatedLevel {
        GcgGatedLevel { gcg_level, level_id }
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

    fn no_quest(_: QuestId) -> bool {
        false
    }

    const PRE_QUEST: QuestId = QuestId(7_052_605);
    const COND_QUEST: QuestId = QuestId(7_066_501);

    fn waiting(id: u32, is_need_unlock: bool) -> GcgCharacterLevelRow {
        GcgCharacterLevelRow {
            pre_quest_id: PRE_QUEST,
            cond_quest_list: vec![COND_QUEST],
            ..character(id, is_need_unlock)
        }
    }

    fn waiting_tables() -> GcgTables {
        let rows = vec![character(FREE, false), waiting(6, false), waiting(7, true)];
        GcgTables {
            character_levels: Table::from_rows("characters", rows).unwrap(),
            ..gcg_tables()
        }
    }

    #[test]
    fn a_free_character_waiting_on_its_pre_quest_joins_only_once_it_is_finished() {
        let tables = waiting_tables();
        let mut tavern = GcgTavern::default();
        let always = |_: GameId| true;
        let finished = |quest: QuestId| quest == PRE_QUEST;

        let before = unlock_free(&mut tavern, &tables, 1, &always, &no_quest);
        let after = unlock_free(&mut tavern, &tables, 1, &always, &finished);

        assert_eq!(before, [FREE]);
        assert_eq!(after, [6]);
    }

    #[test]
    fn finishing_a_pre_quest_brings_its_characters_paid_ones_included_once() {
        let tables = waiting_tables();
        let mut tavern = GcgTavern::default();
        let always = |_: GameId| true;

        let other = unlock_by_quest(&mut tavern, &tables, COND_QUEST, 1, &always);
        let joined = unlock_by_quest(&mut tavern, &tables, PRE_QUEST, 1, &always);
        let again = unlock_by_quest(&mut tavern, &tables, PRE_QUEST, 1, &always);

        assert!(other.is_empty());
        assert_eq!(joined, [6, 7]);
        assert!(again.is_empty());
        assert_eq!(ids(&tavern.characters[&7]), [71, 73]);
    }

    #[test]
    fn an_invite_is_refused_during_a_cond_quest_then_before_a_new_characters_pre_quest() {
        let row = waiting(7, true);
        let running = |quest: QuestId| match quest {
            COND_QUEST => QuestState::Unfinished,
            _ => QuestState::None,
        };
        let idle = |_: QuestId| QuestState::None;
        let done = |quest: QuestId| match quest {
            PRE_QUEST => QuestState::Finished,
            _ => QuestState::None,
        };

        assert_eq!(
            quest_gate(&row, true, &running),
            Err(Retcode::GCG_TC_COND_QUEST)
        );
        assert_eq!(
            quest_gate(&row, false, &idle),
            Err(Retcode::GCG_TC_UNLOCK_CHARACTER_QUEST_NOT_FINISH)
        );
        assert_eq!(quest_gate(&row, true, &idle), Ok(()));
        assert_eq!(quest_gate(&row, false, &done), Ok(()));
    }

    fn waiting_harness() -> Harness {
        let mut harness = Harness::new();
        let mut pack = test_pack();
        pack.set_gcg(waiting_tables());
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));

        harness
    }

    fn invite_waiting(harness: &mut Harness, business: Option<BusinessType>) {
        let invite = GcgTavernInvite { character_id: 6, ..GcgTavernInvite::default() };
        let mut player = harness.world.entity_mut(harness.player);
        player.insert(invite);

        if let Some(business) = business {
            player.insert(GcgActiveDuel {
                duel_id: 9,
                verify_code: 1,
                business,
                game_id: GameId(61),
                custom_params: Vec::new(),
            });
        }
    }

    fn quest_changed(harness: &mut Harness, quest_id: QuestId, state: QuestState) {
        let changed = QuestStateChanged { uid: UID, quest_id, state };
        emit(&mut harness.world, changed);
        harness.settle();
    }

    #[test]
    fn a_cond_quest_starting_dismisses_the_invited_character_unless_its_duel_runs() {
        let mut harness = waiting_harness();
        invite_waiting(&mut harness, Some(BusinessType::TavernChallenge));
        quest_changed(&mut harness, COND_QUEST, QuestState::Unfinished);
        assert!(invited(&harness).is_some());

        invite_waiting(&mut harness, Some(BusinessType::WorldChallenge));
        quest_changed(&mut harness, PRE_QUEST, QuestState::Unfinished);
        assert!(invited(&harness).is_some());
        quest_changed(&mut harness, COND_QUEST, QuestState::Unfinished);

        assert!(invited(&harness).is_none());
        assert_eq!(harness.captured().infos.len(), 1);
    }

    #[test]
    fn a_finished_pre_quest_brings_its_characters_with_their_update_notify() {
        let mut harness = waiting_harness();

        quest_changed(&mut harness, PRE_QUEST, QuestState::Finished);

        let tavern = harness.world.get::<GcgTavern>(harness.player).unwrap();
        assert!(tavern.characters.contains_key(&6) && tavern.characters.contains_key(&7));
        let notifies = harness.sent_of::<GCGTCTavernChallengeUpdateNotify>();
        assert_eq!(notifies.len(), 2);
    }

    #[test]
    fn leaving_the_tavern_dismisses_the_character_and_gives_up_only_its_duel() {
        let mut harness = waiting_harness();
        invite_waiting(&mut harness, Some(BusinessType::WorldChallenge));
        on_owner_leave_tavern(&mut harness.world, harness.player, UID);
        harness.settle();
        assert!(invited(&harness).is_none());
        assert!(harness.captured().give_ups.is_empty());

        invite_waiting(&mut harness, Some(BusinessType::TavernChallenge));
        on_owner_leave_tavern(&mut harness.world, harness.player, UID);
        harness.settle();

        assert!(invited(&harness).is_none());
        assert_eq!(harness.captured().give_ups.len(), 1);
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

        let joined = unlock_free(&mut tavern, &tables, 1, &always, &no_quest);
        let again = unlock_free(&mut tavern, &tables, 3, &always, &no_quest);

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
        unlock_free(&mut tavern, &tables, 1, &always, &no_quest);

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
        let games = levels.map(|id| GcgGameRow { id, ..GcgGameRow::default() });
        let rewards =
            levels.map(|level_id| GcgGameRewardRow { level_id, ..GcgGameRewardRow::default() });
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
        let progress = GcgProgress { level: 1, ..GcgProgress::default() };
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
        assert_eq!(invited(&harness), Some(sitting(0)));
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
        let progress = GcgProgress { level: 1, ..GcgProgress::default() };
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
                cond_type: FINISH_LEVEL_CHALLENGE.into(),
                param_list: vec![1, 1],
            }],
            ..GcgGameRewardRow::default()
        };

        let open = |level_id| GcgGameRewardRow { level_id, ..GcgGameRewardRow::default() };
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
        let challenges = GcgChallenges { finished, ..GcgChallenges::default() };
        harness.world.entity_mut(harness.player).insert(challenges);

        on_win(&mut harness.world, harness.player, UID, GameId(1));

        let after = harness.world.get::<GcgTavern>(harness.player).unwrap();
        assert_eq!(ids(&after.characters[&FREE]), [41, 43]);
        assert_eq!(
            harness.sent_of::<GCGTCTavernChallengeUpdateNotify>().len(),
            1
        );
    }

    #[test]
    fn the_stand_point_is_paired_with_the_sit_point_in_the_first_value_only() {
        let row = ConstValueRow {
            name: TAVERN_POINTS.into(),
            value: vec!["1:2,4:5".into(), "1:3,4:6,7:8".into()],
        };

        let values = ConstValues::from_rows("const", vec![row]).unwrap();
        let empty = ConstValues::from_rows("const", Vec::new()).unwrap();

        assert_eq!(stand_point(&values, 1), 2);
        assert_eq!(stand_point(&values, 4), 5);
        assert_eq!(stand_point(&values, 7), 0);
        assert_eq!(stand_point(&empty, 1), 0);
    }

    fn older_client() -> ProtocolVersion {
        ProtocolVersion("v70".into())
    }

    #[test]
    fn the_sit_point_is_the_current_seatings_invite_point_for_an_older_client() {
        let pack = test_pack();
        let mut tavern = GcgTavern::default();
        let older = Some(&older_client());

        assert_eq!(sit_point(&tavern, &pack, older), 0);
        tavern.scene.distribution_id = 1;
        assert_eq!(sit_point(&tavern, &pack, older), INVITE_SIT);
        tavern.scene.distribution_id = 2;
        assert_eq!(sit_point(&tavern, &pack, older), 106);
    }

    #[test]
    fn the_sit_point_is_8_in_any_seating_for_the_72_client_or_an_unnamed_one() {
        let pack = test_pack();
        let mut tavern = GcgTavern::default();
        let named = ProtocolVersion("v72".into());
        let unnamed = ProtocolVersion::default();

        assert_eq!(sit_point(&tavern, &pack, Some(&named)), 0);

        for distribution_id in [1, 2] {
            tavern.scene.distribution_id = distribution_id;
            assert_eq!(sit_point(&tavern, &pack, Some(&named)), V72_SIT_POINT);
            assert_eq!(sit_point(&tavern, &pack, Some(&unnamed)), V72_SIT_POINT);
            assert_eq!(sit_point(&tavern, &pack, None), V72_SIT_POINT);
        }
    }

    #[test]
    fn only_the_codecs_before_7_2_are_older_clients() {
        let named = |name: &str| ProtocolVersion(name.to_owned());
        for name in ["v65", "v66", "v70"] {
            assert!(is_older_client(Some(&named(name))), "{name}");
        }

        for name in ["v72", "v73", ""] {
            assert!(!is_older_client(Some(&named(name))), "{name}");
        }

        assert!(!is_older_client(None));
    }

    #[test]
    fn a_72_or_73_client_sits_at_8_on_a_72_or_73_pack() {
        let mut pack_73 = ResourcePack::for_tests("7.3.0");
        pack_73.set_gcg(gcg_tables());
        let mut tavern = GcgTavern::default();
        tavern.scene.distribution_id = 1;

        for pack in [test_pack(), pack_73] {
            for name in ["v72", "v73"] {
                let named = ProtocolVersion(name.to_owned());
                let sit = sit_point(&tavern, &pack, Some(&named));
                assert_eq!(sit, V72_SIT_POINT, "{name} on {}", pack.client_version());
            }

            let older = sit_point(&tavern, &pack, Some(&older_client()));
            assert_eq!(older, INVITE_SIT, "{}", pack.client_version());
        }
    }

    fn seat_tavern(harness: &mut Harness, distribution_id: u32) {
        let mut tavern = GcgTavern::default();
        tavern.scene.distribution_id = distribution_id;
        harness.world.entity_mut(harness.player).insert(tavern);
    }

    fn sitting(point_id: u32) -> GcgTavernInvite {
        GcgTavernInvite {
            character_id: FREE,
            level_id: GameId(41),
            point_id,
            ..GcgTavernInvite::default()
        }
    }

    fn as_older_client(harness: &mut Harness) {
        let player = harness.player;
        harness.world.entity_mut(player).insert(older_client());
    }

    #[test]
    fn an_invite_seats_the_character_on_the_invite_point_and_tells_the_tavern() {
        let mut harness = invite_harness();
        with_valid_deck(&mut harness);
        harness.open(SCENE_BUILDER_OPEN_STATE);
        harness.open(INVITE_OPEN_STATE);
        seat_tavern(&mut harness, 1);
        as_older_client(&mut harness);

        assert_eq!(invite(&mut harness, FREE, 41), Retcode::SUCC);

        assert_eq!(invited(&harness), Some(sitting(INVITE_SIT)));
        let infos = harness.captured().infos.clone();
        assert_eq!(infos.len(), 1);
        let info = &infos[0];
        assert_eq!((info.uid, info.notify.character_id), (UID, FREE));
        assert_eq!(
            (info.notify.level_id, info.notify.point_id),
            (41, INVITE_SIT)
        );
        let npcs = harness.captured().npcs.clone();
        let seated = GCGTavernNpcInfo {
            id: FREE,
            level_id: 41,
            scene_point_id: INVITE_SIT,
            ..GCGTavernNpcInfo::default()
        };

        assert_eq!(npcs.last().unwrap().notify.character_npc, Some(seated));
    }

    #[test]
    fn an_invite_from_the_72_client_seats_the_character_on_point_8() {
        let mut harness = invite_harness();
        with_valid_deck(&mut harness);
        harness.open(SCENE_BUILDER_OPEN_STATE);
        harness.open(INVITE_OPEN_STATE);
        seat_tavern(&mut harness, 1);

        assert_eq!(invite(&mut harness, FREE, 41), Retcode::SUCC);

        assert_eq!(invited(&harness), Some(sitting(V72_SIT_POINT)));
        let infos = harness.captured().infos.clone();
        assert_eq!(infos[0].notify.point_id, V72_SIT_POINT);
        let npcs = harness.captured().npcs.clone();
        let seated = npcs.last().unwrap().notify.character_npc.clone();
        assert_eq!(seated.unwrap().scene_point_id, V72_SIT_POINT);
    }

    #[test]
    fn a_tavern_settle_on_the_72_client_stands_the_character_on_point_9() {
        let mut harness = invite_harness();
        seat_tavern(&mut harness, 1);
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(sitting(V72_SIT_POINT));

        on_settle(&mut harness.world, player, UID, true);
        harness.settle();

        assert_eq!(
            invited(&harness).map(|invite| invite.point_id),
            Some(V72_STAND)
        );
        assert_eq!(harness.captured().infos[0].notify.point_id, V72_STAND);
    }

    #[test]
    fn a_tavern_settle_stands_the_invited_character_on_its_stand_point() {
        let mut harness = invite_harness();
        seat_tavern(&mut harness, 1);
        as_older_client(&mut harness);
        on_settle(&mut harness.world, harness.player, UID, false);
        harness.settle();
        assert!(harness.captured().infos.is_empty());

        harness
            .world
            .entity_mut(harness.player)
            .insert(sitting(INVITE_SIT));
        on_settle(&mut harness.world, harness.player, UID, false);
        harness.settle();

        assert_eq!(invited(&harness), Some(sitting(INVITE_STAND)));
        let infos = harness.captured().infos.clone();
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].notify.point_id, INVITE_STAND);
        assert_eq!(harness.captured().npcs.len(), 1);
    }

    /// The duel flags of each tavern info broadcast so far.
    fn duel_flags(harness: &mut Harness) -> Vec<(bool, bool)> {
        let captured = harness.captured();
        let infos = captured.infos.iter();
        let flags = infos.map(|info| (info.notify.is_owner_in_duel, info.notify.is_last_duel_win));

        flags.collect()
    }

    #[test]
    fn the_owner_is_in_duel_from_entering_the_duel_dungeon_until_leaving_it() {
        let mut harness = invite_harness();
        let player = harness.player;
        on_owner_enter_duel(&mut harness.world, player, UID);
        harness.settle();
        assert!(harness.captured().infos.is_empty());

        harness.world.entity_mut(player).insert(sitting(INVITE_SIT));
        on_owner_enter_duel(&mut harness.world, player, UID);
        harness.settle();
        let in_duel = invited(&harness).map(|invite| invite.owner_in_duel);
        on_owner_leave_duel(&mut harness.world, player, UID);
        harness.settle();

        assert_eq!(in_duel, Some(true));
        assert_eq!(duel_flags(&mut harness), [(true, false), (false, false)]);
        assert!(harness.captured().npcs.is_empty());
        assert_eq!(invited(&harness), Some(sitting(INVITE_SIT)));
    }

    #[test]
    fn the_last_duel_result_holds_through_a_new_invite_until_the_character_is_dismissed() {
        let mut harness = invite_harness();
        with_valid_deck(&mut harness);
        harness.open(SCENE_BUILDER_OPEN_STATE);
        harness.open(INVITE_OPEN_STATE);
        let player = harness.player;
        assert_eq!(invite(&mut harness, FREE, 41), Retcode::SUCC);

        on_owner_enter_duel(&mut harness.world, player, UID);
        on_settle(&mut harness.world, player, UID, true);
        on_owner_leave_duel(&mut harness.world, player, UID);
        harness.settle();
        on_settle(&mut harness.world, player, UID, false);
        on_settle(&mut harness.world, player, UID, true);
        harness.settle();
        assert_eq!(invite(&mut harness, FREE, 41), Retcode::SUCC);
        dismiss(&mut harness.world, player, UID);
        harness.settle();

        let won_then_left = [(false, false), (true, false), (true, true), (false, true)];
        let lost_then_won = [(false, false), (false, true)];
        let reinvited_then_dismissed = [(false, true), (false, false)];
        let flags = duel_flags(&mut harness);
        assert_eq!(flags[..4], won_then_left);
        assert_eq!(flags[4..6], lost_then_won);
        assert_eq!(flags[6..], reinvited_then_dismissed);
        assert_eq!(invited(&harness), None);
    }

    #[test]
    fn entering_the_tavern_tells_the_player_where_the_owners_character_sits() {
        let mut harness = invite_harness();
        harness
            .world
            .entity_mut(harness.player)
            .insert(sitting(INVITE_SIT));

        on_enter_tavern(&mut harness.world, UID, harness.player);

        let infos = harness.sent_of::<GCGTCTavernInfoNotify>();
        assert_eq!(infos.len(), 1);
        assert_eq!((infos[0].character_id, infos[0].level_id), (FREE, 41));
        assert_eq!((infos[0].point_id, infos[0].avatar_id), (INVITE_SIT, 0));
    }
}
