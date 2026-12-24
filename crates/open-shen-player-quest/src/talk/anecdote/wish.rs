//! Destiny Drawn: a wish on an NPC brings back one of their finished anecdotes.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{AnecdoteRow, AnecdoteRules};
use open_shen_types::{NpcId, QuestId, Retcode, UnixMillis};
use tracing::debug;

use super::{Guide, exec_state_of, guide, send_infos};
use crate::exec::state::{AnecdoteWish, exec_state};
use crate::notify::audience;
use crate::occupancy::{is_npc_held_by, place_holder};
use crate::tables;

pub(super) fn info(world: &World, player: Entity) -> wire::AnecdoteWishInfo {
    let Some(wish) = exec_state_of(world, player).anecdote_wish else {
        return wire::AnecdoteWishInfo::default();
    };

    wire::AnecdoteWishInfo {
        cur_wished_npc_id: wish.npc.map_or(0, |npc| npc.0),
        // The client adds the cooldown to it in seconds.
        last_wish_time: u32::try_from(wish.made_at.0 / 1000).unwrap_or(u32::MAX),
        ..Default::default()
    }
}

fn notify(world: &mut World, player: Entity) {
    let Some(to) = audience(world, player) else {
        return;
    };

    let notify = wire::AnecdoteWishInfoUpdateNotify {
        anecdote_wish_info: Some(info(world, player)),
        ..Default::default()
    };
    send(world, Recipient::Player(to), notify);
}

/// The wish page asks per NPC it shows, before its button opens.
pub(crate) fn on_can_wish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AnecdoteCanWishReq,
) -> wire::AnecdoteCanWishRsp {
    let npc = NpcId(req.npc_id);
    let conflict = conflicts(world, ctx.player, npc);

    wire::AnecdoteCanWishRsp {
        retcode: Retcode::SUCC.0,
        npc_id: req.npc_id,
        is_wish_available: conflict.is_empty() && has_anecdote(world, npc),
        anecdote_conflict_info: Some(conflict_info(&conflict)),
        ..Default::default()
    }
}

/// The chronicle page's View involvement information.
pub(crate) fn on_conflict_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AnecdoteConflictInfoReq,
) -> wire::AnecdoteConflictInfoRsp {
    let conflict = conflicts(world, ctx.player, NpcId(req.npc_id));

    wire::AnecdoteConflictInfoRsp {
        retcode: Retcode::SUCC.0,
        npc_id: req.npc_id,
        anecdote_conflict_info: Some(conflict_info(&conflict)),
        ..Default::default()
    }
}

pub(crate) fn on_make_wish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AnecdoteMakeWishReq,
) -> wire::AnecdoteMakeWishRsp {
    let made = make(world, ctx.player, NpcId(req.npc_id));
    if let Err(retcode) = made {
        debug!("{} cannot wish on npc {}: {retcode}", ctx.uid, req.npc_id);
    }

    wire::AnecdoteMakeWishRsp {
        retcode: made.err().unwrap_or(Retcode::SUCC).0,
        npc_id: req.npc_id,
        ..Default::default()
    }
}

/// Official raises the odds of meeting them; ours has no odds, so the wish always comes true.
fn make(world: &mut World, player: Entity, npc: NpcId) -> Result<(), Retcode> {
    let data = tables(world);
    let rules = data
        .quest()
        .anecdote_rules
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if guide(world, player) == Guide::Pending {
        return Err(Retcode::ANECDOTE_SYSTEM_NOT_OPEN);
    }

    let now = world.resource::<WallClock>().now();
    let held = exec_state_of(world, player);
    if in_cooldown(held.anecdote_wish, &rules, now) {
        return Err(Retcode::ANECDOTE_WISH_IN_CD);
    }
    if !has_anecdote(world, npc) || !conflicts(world, player, npc).is_empty() {
        return Err(Retcode::ANECDOTE_CAN_NOT_WISH_NPC);
    }

    let back = least_seen(data.quest().anecdotes.iter(), npc, |id| {
        let finished = held.finished_anecdotes.contains(&id);
        let open = !finished || held.reopened_anecdotes.contains(&id);
        let repeats = held.anecdote_repeats.get(&id).copied().unwrap_or_default();
        (!open).then_some(repeats)
    });

    let mut state = exec_state(world, player);
    state.anecdote_wish = Some(AnecdoteWish { npc: Some(npc), made_at: now });
    state.reopened_anecdotes.extend(back);

    notify(world, player);
    if let Some(id) = back {
        send_infos(world, player, &[id]);
    }

    Ok(())
}

