//! Card game pick drafts: the rules a draft plays, and its rounds of picks between two seats.

use std::collections::BTreeSet;

use open_shen_types::{Retcode, Uid};

use crate::excel::gcg::{GcgPickStageRow, GcgTables};
use crate::server::gcg_pick_draft::{
    GcgPickCandidates, GcgPickDraftRow, GcgPickRoundRow, GcgPickSeen, GcgPickSource, GcgPicker,
};

/// `GCGGameBusinessType`; keep in sync with the proto enum (pinned by feature-gcg's tests).
pub const BUSINESS_MATCH: u32 = 2;
pub const BUSINESS_ACTIVITY_JOURNEY: u32 = 13;
/// The AI seat's uid, as multi seats it in a match; it picks on its own, never by request.
pub const AI_SEAT: Uid = Uid(0);
/// `cur_uid` of a round both seats pick in.
const BOTH_PICK: Uid = Uid(0);
const FIRST: usize = 0;
const SECOND: usize = 1;
const EDITION_BLOCK: u32 = 1000;
const DIGIT_BASE: u32 = 10;
/// An edition's characters sit in a block whose last digit is 1, its monsters in the next.
const CHARACTER_BLOCK_DIGIT: u32 = 1;
/// Blocks 501 and 502 hold ten card decks of no Heated Battle Mode edition.
const LAST_EDITION_BLOCK: u32 = 499;

/// A uniform draw below its bound, 0 for a bound of 0.
pub type Below<'a> = &'a mut dyn FnMut(u32) -> u32;

/// How a draft's rules are found in `Server/GCGPickDraft.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftKey {
    /// A matched Heated Battle Mode draft and the festival game it plays.
    Match { match_id: u32, game_id: u32 },
    /// A journey stage's level game, with no match.
    Game(u32),
}

/// Why a draft cannot open; each is a closed feature to the client.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DraftRuleError {
    #[error("no pick draft rules for {0:?}")]
    NoRule(DraftKey),
    #[error("the draft's candidates come from no known pool")]
    UnknownSource,
    #[error("the draft's rounds cannot finish: {0}")]
    Unfinishable(String),
    #[error("{pool} playable characters cannot offer {count} candidates")]
    PoolTooSmall { pool: usize, count: u32 },
}

/// Why a seat's select or confirm is refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PickRefusal {
    #[error("{0} is not a picker of this round")]
    NotPicker(Uid),
    #[error("a select of the wrong size, a repeat or a candidate not free")]
    BadSelect,
    #[error("a confirm of the wrong size, an empty slot, a repeat or a candidate not free")]
    BadConfirm,
}

impl PickRefusal {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::NotPicker(_) => Retcode::GCG_PICK_CUR_UID_NOT_MATCH,
            Self::BadSelect => Retcode::GCG_PICK_SELECT_PARAM_ERROR,
            Self::BadConfirm => Retcode::GCG_PICK_CONFIRM_ERROR,
        }
    }
}

/// A drawable `GCGPickGroupExcelConfigData` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickCandidate {
    pub id: u32,
    pub weight: u32,
    pub character: u32,
}

/// A draft's rules and the candidates it may draw from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickRule {
    pub row: GcgPickDraftRow,
    pub pool: Vec<PickCandidate>,
}

/// The overlay's rules for `key`, else the wiki draft for a match; closed when they cannot run.
pub fn find_rule(
    tables: &GcgTables,
    key: DraftKey,
    playable: &BTreeSet<u32>,
) -> Result<PickRule, DraftRuleError> {
    let overlay = overlay_row(tables, key);
    let mut row = match (overlay, key) {
        (Some(row), _) => row.clone(),
        (None, DraftKey::Match { match_id, game_id }) => {
            wiki_draft(tables, match_id, game_id).ok_or(DraftRuleError::NoRule(key))?
        }
        (None, DraftKey::Game(_)) => return Err(DraftRuleError::NoRule(key)),
    };
    if row.candidates.source != GcgPickSource::PickGroup {
        return Err(DraftRuleError::UnknownSource);
    }

    let listed = listed_ids(tables, &row.candidates, key);
    let pool = draw_pool(tables, listed.as_deref(), playable);
    let characters = character_count(&pool);
    if overlay.is_none() {
        row.candidates.count = u32::try_from(characters).unwrap_or(u32::MAX);
    }
    row.check().map_err(DraftRuleError::Unfinishable)?;
    if characters < size(row.candidates.count) {
        let count = row.candidates.count;
        return Err(DraftRuleError::PoolTooSmall {
            pool: characters,
            count,
        });
    }

    Ok(PickRule { row, pool })
}

/// A match draft by its match id (never 0); a journey draft by its game, with no match.
fn overlay_row(tables: &GcgTables, key: DraftKey) -> Option<&GcgPickDraftRow> {
    let found = |row: &&GcgPickDraftRow| match key {
        DraftKey::Match { match_id, .. } => match_id != 0 && row.match_id == match_id,
        DraftKey::Game(game_id) => {
            row.match_id == 0
                && row.game_id == game_id
                && row.business_type == BUSINESS_ACTIVITY_JOURNEY
        }
    };

    tables.pick_drafts.iter().find(found)
}

