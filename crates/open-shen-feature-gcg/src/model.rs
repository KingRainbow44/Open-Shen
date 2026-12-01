//! The card game's components and ids.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GCGGameBusinessType, GCGLevelType, GCGStartChallengeByCheckRewardReq, GCGStartChallengeReq,
};
use open_shen_types::UnixMillis;

/// A `GCGGameExcelConfigData` id; every level id is one too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GameId(pub u32);

/// A `GCGChallengeExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChallengeId(pub u32);

/// A `GCGDeckStorageExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeckSlot(pub u32);

/// A character or action card id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GcgCardId(pub u32);

/// The duel-time deck multi receives; back, field and faces come from the valid current deck.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GcgDeck {
    pub characters: Vec<GcgCardId>,
    pub cards: Vec<GcgCardId>,
    pub card_back: u32,
    pub field: u32,
    /// Each deck card's chosen face type, plain faces left out.
    pub card_faces: BTreeMap<GcgCardId, u32>,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GcgDeckSystem {
    pub cards: BTreeMap<GcgCardId, OwnedCard>,
    pub decks: BTreeMap<DeckSlot, Deck>,
    pub current: Option<DeckSlot>,
    pub unlocked_slots: BTreeSet<DeckSlot>,
    pub card_backs: BTreeSet<u32>,
    pub fields: BTreeSet<u32>,
}