fn in_cooldown(last: Option<AnecdoteWish>, rules: &AnecdoteRules, now: UnixMillis) -> bool {
    let cooldown = u64::try_from(rules.wish_cooldown.as_millis()).unwrap_or(u64::MAX);
    last.is_some_and(|wish| now.0 < wish.made_at.0.saturating_add(cooldown))
}

/// The NPC's finished anecdote seen the fewest times, `finishes` answering `None` for an open one.
fn least_seen<'a>(
    rows: impl IntoIterator<Item = &'a AnecdoteRow>,
    npc: NpcId,
    finishes: impl Fn(u32) -> Option<u32>,
) -> Option<u32> {
    rows.into_iter()
        .filter(|row| row.lead_npc == npc)
        .filter_map(|row| finishes(row.id).map(|count| (count, row.id)))
        .min()
        .map(|(_, id)| id)
}

/// A finished anecdote of the wished NPC makes the wish come true.
pub(super) fn grant(world: &mut World, player: Entity, id: u32) {
    let data = tables(world);
    let Some(row) = data.quest().anecdotes.get(id) else {
        return;
    };

    let wished = exec_state_of(world, player).anecdote_wish;
    if wished.and_then(|wish| wish.npc) != Some(row.lead_npc) {
        return;
    }

    if let Some(wish) = exec_state(world, player).anecdote_wish.as_mut() {
        wish.npc = None;
    }
    notify(world, player);
}