/// Heated Battle Mode's draft as the Fandom wiki gives it, over the newest edition's groups.
fn wiki_draft(tables: &GcgTables, match_id: u32, game_id: u32) -> Option<GcgPickDraftRow> {
    let newest = tables
        .pick_groups
        .iter()
        .map(|group| edition_block(group.id))
        .filter(|&block| is_character_block(block) && block <= LAST_EDITION_BLOCK)
        .max()?;
    let seen: Vec<GcgPickSeen> = tables
        .pick_groups
        .iter()
        .filter(|group| (newest..=newest + 1).contains(&edition_block(group.id)))
        .map(|group| GcgPickSeen {
            id: group.id,
            drafts: 0,
        })
        .collect();

    let round = |round, picker, pick_num| GcgPickRoundRow {
        round,
        picker,
        pick_num,
        duration_s: None,
    };
    let rounds = vec![
        round(1, GcgPicker::First, 1),
        round(2, GcgPicker::Second, 2),
        round(3, GcgPicker::First, 2),
        round(4, GcgPicker::Second, 1),
    ];
    let candidates = GcgPickCandidates {
        source: GcgPickSource::PickGroup,
        count: 0,
        seen,
    };

    Some(GcgPickDraftRow {
        business_type: BUSINESS_MATCH,
        game_id,
        match_id,
        rounds,
        candidates,
        drafts: 0,
    })
}

/// Pick group ids count editions in thousands: 171101 is edition block 171.
fn edition_block(id: u32) -> u32 {
    id / EDITION_BLOCK
}

fn is_character_block(block: u32) -> bool {
    block % DIGIT_BASE == CHARACTER_BLOCK_DIGIT
}

/// The ids a draft draws from: its `seen` ids, else a journey stage's; `None` for every group.
fn listed_ids(
    tables: &GcgTables,
    candidates: &GcgPickCandidates,
    key: DraftKey,
) -> Option<Vec<u32>> {
    if !candidates.seen.is_empty() {
        return Some(candidates.seen.iter().map(|seen| seen.id).collect());
    }
    let DraftKey::Game(game_id) = key else {
        return None;
    };

    let names = |stage: &&GcgPickStageRow| {
        stage.normal_level_id == game_id || stage.hard_level_id == game_id
    };
    let stage = tables.pick_stages.iter().find(names);
    Some(stage.map_or_else(Vec::new, |stage| stage.candidates.clone()))
}

/// The listed groups with a weight whose cards the duel engine can run.
fn draw_pool(
    tables: &GcgTables,
    listed: Option<&[u32]>,
    playable: &BTreeSet<u32>,
) -> Vec<PickCandidate> {
    let is_listed = |id: u32| listed.is_none_or(|ids| ids.contains(&id));

    tables
        .pick_groups
        .iter()
        .filter(|group| group.weight > 0 && is_listed(group.id) && playable.contains(&group.id))
        .map(|group| PickCandidate {
            id: group.id,
            weight: group.weight,
            character: group.character_id,
        })
        .collect()
}

fn character_count(pool: &[PickCandidate]) -> usize {
    let characters: BTreeSet<u32> = pool.iter().map(|candidate| candidate.character).collect();
    characters.len()
}

/// `count` candidates by weight, one per character so no seat can hold a character twice; by id.
pub fn draw_candidates(pool: &[PickCandidate], count: u32, below: Below<'_>) -> Vec<PickCandidate> {
    let mut pool = pool.to_vec();

    let mut drawn = Vec::new();
    while drawn.len() < size(count) {
        let Some(candidate) = take_weighted(&mut pool, below) else {
            break;
        };
        pool.retain(|other| other.character != candidate.character);
        drawn.push(candidate);
    }
    drawn.sort_unstable_by_key(|candidate| candidate.id);

    drawn
}

/// A seat's deck from its picks: each group's character card, then its action cards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickedDeck {
    pub characters: Vec<u32>,
    pub cards: Vec<u32>,
}

/// In pick order; a pick no group row names brings nothing.
pub fn picked_deck(tables: &GcgTables, picks: &[u32]) -> PickedDeck {
    let mut deck = PickedDeck::default();
    for group in picks.iter().filter_map(|&id| tables.pick_groups.get(id)) {
        deck.characters.push(group.character_id);
        deck.cards.extend(&group.cards);
    }
    deck
}

/// The Fandom wiki's "an additional 6 random action cards" for each picked character.
pub const RANDOM_CARDS_PER_CHARACTER: usize = 6;

/// Uniform over every `shown` group's cards bar other characters' talents, copy capped (agent).
pub fn add_random_cards(
    deck: &mut PickedDeck,
    tables: &GcgTables,
    shown: &[u32],
    below: Below<'_>,
) {
    let playable = |card: &u32| {
        let character = tables
            .deck_cards
            .get(*card)
            .map(|row| row.related_character_id);
        character.is_none_or(|character| character == 0 || deck.characters.contains(&character))
    };
    let shown: BTreeSet<u32> = shown
        .iter()
        .filter_map(|&id| tables.pick_groups.get(id))
        .flat_map(|group| group.cards.iter().copied())
        .filter(playable)
        .collect();
    let limit = size(tables.limits.copy_limit);
    let wanted = deck.characters.len() * RANDOM_CARDS_PER_CHARACTER;

    for _ in 0..wanted {
        let copies = |card: &u32| deck.cards.iter().filter(|held| *held == card).count();
        let open: Vec<u32> = shown
            .iter()
            .copied()
            .filter(|card| copies(card) < limit)
            .collect();
        let count = u32::try_from(open.len()).unwrap_or(u32::MAX);
        if count == 0 {
            break;
        }

        let index = usize::try_from(below(count)).unwrap_or_default();
        let Some(&card) = open.get(index) else {
            break;
        };
        deck.cards.push(card);
    }
}

/// `None` once only zero weights are left.
fn take_weighted(pool: &mut Vec<PickCandidate>, below: Below<'_>) -> Option<PickCandidate> {
    let total = pool.iter().fold(0u32, |total, candidate| {
        total.saturating_add(candidate.weight)
    });
    let mut roll = below(total);

    let index = pool.iter().position(|candidate| {
        if roll < candidate.weight {
            return true;
        }
        roll -= candidate.weight;
        false
    })?;
    Some(pool.remove(index))
}

fn size(count: u32) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