impl GcgDeckSystem {
    pub fn owned(&self, card: GcgCardId) -> u32 {
        self.cards.get(&card).map_or(0, |owned| owned.count)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedCard {
    pub count: u32,
    /// Unlocked `GCGCardFaceType` values, as the client lists them.
    pub faces: BTreeSet<u32>,
    /// The chosen face type, 0 for the plain face.
    pub face: u32,
    pub proficiency: u32,
    pub proficiency_rewards: BTreeSet<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deck {
    pub name: String,
    pub characters: Vec<GcgCardId>,
    pub cards: Vec<GcgCardId>,
    pub card_back: u32,
    pub field: u32,
    pub created_at: UnixMillis,
    pub saved_at: UnixMillis,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GcgProgress {
    pub level: u32,
    pub exp: u32,
    pub level_rewards: BTreeSet<u32>,
    /// By `GCGMatchExcelConfigData` id.
    pub matches: BTreeMap<u32, MatchRecord>,
    pub ban_match_until: UnixMillis,
    pub ban_invite_until: UnixMillis,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchRecord {
    pub refuse_count: u32,
    pub punish_end: UnixMillis,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GcgChallenges {
    pub finished: BTreeMap<GameId, BTreeSet<ChallengeId>>,
    pub won: BTreeSet<GameId>,
    /// `GCGWorldLevelExcelConfigData` ids.
    pub world_unlocked: BTreeSet<u32>,
    /// `GCGBossLevelExcelConfigData` id to its unlocked levels.
    pub boss_unlocked: BTreeMap<u32, BTreeSet<GameId>>,
    pub guide_progress: BTreeMap<u32, u32>,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GcgTavern {
    /// Character level id to its unlocked levels.
    pub characters: BTreeMap<u32, BTreeSet<GameId>>,
    pub last_duel_won: bool,
    pub week: WeekState,
    pub scene: TavernScene,
}

/// Official `GCGTavernSceneBuilderBin` without `last_refresh_game_time`, which no 7.2 gate reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TavernScene {
    /// A `GCGSceneDistributionExcelConfigData` id; 0 before the first seating.
    pub distribution_id: u32,
    /// A `GCGSceneConstNpcExcelConfigData` id to its scene point.
    pub regulars: BTreeMap<u32, u32>,
}

/// Runtime only: official `last_refresh_time_`, so a relog may reseat the tavern at once.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgTavernRefreshed(pub UnixMillis);

/// Runtime only: official `GCGTavernInfo`; its duel flags go when the character is dismissed.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcgTavernInvite {
    pub character_id: u32,
    pub level_id: GameId,
    /// The seating's sit point, then its stand point once a duel settles; 0 without one.
    pub point_id: u32,
    /// From the owner's entry into the duel dungeon until they leave it.
    pub owner_in_duel: bool,
    pub last_duel_won: bool,
}

/// This week's guests, official `GCGWeekChallengeBin` without the GM fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeekState {
    /// 0 until the first refresh.
    pub refreshed_at: UnixMillis,
    /// The level of the last refresh or refresh row change.
    pub refresh_level: u32,
    pub guests: Vec<WeekGuest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekGuest {
    /// A `GCGWeekLevelExcelConfigData` id, the packets' `npc_id`.
    pub id: u32,
    /// Fixed at unlock, from the level the player had then.
    pub level_id: GameId,
    pub unlocked: bool,
    /// Official `finish_time`: every challenge of its level done this week; 0 while not.
    pub finished_at: UnixMillis,
    /// Its tavern seat, a `GCGScenePointExcelConfigData` id; 0 while unseated.
    pub scene_point: u32,
}

impl WeekGuest {
    pub fn new(id: u32) -> Self {
        Self {
            id,
            level_id: GameId(0),
            unlocked: false,
            finished_at: UnixMillis(0),
            scene_point: 0,
        }
    }
}

/// The arena of one schedule; official 3.4 has none, built from the 7.2 client.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GcgArena {
    /// A `GCGArenaScheduleExcelConfigData` id; 0 while none is open or before the first roll over.
    pub schedule_id: u32,
    pub deck: Option<ArenaDeck>,
    pub in_challenge: bool,
    /// The current or last run's counts, zeroed by the next start.
    pub wins: u32,
    pub fails: u32,
    pub best_wins: u32,
    /// This schedule's finished runs, oldest first.
    pub runs: Vec<ArenaRun>,
    /// Past schedules that held a run, oldest first.
    pub history: Vec<ArenaHistory>,
}

/// A copy of a saved deck, so later edits of that deck leave the arena alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArenaDeck {
    pub name: String,
    pub characters: Vec<GcgCardId>,
    pub cards: Vec<GcgCardId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArenaRun {
    pub deck: ArenaDeck,
    pub wins: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArenaHistory {
    pub schedule_id: u32,
    pub best_wins: u32,
    pub runs: Vec<ArenaRun>,
}

/// A PvE start's `ActivityGCGPVEExcelConfigData` id and its affixes, one per list, 0 for none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PveChoice {
    pub level_id: u32,
    pub affixes: Vec<u32>,
}

/// The card game PvE activities from the 7.2 client; official 3.4 has none.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GcgPve {
    /// Challenge id to its best win.
    pub bests: BTreeMap<u32, PveBest>,
    /// The PvE duel created last, until it settles; an Endless Swarm or puzzle one has no affix.
    pub running: Option<PveDuel>,
    /// Endless Swarm stage id to its best score.
    pub infinite_bests: BTreeMap<u32, u32>,
    pub puzzles_won: BTreeSet<u32>,
}

/// Kept with the score, as `GCGPVEDetailInfo` echoes the game and affixes of each best.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PveBest {
    pub max_score: u32,
    pub game_id: GameId,
    pub affixes: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PveDuel {
    pub duel_id: u32,
    pub choice: PveChoice,
}

/// Saved, so a player who relogs mid-duel is told about it.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GcgActiveDuel {
    pub duel_id: u32,
    pub verify_code: u32,
    pub business: BusinessType,
    pub game_id: GameId,
    pub custom_params: Vec<u32>,
}

/// Runtime only, never saved.
#[derive(Component, Debug)]
pub struct GcgDuelLink {
    pub state: LinkState,
    /// Answered once multi created the duel, echoing the request.
    pub start: Option<(HandlerCtx, StartRequest)>,
    /// Op seq to the request awaiting its answer, in send order.
    pub pending_ops: VecDeque<(u32, HandlerCtx)>,
    pub pending_ask: VecDeque<HandlerCtx>,
}

impl GcgDuelLink {
    pub fn new(state: LinkState, start: Option<(HandlerCtx, StartRequest)>) -> Self {
        Self {
            state,
            start,
            pending_ops: VecDeque::new(),
            pending_ask: VecDeque::new(),
        }
    }

    /// The request answered by `op_seq`; older unanswered ones stay queued.
    pub fn take_op(&mut self, op_seq: u32) -> Option<HandlerCtx> {
        let index = self
            .pending_ops
            .iter()
            .position(|(seq, _)| *seq == op_seq)?;
        self.pending_ops.remove(index).map(|(_, ctx)| ctx)
    }
}

/// Each start request is answered with its own reply.
#[derive(Clone, Debug, PartialEq)]
pub enum StartRequest {
    Challenge(GCGStartChallengeReq),
    CheckReward(GCGStartChallengeByCheckRewardReq),
}

impl StartRequest {
    pub fn level_type(&self) -> GCGLevelType {
        match self {
            Self::Challenge(req) => req.level_type,
            Self::CheckReward(req) => req.level_type,
        }
    }

    pub fn level_id(&self) -> GameId {
        match self {
            Self::Challenge(req) => GameId(req.level_id),
            Self::CheckReward(req) => GameId(req.level_id),
        }
    }

    pub fn config_id(&self) -> u32 {
        match self {
            Self::Challenge(req) => req.config_id,
            Self::CheckReward(req) => req.config_id,
        }
    }
}

/// Runtime only (official saves it): official `recordPreLevelInfo`, what a restart plays again.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgPreLevel {
    pub level_type: GCGLevelType,
    pub level_id: GameId,
    pub config_id: u32,
}

/// Runtime only: official keeps the last rename per session, not per deck.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgDeckRenamed(pub UnixMillis);

/// Runtime only: official keeps the last save attempt per session, across every slot.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgDeckSaved(pub UnixMillis);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Creating,
    Loading,
    Running,
    Settling,
}

/// `GCGGameBusinessType` without `Gm` and `ActivityJourney`, which are not offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusinessType {
    Match,
    Pvp,
    TavernChallenge,
    ConstChallenge,
    WorldChallenge,
    BossChallenge,
    WeekChallenge,
    BreakChallenge,
    Quest,
    GuideGroup,
    Other,
    Arena,
    PveActivity,
    ActivityJourney,
    PveInfinite,
    PvePuzzle,
}