fn has_anecdote(world: &World, npc: NpcId) -> bool {
    let data = tables(world);
    let mut rows = data.quest().anecdotes.iter();
    rows.any(|row| row.lead_npc == npc)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Held {
    npcs: Vec<NpcId>,
    places: Vec<u32>,
}

/// The quests in the way of every anecdote of `npc`, none while one of them is free.
///
/// The client takes any listed quest as a refusal.
fn conflicts(world: &World, player: Entity, npc: NpcId) -> BTreeMap<QuestId, Held> {
    let data = tables(world);
    let mut blocked: BTreeMap<QuestId, Held> = BTreeMap::new();
    let rows = data.quest().anecdotes.iter();
    for row in rows.filter(|row| row.lead_npc == npc) {
        let mut free = true;
        for place in &row.places {
            let Some(quest) = place_holder(world, player, *place) else {
                continue;
            };

            free = false;
            let held = blocked.entry(quest).or_default();
            if !held.places.contains(place) {
                held.places.push(*place);
            }
            for npc in &row.npcs {
                if !held.npcs.contains(npc) && is_npc_held_by(world, player, *npc, quest) {
                    held.npcs.push(*npc);
                }
            }
        }

        if free {
            return BTreeMap::new();
        }
    }

    blocked
}

fn conflict_info(blocked: &BTreeMap<QuestId, Held>) -> wire::AnecdoteConflictInfo {
    let quest = |(quest, held): (&QuestId, &Held)| wire::AnecdoteConflictQuest {
        quest_id: quest.0,
        conflict_npc_id_list: held.npcs.iter().map(|npc| npc.0).collect(),
        conflict_place_id_list: held.places.clone(),
        ..Default::default()
    };

    wire::AnecdoteConflictInfo {
        anecdote_conflict_quest_list: blocked.iter().map(quest).collect(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::{AnecdoteState, finish};
    use super::*;
    use crate::testing::{
        ANECDOTE, ANECDOTE_NPC, Harness, OTHER_ANECDOTE, finish_anecdote_guide, of,
    };

    const COOLDOWN: Duration = Duration::from_secs(48 * 3600);

    fn open() -> Harness {
        let mut harness = Harness::new();
        finish_anecdote_guide(&mut harness);
        harness.sent();

        harness
    }

    fn wish(harness: &mut Harness, npc: NpcId) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::AnecdoteMakeWishReq { npc_id: npc.0, ..Default::default() };

        Retcode(on_make_wish(&mut harness.world, &ctx, req).retcode)
    }

    fn state_of(harness: &Harness, id: u32) -> (u32, u32) {
        let held = exec_state_of(&harness.world, harness.player);
        let info = super::super::info(id, &held);

        (info.state, info.finish_count)
    }

    #[test]
    fn a_wish_needs_the_guide_quest_and_an_npc_with_an_anecdote() {
        let mut closed = Harness::new();
        let mut harness = open();

        let early = wish(&mut closed, ANECDOTE_NPC);
        let stranger = wish(&mut harness, NpcId(1));

        assert_eq!(early, Retcode::ANECDOTE_SYSTEM_NOT_OPEN);
        assert_eq!(stranger, Retcode::ANECDOTE_CAN_NOT_WISH_NPC);
    }

    #[test]
    fn a_wish_brings_back_a_finished_anecdote_which_then_ends_it() {
        let mut harness = open();
        for id in [ANECDOTE, OTHER_ANECDOTE] {
            finish(&mut harness.world, harness.player, id);
        }

        let made = wish(&mut harness, ANECDOTE_NPC);
        let brought_back = state_of(&harness, ANECDOTE);
        finish(&mut harness.world, harness.player, ANECDOTE);

        assert_eq!(made, Retcode::SUCC);
        assert_eq!(brought_back, (AnecdoteState::Open.code(), 1));
        assert_eq!(
            state_of(&harness, ANECDOTE),
            (AnecdoteState::Finished.code(), 2)
        );
        let sent = of::<wire::AnecdoteWishInfoUpdateNotify>(&harness.sent());
        let wished: Vec<u32> = sent
            .iter()
            .filter_map(|notify| notify.anecdote_wish_info.as_ref())
            .map(|info| info.cur_wished_npc_id)
            .collect();
        assert_eq!(wished, [ANECDOTE_NPC.0, 0]);
    }

    #[test]
    fn a_repeated_anecdote_pays_no_second_stamp() {
        let mut harness = open();
        finish(&mut harness.world, harness.player, ANECDOTE);
        wish(&mut harness, ANECDOTE_NPC);
        harness.sent();

        finish(&mut harness.world, harness.player, ANECDOTE);

        let sent = harness.sent();
        assert!(of::<wire::AnecdoteRewardInfoUpdateNotify>(&sent).is_empty());
        let finishes = of::<wire::AnecdoteFinishNotify>(&sent);
        assert!(!finishes[0].anecdote_finish_info_list[0].is_new_anecdote);
    }

    #[test]
    fn a_second_wish_waits_out_the_cooldown() {
        let mut harness = open();
        wish(&mut harness, ANECDOTE_NPC);

        let early = wish(&mut harness, ANECDOTE_NPC);
        let now = harness.world.resource::<WallClock>().now();
        let cooldown = u64::try_from(COOLDOWN.as_millis()).unwrap();
        let later = UnixMillis(now.0 + cooldown);
        harness.world.resource_mut::<WallClock>().set(later);
        let late = wish(&mut harness, ANECDOTE_NPC);

        assert_eq!((early, late), (Retcode::ANECDOTE_WISH_IN_CD, Retcode::SUCC));
    }

    #[test]
    fn the_wish_goes_to_the_anecdote_seen_the_fewest_times() {
        let row = |id, npc| AnecdoteRow { id, lead_npc: npc, ..AnecdoteRow::default() };
        let rows = [
            row(1, NpcId(7)),
            row(2, NpcId(7)),
            row(3, NpcId(7)),
            row(4, NpcId(8)),
        ];
        let finishes = |id| match id {
            1 => Some(2),
            2 => None,
            _ => Some(0),
        };

        assert_eq!(least_seen(&rows, NpcId(7), finishes), Some(3));
        assert_eq!(least_seen(&rows, NpcId(9), finishes), None);
    }
}