/// Whether a list may hold 0 for a slot not chosen yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EmptySlots {
    Allowed,
    Refused,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seat {
    uid: Uid,
    picks: Vec<u32>,
    /// The round's tentative choice, 0 for an empty slot.
    selected: Vec<u32>,
    confirmed: bool,
}

/// One seat's confirmed picks, as a round shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatPicks {
    pub uid: Uid,
    pub picks: Vec<u32>,
}

/// `GCGPickRoundInfo`'s fields: the current round, the last one once finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickRound {
    pub round: u32,
    /// 0 for a round both seats pick in.
    pub cur_uid: Uid,
    pub cur_pick_num: u32,
    /// Unix seconds, 0 for no expiry.
    pub expire_time: u32,
    pub cur_pick_list: Vec<u32>,
    pub seats: Vec<SeatPicks>,
}

/// Two seats taking turns over one candidate list; a candidate goes to one seat only.
#[derive(Clone, Debug)]
pub struct PickDraft {
    rounds: Vec<GcgPickRoundRow>,
    candidates: Vec<PickCandidate>,
    seats: [Seat; 2],
    /// Index into `rounds`; past the end once finished.
    round: usize,
    /// Unix seconds; `None` for a round without a duration.
    expire_at: Option<u32>,
    /// Each round as it began, and the last one as it ended, not yet sent.
    updates: Vec<PickRound>,
}

impl PickDraft {
    /// Starts the first round; `seats` is the first hand, then the second.
    pub fn new(
        rounds: Vec<GcgPickRoundRow>,
        candidates: Vec<PickCandidate>,
        seats: [Uid; 2],
        now_s: u32,
        below: Below<'_>,
    ) -> Self {
        let seat = |uid| Seat {
            uid,
            ..Seat::default()
        };
        let mut draft = Self {
            rounds,
            candidates,
            seats: seats.map(seat),
            round: 0,
            expire_at: None,
            updates: Vec::new(),
        };

        draft.begin_round(now_s, below);
        draft
    }

    /// The seat's tentative choice for its turn.
    pub fn select(&mut self, uid: Uid, list: &[u32]) -> Result<(), PickRefusal> {
        let seat = self.pending_seat(uid)?;
        if !self.is_free_list(list, EmptySlots::Allowed) {
            return Err(PickRefusal::BadSelect);
        }

        self.seats[seat].selected = list.to_vec();
        Ok(())
    }

    /// Locks the seat's picks; true when that ended the round.
    pub fn confirm(
        &mut self,
        uid: Uid,
        list: &[u32],
        now_s: u32,
        below: Below<'_>,
    ) -> Result<bool, PickRefusal> {
        let seat = self.pending_seat(uid)?;
        if !self.is_free_list(list, EmptySlots::Refused) {
            return Err(PickRefusal::BadConfirm);
        }

        self.lock(seat, list.to_vec());
        self.ai_picks(below);
        Ok(self.end_round_if_done(now_s, below))
    }

    /// Picks for each picker yet to confirm: its free tentative entries, then by weight.
    pub fn expire(&mut self, now_s: u32, below: Below<'_>) {
        if self.is_finished() {
            return;
        }

        for &seat in self.pickers() {
            if !self.seats[seat].confirmed {
                self.auto_pick(seat, below);
            }
        }
        self.end_round_if_done(now_s, below);
    }

    pub fn is_finished(&self) -> bool {
        self.round >= self.rounds.len()
    }

    pub fn expire_at(&self) -> Option<u32> {
        self.expire_at
    }

    pub fn seats(&self) -> [Uid; 2] {
        [self.seats[FIRST].uid, self.seats[SECOND].uid]
    }

    /// The seats a person sits in, the AI seat left out.
    pub fn humans(&self) -> impl Iterator<Item = Uid> {
        self.seats().into_iter().filter(|&uid| uid != AI_SEAT)
    }

    pub fn picks(&self, uid: Uid) -> &[u32] {
        let seat = self.seats.iter().find(|seat| seat.uid == uid);
        seat.map_or(&[], |seat| &seat.picks)
    }

    pub fn candidate_ids(&self) -> Vec<u32> {
        self.candidates
            .iter()
            .map(|candidate| candidate.id)
            .collect()
    }

    pub fn take_updates(&mut self) -> Vec<PickRound> {
        std::mem::take(&mut self.updates)
    }

    /// The current round as the client takes it, the last one once finished.
    pub fn round_info(&self) -> PickRound {
        let round = self.shown_round();
        let seats = self.seats.iter().map(|seat| SeatPicks {
            uid: seat.uid,
            picks: seat.picks.clone(),
        });
        let turn = turn_seat(round.picker);
        let cur_uid = turn.map_or(BOTH_PICK, |seat| self.seats[seat].uid);
        let cur_pick_list = self.tentative(&round, turn);

        PickRound {
            round: round.round,
            cur_uid,
            cur_pick_num: round.pick_num,
            expire_time: self.expire_at.unwrap_or_default(),
            cur_pick_list,
            seats: seats.collect(),
        }
    }

    /// The round's tentative list `uid`'s client shows: its own in a `both` round.
    pub fn held_list(&self, uid: Uid) -> Vec<u32> {
        let round = self.shown_round();
        let own = self.seats.iter().position(|seat| seat.uid == uid);
        self.tentative(&round, turn_seat(round.picker).or(own))
    }

    fn shown_round(&self) -> GcgPickRoundRow {
        let round = self.current().or_else(|| self.rounds.last());
        round.copied().unwrap_or_default()
    }

    /// The seat's choice padded with empty slots to the round's pick number, all empty for none.
    fn tentative(&self, round: &GcgPickRoundRow, seat: Option<usize>) -> Vec<u32> {
        let mut list = seat.map_or_else(Vec::new, |seat| self.seats[seat].selected.clone());
        list.resize(size(round.pick_num), 0);
        list
    }