/// The 7.2 client's `GCG_GAME_ACTIVITY_PVE_INFINITE`; the base schema stops at `ARENA`.
const PVE_INFINITE_WIRE: GCGGameBusinessType = GCGGameBusinessType(16);
/// The 7.2 client's `GCG_GAME_ACTIVITY_PVE_PUZZLE`.
const PVE_PUZZLE_WIRE: GCGGameBusinessType = GCGGameBusinessType(17);

impl BusinessType {
    pub fn wire(self) -> GCGGameBusinessType {
        match self {
            Self::Match => GCGGameBusinessType::MATCH,
            Self::Pvp => GCGGameBusinessType::PVP,
            Self::TavernChallenge => GCGGameBusinessType::TAVERN_CHALLENGE,
            Self::ConstChallenge => GCGGameBusinessType::CONST_CHALLENGE,
            Self::WorldChallenge => GCGGameBusinessType::WORLD_CHALLENGE,
            Self::BossChallenge => GCGGameBusinessType::BOSS_CHALLENGE,
            Self::WeekChallenge => GCGGameBusinessType::WEEK_CHALLENGE,
            Self::BreakChallenge => GCGGameBusinessType::BREAK_CHALLENGE,
            Self::Quest => GCGGameBusinessType::QUEST,
            Self::GuideGroup => GCGGameBusinessType::GUIDE_GROUP,
            Self::Other => GCGGameBusinessType::OTHER,
            Self::Arena => GCGGameBusinessType::ARENA,
            Self::PveActivity => GCGGameBusinessType::PVE_ACTIVITY,
            Self::ActivityJourney => GCGGameBusinessType::ACTIVITY_JOURNEY,
            Self::PveInfinite => PVE_INFINITE_WIRE,
            Self::PvePuzzle => PVE_PUZZLE_WIRE,
        }
    }

    /// `None` for `Gm` and anything unknown.
    pub fn from_wire(wire: u32) -> Option<Self> {
        const ALL: [BusinessType; 16] = [
            BusinessType::Match,
            BusinessType::Pvp,
            BusinessType::TavernChallenge,
            BusinessType::ConstChallenge,
            BusinessType::WorldChallenge,
            BusinessType::BossChallenge,
            BusinessType::WeekChallenge,
            BusinessType::BreakChallenge,
            BusinessType::Quest,
            BusinessType::GuideGroup,
            BusinessType::Other,
            BusinessType::Arena,
            BusinessType::PveActivity,
            BusinessType::ActivityJourney,
            BusinessType::PveInfinite,
            BusinessType::PvePuzzle,
        ];
        ALL.into_iter()
            .find(|business| u32::try_from(business.wire().0).ok() == Some(wire))
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ClientSeq, Uid};

    use super::*;

    fn ctx(seq: u32) -> HandlerCtx {
        HandlerCtx {
            uid: Uid(1),
            player: Entity::PLACEHOLDER,
            client_seq: ClientSeq(seq),
            sent_ms: None,
        }
    }

    #[test]
    fn an_operation_answer_retires_the_request_with_its_op_seq() {
        let mut link = GcgDuelLink::new(LinkState::Running, None);
        link.pending_ops.push_back((4, ctx(40)));
        link.pending_ops.push_back((5, ctx(50)));

        let answered = link.take_op(5).unwrap();

        assert_eq!(answered.client_seq, ClientSeq(50));
        assert_eq!(link.pending_ops.len(), 1);
    }

    #[test]
    fn an_unmatched_operation_answer_is_dropped() {
        let mut link = GcgDuelLink::new(LinkState::Running, None);
        link.pending_ops.push_back((4, ctx(40)));

        assert!(link.take_op(9).is_none());
        assert_eq!(link.pending_ops.len(), 1);
    }

    #[test]
    fn business_type_maps_to_its_proto_number() {
        assert_eq!(BusinessType::Match.wire().0, 2);
        assert_eq!(BusinessType::Pvp.wire().0, 3);
        assert_eq!(BusinessType::WorldChallenge.wire().0, 6);
        assert_eq!(BusinessType::Other.wire().0, 12);
        assert_eq!(
            BusinessType::from_wire(7),
            Some(BusinessType::BossChallenge)
        );
        assert_eq!(BusinessType::from_wire(1), None);
        assert_eq!(
            BusinessType::from_wire(13),
            Some(BusinessType::ActivityJourney)
        );
        assert_eq!(BusinessType::from_wire(14), Some(BusinessType::PveActivity));
        assert_eq!(BusinessType::from_wire(15), Some(BusinessType::Arena));
    }

    #[test]
    fn the_7_2_pve_stage_kinds_map_past_the_base_schema() {
        assert_eq!(BusinessType::PveInfinite.wire().0, 16);
        assert_eq!(BusinessType::PvePuzzle.wire().0, 17);
        assert_eq!(BusinessType::from_wire(16), Some(BusinessType::PveInfinite));
        assert_eq!(BusinessType::from_wire(17), Some(BusinessType::PvePuzzle));
        assert_eq!(BusinessType::from_wire(18), None);
    }
}