    fn current(&self) -> Option<&GcgPickRoundRow> {
        self.rounds.get(self.round)
    }

    fn pickers(&self) -> &'static [usize] {
        match self.current().map(|round| round.picker) {
            Some(GcgPicker::First) => &[FIRST],
            Some(GcgPicker::Second) => &[SECOND],
            Some(GcgPicker::Both) => &[FIRST, SECOND],
            None => &[],
        }
    }

    fn pending_seat(&self, uid: Uid) -> Result<usize, PickRefusal> {
        let pending = self.pickers().iter().copied().find(|&seat| {
            let seat = &self.seats[seat];
            seat.uid == uid && uid != AI_SEAT && !seat.confirmed
        });
        pending.ok_or(PickRefusal::NotPicker(uid))
    }

    fn is_free(&self, id: u32) -> bool {
        let offered = self.candidates.iter().any(|candidate| candidate.id == id);
        offered && self.seats.iter().all(|seat| !seat.picks.contains(&id))
    }

    /// Exactly the round's pick number of entries, each free and named once.
    fn is_free_list(&self, list: &[u32], empty: EmptySlots) -> bool {
        let pick_num = self.current().map_or(0, |round| size(round.pick_num));
        let mut named = BTreeSet::new();
        let entry_ok = |&id: &u32| match id {
            0 => empty == EmptySlots::Allowed,
            id => self.is_free(id) && named.insert(id),
        };

        list.len() == pick_num && list.iter().all(entry_ok)
    }

    fn auto_pick(&mut self, seat: usize, below: Below<'_>) {
        let pick_num = self.current().map_or(0, |round| size(round.pick_num));
        let mut picks: Vec<u32> = Vec::new();
        for &id in &self.seats[seat].selected {
            if id != 0 && picks.len() < pick_num && self.is_free(id) && !picks.contains(&id) {
                picks.push(id);
            }
        }

        let mut pool: Vec<PickCandidate> = self
            .candidates
            .iter()
            .filter(|candidate| self.is_free(candidate.id) && !picks.contains(&candidate.id))
            .copied()
            .collect();
        while picks.len() < pick_num {
            let Some(candidate) = take_weighted(&mut pool, below) else {
                break;
            };
            picks.push(candidate.id);
        }

        self.lock(seat, picks);
    }

    /// The AI seat picks once each human picker of the round confirmed, so it never goes first.
    fn ai_picks(&mut self, below: Below<'_>) {
        let pickers = self.pickers();
        let is_ai = |seat: usize| self.seats[seat].uid == AI_SEAT;
        if !pickers
            .iter()
            .all(|&seat| is_ai(seat) || self.seats[seat].confirmed)
        {
            return;
        }

        for &seat in pickers {
            if self.seats[seat].uid == AI_SEAT && !self.seats[seat].confirmed {
                self.auto_pick(seat, below);
            }
        }
    }

    fn lock(&mut self, seat: usize, picks: Vec<u32>) {
        let seat = &mut self.seats[seat];
        seat.picks.extend(&picks);
        seat.selected = picks;
        seat.confirmed = true;
    }

    fn end_round_if_done(&mut self, now_s: u32, below: Below<'_>) -> bool {
        let pickers = self.pickers();
        if pickers.iter().any(|&seat| !self.seats[seat].confirmed) {
            return false;
        }

        self.round += 1;
        self.begin_round(now_s, below);
        true
    }

    /// A round only the AI seat plays ends as it begins, after its update.
    fn begin_round(&mut self, now_s: u32, below: Below<'_>) {
        let Some(round) = self.current().copied() else {
            self.expire_at = None;
            self.updates.push(self.round_info());
            return;
        };

        for seat in &mut self.seats {
            seat.selected.clear();
            seat.confirmed = false;
        }
        self.expire_at = round
            .duration_s
            .map(|duration| now_s.saturating_add(duration));
        self.updates.push(self.round_info());

        self.ai_picks(below);
        self.end_round_if_done(now_s, below);
    }
}

/// The seat whose turn it is; `None` when both pick.
fn turn_seat(picker: GcgPicker) -> Option<usize> {
    match picker {
        GcgPicker::First => Some(FIRST),
        GcgPicker::Second => Some(SECOND),
        GcgPicker::Both => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::gcg::{GcgDeckCardRow, GcgPickGroupRow};
    use crate::table::Table;

    const NOW_S: u32 = 1_795_003_200;
    const PLAYER: Uid = Uid(7);
    const RIVAL: Uid = Uid(8);

    /// A seeded xorshift; good enough to spread draws, not to be fair.
    fn rng(seed: u64) -> impl FnMut(u32) -> u32 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        move |bound| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let wide = u64::from(bound).max(1);
            u32::try_from(state % wide).expect("below a u32 bound")
        }
    }

    fn round(
        round: u32,
        picker: GcgPicker,
        pick_num: u32,
        duration_s: Option<u32>,
    ) -> GcgPickRoundRow {
        GcgPickRoundRow {
            round,
            picker,
            pick_num,
            duration_s,
        }
    }

    fn candidate(id: u32, weight: u32, character: u32) -> PickCandidate {
        PickCandidate {
            id,
            weight,
            character,
        }
    }

    fn candidates(ids: &[u32]) -> Vec<PickCandidate> {
        ids.iter().map(|&id| candidate(id, 100, id)).collect()
    }

    fn every(count: u32) -> BTreeSet<u32> {
        (1..=count).collect()
    }

    /// First picks one, second picks two, both pick one; 30 s each but the last.
    fn three_rounds() -> Vec<GcgPickRoundRow> {
        vec![
            round(1, GcgPicker::First, 1, Some(30)),
            round(2, GcgPicker::Second, 2, Some(30)),
            round(3, GcgPicker::Both, 1, None),
        ]
    }

    fn human_draft() -> PickDraft {
        let pool = candidates(&[11, 12, 13, 14, 15, 16]);
        PickDraft::new(three_rounds(), pool, [PLAYER, RIVAL], NOW_S, &mut rng(5))
    }

    #[test]
    fn rounds_run_in_order_with_their_picker_pick_number_and_expiry() {
        let mut draft = human_draft();
        let mut rng = rng(5);

        let first = draft.round_info();
        assert_eq!(
            (first.round, first.cur_uid, first.cur_pick_num),
            (1, PLAYER, 1)
        );
        assert_eq!(first.expire_time, NOW_S + 30);
        assert_eq!(first.cur_pick_list, [0]);

        assert_eq!(draft.confirm(PLAYER, &[11], NOW_S + 5, &mut rng), Ok(true));
        let second = draft.round_info();
        assert_eq!(
            (second.round, second.cur_uid, second.cur_pick_num),
            (2, RIVAL, 2)
        );
        assert_eq!(second.expire_time, NOW_S + 35);
        assert_eq!(second.seats[0].picks, [11]);
        assert_eq!(second.seats[1].uid, RIVAL);

        assert_eq!(
            draft.confirm(RIVAL, &[13, 12], NOW_S + 6, &mut rng),
            Ok(true)
        );
        let third = draft.round_info();
        assert_eq!(
            (third.round, third.cur_uid, third.cur_pick_num),
            (3, Uid(0), 1)
        );
        assert_eq!(third.expire_time, 0);
        assert_eq!(draft.expire_at(), None);
        assert!(!draft.is_finished());
    }

    #[test]
    fn only_the_round_s_picker_may_select_or_confirm() {
        let mut draft = human_draft();

        assert_eq!(
            draft.select(RIVAL, &[11]),
            Err(PickRefusal::NotPicker(RIVAL))
        );
        assert_eq!(
            draft.confirm(RIVAL, &[11], NOW_S, &mut rng(5)),
            Err(PickRefusal::NotPicker(RIVAL))
        );
        assert_eq!(
            draft.confirm(Uid(99), &[11], NOW_S, &mut rng(5)),
            Err(PickRefusal::NotPicker(Uid(99)))
        );
        assert_eq!(draft.select(PLAYER, &[12]), Ok(()));
        assert_eq!(draft.round_info().cur_pick_list, [12]);
    }

    #[test]
    fn a_select_takes_exactly_the_pick_number_of_free_candidates_or_empty_slots() {
        let mut draft = human_draft();
        draft.confirm(PLAYER, &[11], NOW_S, &mut rng(5)).unwrap();

        assert_eq!(draft.select(RIVAL, &[0, 12]), Ok(()));
        assert_eq!(draft.select(RIVAL, &[0, 0]), Ok(()));
        for bad in [&[12][..], &[12, 13, 14], &[12, 12], &[11, 12], &[12, 99]] {
            assert_eq!(
                draft.select(RIVAL, bad),
                Err(PickRefusal::BadSelect),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_confirm_refuses_empty_slots_repeats_and_candidates_already_taken() {
        let mut draft = human_draft();
        let mut rng = rng(5);
        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();

        for bad in [&[0, 12][..], &[12], &[12, 12], &[11, 12], &[12, 99]] {
            assert_eq!(
                draft.confirm(RIVAL, bad, NOW_S, &mut rng),
                Err(PickRefusal::BadConfirm),
                "{bad:?}"
            );
        }
        assert_eq!(draft.picks(RIVAL), [] as [u32; 0]);
    }

    #[test]
    fn a_both_round_ends_once_each_seat_confirmed_and_then_the_draft_is_finished() {
        let mut draft = human_draft();
        let mut rng = rng(5);
        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();
        draft.confirm(RIVAL, &[12, 13], NOW_S, &mut rng).unwrap();

        assert_eq!(draft.confirm(RIVAL, &[14], NOW_S, &mut rng), Ok(false));
        assert_eq!(
            draft.confirm(RIVAL, &[15], NOW_S, &mut rng),
            Err(PickRefusal::NotPicker(RIVAL))
        );
        assert_eq!(
            draft.confirm(PLAYER, &[14], NOW_S, &mut rng),
            Err(PickRefusal::BadConfirm)
        );
        assert_eq!(draft.confirm(PLAYER, &[16], NOW_S, &mut rng), Ok(true));

        assert!(draft.is_finished());
        assert_eq!(draft.picks(PLAYER), [11, 16]);
        assert_eq!(draft.picks(RIVAL), [12, 13, 14]);
    }

    #[test]
    fn the_held_list_is_the_picker_s_or_in_a_both_round_the_requester_s_own() {
        let mut draft = human_draft();
        let mut rng = rng(5);
        draft.select(PLAYER, &[11]).unwrap();

        assert_eq!(draft.held_list(RIVAL), [11]);
        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();
        draft.confirm(RIVAL, &[12, 13], NOW_S, &mut rng).unwrap();
        draft.select(PLAYER, &[14]).unwrap();

        assert_eq!(draft.held_list(PLAYER), [14]);
        assert_eq!(draft.held_list(RIVAL), [0]);
    }

    #[test]
    fn the_ai_seat_picks_its_own_rounds_at_once_and_a_both_round_after_the_player() {
        let pool = candidates(&[11, 12, 13, 14, 15, 16]);
        let mut draft = PickDraft::new(three_rounds(), pool, [PLAYER, AI_SEAT], NOW_S, &mut rng(5));
        let mut rng = rng(5);

        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();

        let both = draft.round_info();
        assert_eq!(both.round, 3);
        let ai_picks = draft.picks(AI_SEAT).to_vec();
        assert_eq!(ai_picks.len(), 2);
        assert!(!ai_picks.contains(&11));
        assert_eq!(
            draft.confirm(AI_SEAT, &[0], NOW_S, &mut rng),
            Err(PickRefusal::NotPicker(AI_SEAT))
        );

        let free = [12, 13, 14, 15, 16]
            .into_iter()
            .find(|id| !ai_picks.contains(id))
            .unwrap();
        assert_eq!(draft.confirm(PLAYER, &[free], NOW_S, &mut rng), Ok(true));
        assert!(draft.is_finished());
        let ai_picks = draft.picks(AI_SEAT);
        assert_eq!(ai_picks.len(), 3);
        assert!(!ai_picks.contains(&free));
    }

    #[test]
    fn each_round_sends_an_update_as_it_begins_and_the_last_one_as_it_ends() {
        let rounds = vec![
            round(1, GcgPicker::First, 1, None),
            round(2, GcgPicker::Second, 2, None),
            round(3, GcgPicker::First, 1, None),
            round(4, GcgPicker::Second, 1, None),
        ];
        let pool = candidates(&[11, 12, 13, 14, 15, 16]);
        let mut draft = PickDraft::new(rounds, pool, [PLAYER, AI_SEAT], NOW_S, &mut rng(5));
        let mut rng = rng(5);
        let opened: Vec<u32> = draft.take_updates().iter().map(|info| info.round).collect();
        assert_eq!(opened, [1]);

        draft.confirm(PLAYER, &[11], NOW_S, &mut rng).unwrap();
        let updates = draft.take_updates();
        let rounds: Vec<(u32, Uid)> = updates
            .iter()
            .map(|info| (info.round, info.cur_uid))
            .collect();
        assert_eq!(rounds, [(2, AI_SEAT), (3, PLAYER)]);
        assert!(updates[0].seats[1].picks.is_empty());
        assert_eq!(updates[1].seats[1].picks.len(), 2);

        let ai_picks = draft.picks(AI_SEAT).to_vec();
        let free = [12, 13, 14, 15, 16]
            .into_iter()
            .find(|id| !ai_picks.contains(id))
            .unwrap();
        draft.confirm(PLAYER, &[free], NOW_S, &mut rng).unwrap();
        let updates = draft.take_updates();
        let rounds: Vec<u32> = updates.iter().map(|info| info.round).collect();
        assert_eq!(rounds, [4, 4]);
        assert_eq!(updates[0].seats[1].picks.len(), 2);
        let last = &updates[1];
        assert_eq!(last.seats[1].picks.len(), 3);
        assert_eq!(last.cur_pick_list.len(), 1);
        assert_ne!(last.cur_pick_list, [0]);
        assert!(draft.is_finished());
    }

    #[test]
    fn expiry_keeps_the_free_tentative_picks_and_fills_the_rest_by_weight() {
        let rounds = vec![round(1, GcgPicker::Second, 3, Some(30))];
        let mut pool = candidates(&[11, 12, 13, 14]);
        pool[3].weight = 0;
        let mut draft = PickDraft::new(rounds, pool, [PLAYER, RIVAL], NOW_S, &mut rng(5));
        draft.select(RIVAL, &[0, 12, 0]).unwrap();

        draft.expire(NOW_S + 30, &mut rng(5));

        assert!(draft.is_finished());
        let picks = draft.picks(RIVAL);
        assert_eq!(picks[0], 12);
        let mut rest = picks[1..].to_vec();
        rest.sort_unstable();
        assert_eq!(rest, [11, 13]);
    }

    #[test]
    fn the_draw_offers_one_group_per_character_in_id_order() {
        let pool = [
            candidate(4, 100, 3),
            candidate(1, 100, 1),
            candidate(3, 100, 2),
            candidate(2, 100, 1),
        ];

        let drawn = draw_candidates(&pool, 4, &mut rng(5));

        let ids: Vec<u32> = drawn.iter().map(|candidate| candidate.id).collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.is_sorted());
        assert!(ids.contains(&3) && ids.contains(&4));
        let characters: BTreeSet<u32> = drawn.iter().map(|candidate| candidate.character).collect();
        assert_eq!(characters.len(), 3);
    }

    #[test]
    fn the_draw_takes_groups_by_their_weight() {
        let pool = [candidate(1, 1, 1), candidate(2, 1_000_000, 2)];

        for seed in 0..20 {
            let drawn = draw_candidates(&pool, 1, &mut rng(seed));

            assert_eq!(drawn, [candidate(2, 1_000_000, 2)], "seed {seed}");
        }
    }

    /// Group `n` brings character `n` and cards `100 + n` and `200 + n`.
    fn group(id: u32, weight: u32) -> GcgPickGroupRow {
        GcgPickGroupRow {
            id,
            character_id: id,
            cards: vec![100 + id, 200 + id],
            weight,
        }
    }

    fn groups(count: u32) -> Vec<GcgPickGroupRow> {
        (1..=count).map(|id| group(id, 100)).collect()
    }

    #[test]
    fn a_group_without_weight_or_unplayable_or_unlisted_is_never_drawn() {
        let groups = vec![group(1, 100), group(2, 0), group(3, 100), group(4, 100)];
        let tables = GcgTables {
            pick_groups: Table::from_rows("groups", groups).unwrap(),
            ..GcgTables::default()
        };
        let playable = BTreeSet::from([1, 2, 4]);

        let every_group = draw_pool(&tables, None, &playable);
        let listed = draw_pool(&tables, Some(&[1, 3, 99]), &playable);

        let ids = |pool: Vec<PickCandidate>| -> Vec<u32> { pool.iter().map(|c| c.id).collect() };
        assert_eq!(ids(every_group), [1, 4]);
        assert_eq!(ids(listed), [1]);
    }

    fn rule(business_type: u32, game_id: u32, match_id: u32, count: u32) -> GcgPickDraftRow {
        GcgPickDraftRow {
            business_type,
            game_id,
            match_id,
            rounds: three_rounds(),
            candidates: GcgPickCandidates {
                source: GcgPickSource::PickGroup,
                count,
                seen: Vec::new(),
            },
            drafts: 1,
        }
    }

    /// Journey stage 1001 plays game 1 and offers every group.
    fn tables_with(rules: Vec<GcgPickDraftRow>, group_count: u32) -> GcgTables {
        let stage = GcgPickStageRow {
            id: 1001,
            normal_level_id: 1,
            hard_level_id: 2,
            candidates: (1..=group_count).collect(),
        };

        GcgTables {
            pick_drafts: Table::from_rows("drafts", rules).unwrap(),
            pick_groups: Table::from_rows("groups", groups(group_count)).unwrap(),
            pick_stages: Table::from_rows("stages", vec![stage]).unwrap(),
            ..GcgTables::default()
        }
    }

    #[test]
    fn a_match_draft_is_found_by_match_id_and_a_journey_one_by_game_id() {
        let tables = tables_with(vec![rule(2, 7001, 41, 6), rule(13, 8101, 0, 6)], 6);

        let key = DraftKey::Match {
            match_id: 41,
            game_id: 7001,
        };
        let matched = find_rule(&tables, key, &every(6)).unwrap();
        let journey = tables_with(vec![rule(13, 1, 0, 6)], 6);
        let journey = find_rule(&journey, DraftKey::Game(1), &every(6)).unwrap();

        assert_eq!(matched.row.game_id, 7001);
        assert_eq!(journey.row.business_type, 13);
        assert_eq!(
            find_rule(&tables, DraftKey::Game(7001), &every(6)),
            Err(DraftRuleError::NoRule(DraftKey::Game(7001)))
        );
    }

    #[test]
    fn match_zero_takes_no_journey_row_and_a_game_key_only_a_journey_row() {
        let tables = tables_with(vec![rule(13, 1, 0, 6), rule(2, 2, 0, 6)], 6);
        let match_zero = DraftKey::Match {
            match_id: 0,
            game_id: 1,
        };

        assert_eq!(
            find_rule(&tables, match_zero, &every(6)),
            Err(DraftRuleError::NoRule(match_zero))
        );
        assert_eq!(
            find_rule(&tables, DraftKey::Game(2), &every(6)),
            Err(DraftRuleError::NoRule(DraftKey::Game(2)))
        );
    }

    #[test]
    fn a_journey_draft_draws_from_its_stage_s_list_and_only_playable_groups() {
        let mut tables = tables_with(vec![rule(13, 2, 0, 5)], 9);
        let stage = GcgPickStageRow {
            id: 1001,
            normal_level_id: 1,
            hard_level_id: 2,
            candidates: vec![2, 3, 4, 5, 6, 7],
        };
        tables.pick_stages = Table::from_rows("stages", vec![stage]).unwrap();
        let mut playable = every(9);
        playable.remove(&4);

        let rule = find_rule(&tables, DraftKey::Game(2), &playable).unwrap();

        let ids: Vec<u32> = rule.pool.iter().map(|candidate| candidate.id).collect();
        assert_eq!(ids, [2, 3, 5, 6, 7]);
        playable.remove(&5);
        assert_eq!(
            find_rule(&tables, DraftKey::Game(2), &playable),
            Err(DraftRuleError::PoolTooSmall { pool: 4, count: 5 })
        );
    }

    #[test]
    fn a_draft_without_rules_a_known_pool_or_enough_groups_is_closed() {
        let mut unknown = rule(2, 1, 41, 6);
        unknown.candidates.source = GcgPickSource::Unknown;
        let big = rule(2, 1, 43, 7);
        let tables = tables_with(vec![unknown, big], 6);

        let key = |match_id| DraftKey::Match {
            match_id,
            game_id: 1,
        };
        let errors: Vec<DraftRuleError> = [DraftKey::Game(40), key(41), key(43)]
            .into_iter()
            .map(|key| find_rule(&tables, key, &every(6)).unwrap_err())
            .collect();

        assert_eq!(
            errors,
            [
                DraftRuleError::NoRule(DraftKey::Game(40)),
                DraftRuleError::UnknownSource,
                DraftRuleError::PoolTooSmall { pool: 6, count: 7 },
            ]
        );
    }

    #[test]
    fn a_picked_deck_is_each_group_s_character_then_its_cards() {
        let tables = tables_with(Vec::new(), 4);

        let deck = picked_deck(&tables, &[3, 1]);

        assert_eq!(deck.characters, [3, 1]);
        assert_eq!(deck.cards, [103, 203, 101, 201]);
    }

    #[test]
    fn each_picked_character_brings_six_cards_of_every_shown_group_within_the_copy_limit() {
        let mut tables = tables_with(Vec::new(), 4);
        tables.limits.copy_limit = 4;
        let shown = [1, 2, 3, 4];
        let shown_cards = BTreeSet::from([101, 102, 103, 104, 201, 202, 203, 204]);
        let mut deck = picked_deck(&tables, &[3, 1]);
        let mut next = 0;

        add_random_cards(&mut deck, &tables, &shown, &mut |bound| {
            next += 1;
            next % bound
        });

        assert_eq!(deck.cards.len(), 4 + 2 * RANDOM_CARDS_PER_CHARACTER);
        assert!(deck.cards.contains(&102), "{:?}", deck.cards);
        for card in &deck.cards {
            assert!(shown_cards.contains(card), "{card}");
            let copies = deck.cards.iter().filter(|other| *other == card).count();
            assert!(copies <= 4, "{card} x{copies}");
        }
    }

    #[test]
    fn three_picks_of_four_cards_reach_thirty_from_the_shown_groups_at_two_copies() {
        let four_cards = |id: u32| GcgPickGroupRow {
            cards: (1..=4).map(|card| id * 10 + card).collect(),
            ..group(id, 100)
        };
        let mut tables = tables_with(Vec::new(), 0);
        tables.pick_groups = Table::from_rows("groups", (1..=6).map(four_cards).collect()).unwrap();
        tables.limits.copy_limit = 2;
        let mut deck = picked_deck(&tables, &[1, 2, 3]);

        add_random_cards(&mut deck, &tables, &[1, 2, 3, 4, 5, 6], &mut |_| 0);

        assert_eq!(deck.cards.len(), 30);
    }

    #[test]
    fn a_talent_of_a_character_outside_the_deck_is_never_drawn() {
        let mut tables = tables_with(Vec::new(), 2);
        tables.limits.copy_limit = 10;
        let talents = [(201, 1), (202, 2)].map(|(id, related_character_id)| GcgDeckCardRow {
            id,
            related_character_id,
        });
        tables.deck_cards = Table::from_rows("deck cards", talents.to_vec()).unwrap();
        let mut deck = picked_deck(&tables, &[1]);
        let mut next = 0;

        add_random_cards(&mut deck, &tables, &[1, 2], &mut |bound| {
            next += 1;
            next % bound
        });

        assert_eq!(deck.cards.len(), 2 + RANDOM_CARDS_PER_CHARACTER);
        assert!(!deck.cards.contains(&202), "{:?}", deck.cards);
        assert!(deck.cards.contains(&102), "{:?}", deck.cards);
    }

    #[test]
    fn random_cards_stop_when_every_shown_card_is_at_its_limit() {
        let mut tables = tables_with(Vec::new(), 1);
        tables.limits.copy_limit = 2;
        let mut deck = picked_deck(&tables, &[1]);

        add_random_cards(&mut deck, &tables, &[1], &mut |_| 0);

        assert_eq!(deck.cards, [101, 201, 101, 201]);
    }

    fn edition_group(id: u32, weight: u32) -> GcgPickGroupRow {
        GcgPickGroupRow {
            id,
            character_id: id % 10_000,
            cards: vec![311_101],
            weight,
        }
    }

    const EDITION_IDS: [u32; 9] = [
        161_101, 162_101, 171_101, 171_102, 171_103, 171_104, 172_101, 172_102, 501_101,
    ];
    const NEWEST_EDITION: [u32; 6] = [171_101, 171_102, 171_103, 171_104, 172_101, 172_102];

    /// Editions 161 and 171 with their monster blocks, and a 501 block of ten card decks.
    fn edition_tables() -> GcgTables {
        let groups = EDITION_IDS.map(|id| edition_group(id, 100)).to_vec();

        GcgTables {
            pick_groups: Table::from_rows("groups", groups).unwrap(),
            ..GcgTables::default()
        }
    }

    fn every_edition() -> BTreeSet<u32> {
        EDITION_IDS.into()
    }

    #[test]
    fn a_heated_battle_match_without_an_overlay_row_takes_the_wiki_draft() {
        let tables = edition_tables();
        let key = DraftKey::Match {
            match_id: 109,
            game_id: 25,
        };

        let draft = find_rule(&tables, key, &every_edition()).unwrap().row;

        let rounds = [
            round(1, GcgPicker::First, 1, None),
            round(2, GcgPicker::Second, 2, None),
            round(3, GcgPicker::First, 2, None),
            round(4, GcgPicker::Second, 1, None),
        ];
        assert_eq!(draft.rounds, rounds);
        assert_eq!(
            (draft.business_type, draft.game_id, draft.match_id),
            (2, 25, 109)
        );
        let seen: Vec<u32> = draft.candidates.seen.iter().map(|seen| seen.id).collect();
        assert_eq!(seen, NEWEST_EDITION);
        assert_eq!(draft.candidates.count, 6);
        assert_eq!(draft.candidates.source, GcgPickSource::PickGroup);
        assert_eq!(
            find_rule(&GcgTables::default(), key, &every_edition()),
            Err(DraftRuleError::NoRule(key))
        );
    }

    #[test]
    fn a_wiki_draft_with_fewer_playable_characters_than_its_picks_is_closed() {
        let tables = edition_tables();
        let key = DraftKey::Match {
            match_id: 109,
            game_id: 25,
        };
        let mut playable = every_edition();
        playable.remove(&171_104);

        let closed = find_rule(&tables, key, &playable).unwrap_err();

        assert!(
            matches!(closed, DraftRuleError::Unfinishable(_)),
            "{closed:?}"
        );
    }

    #[test]
    fn an_overlay_row_overrides_the_wiki_draft_and_a_journey_has_no_wiki_draft() {
        let mut tables = edition_tables();
        tables.pick_drafts = Table::from_rows("drafts", vec![rule(2, 25, 109, 6)]).unwrap();
        let key = DraftKey::Match {
            match_id: 109,
            game_id: 25,
        };

        let draft = find_rule(&tables, key, &every_edition()).unwrap();

        assert_eq!(draft.row.rounds, three_rounds());
        assert_eq!(
            find_rule(&tables, DraftKey::Game(25), &every_edition()),
            Err(DraftRuleError::NoRule(DraftKey::Game(25)))
        );
    }

    #[test]
    fn a_draft_listing_seen_ids_draws_only_those_groups() {
        let tables = edition_tables();
        let seen = |id| GcgPickSeen { id, drafts: 1 };
        let candidates = GcgPickCandidates {
            source: GcgPickSource::PickGroup,
            count: 5,
            seen: vec![seen(161_101), seen(501_101), seen(999_999)],
        };
        let key = DraftKey::Game(1);

        let listed = listed_ids(&tables, &candidates, key).unwrap();
        let pool = draw_pool(&tables, Some(&listed), &every_edition());

        let ids: Vec<u32> = pool.iter().map(|candidate| candidate.id).collect();
        assert_eq!(ids, [161_101, 501_101]);
    }
}
