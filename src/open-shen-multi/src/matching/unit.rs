use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use open_shen_transport::ServerId;
use open_shen_types::{DungeonId, Uid};

/// The unit's host uid, as officially.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct MatchUnitId(pub(crate) Uid);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum MatchKind {
    Dungeon(DungeonId),
    /// `MpPlayMatchExcelConfigData` id.
    MpPlay(u32),
    /// `MatchExcelConfigData` id.
    General(u32),
    /// `GCGMatchExcelConfigData` id.
    Gcg(u32),
}

impl MatchKind {
    /// Dungeon and mp play offer single players to hosts; general and card game form teams.
    pub(crate) const fn forms_teams(self) -> bool {
        matches!(self, Self::General(_) | Self::Gcg(_))
    }

    pub(crate) const fn target(self) -> u32 {
        match self {
            Self::Dungeon(dungeon) => dungeon.0,
            Self::MpPlay(id) | Self::General(id) | Self::Gcg(id) => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MatchPlayer {
    pub(crate) uid: Uid,
    pub(crate) game: ServerId,
    pub(crate) nickname: String,
    pub(crate) level: u32,
    pub(crate) world_level: u32,
    pub(crate) name_card_id: u32,
    pub(crate) signature: String,
    pub(crate) head_avatar_id: u32,
    pub(crate) head_costume_id: u32,
    pub(crate) blacklist: Vec<Uid>,
    /// Official `hide_and_seek_hider_count`: a matched hide and seek's hunter has the most.
    pub(crate) hider_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Identity {
    None,
    Host,
    /// Offered to that host and not yet answered.
    Guest(MatchUnitId),
}

/// An agreed guest on its way to the host's world; its level feeds the new player rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) since: Instant,
    pub(crate) level: u32,
}

/// A card game unit's duel deck, and the AI deck an AI fallback would use (none for plain PvP).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GcgUnit {
    pub(crate) deck: Vec<u8>,
    pub(crate) ai_deck: Option<u32>,
    /// The game its match plays; 0 is the default PvP game.
    pub(crate) game_id: u32,
    pub(crate) ai_after: Option<Duration>,
    /// A pick game's team drafts its decks before the duel.
    pub(crate) pick: bool,
    /// The duel's `GCGGameBusinessType`; 0 is `MATCH`.
    pub(crate) business_type: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MatchUnit {
    pub(crate) id: MatchUnitId,
    pub(crate) kind: MatchKind,
    /// Host first; the players in its world.
    pub(crate) players: Vec<MatchPlayer>,
    pub(crate) wants_host: bool,
    pub(crate) identity: Identity,
    /// Reset on rematch.
    pub(crate) begin: Instant,
    /// A guest's offer time, or when a host opened its team.
    pub(crate) joined_team: Option<Instant>,
    pub(crate) rematches: u32,
    pub(crate) slots: BTreeMap<Uid, Slot>,
    /// A host's guests offered and not yet answered.
    pub(crate) offered: BTreeSet<MatchUnitId>,
    pub(crate) synced: Instant,
    pub(crate) gcg: Option<GcgUnit>,
    /// Official `GeneralMatchUnit::param_set_`: a general team draws one its units share.
    pub(crate) params: BTreeSet<u32>,
}

impl MatchUnit {
    /// Keyed by `host`, who leads `players` in the unit.
    pub(crate) fn new(
        kind: MatchKind,
        host: MatchPlayer,
        others: Vec<MatchPlayer>,
        wants_host: bool,
        now: Instant,
    ) -> Self {
        let id = MatchUnitId(host.uid);
        let mut players = vec![host];
        players.extend(others);

        Self {
            id,
            kind,
            players,
            wants_host,
            identity: Identity::None,
            begin: now,
            joined_team: None,
            rematches: 0,
            slots: BTreeMap::new(),
            offered: BTreeSet::new(),
            synced: now,
            gcg: None,
            params: BTreeSet::new(),
        }
    }

    pub(crate) fn host(&self) -> &MatchPlayer {
        &self.players[0]
    }

    pub(crate) fn holds(&self, uid: Uid) -> bool {
        self.players.iter().any(|player| player.uid == uid)
    }

    /// Players, slots and offered guests, as official `getPossiblePlayerCount`.
    pub(crate) fn possible_players(&self) -> usize {
        self.players.len() + self.slots.len() + self.offered.len()
    }

    /// Back to waiting, as official `MatchUnitBase::rematch`.
    pub(crate) fn rematch(&mut self, now: Instant) {
        self.identity = Identity::None;
        self.begin = now;
        self.joined_team = None;
        self.rematches += 1;
    }
}

/// `MatchNewRuleExcelConfigData` for the dungeon, enabled and past its `minLevel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NewPlayerRule {
    pub(crate) level_boundary: u32,
    pub(crate) time_boundary: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PoolRules {
    /// A host's world cap, or a team's size.
    pub(crate) max_players: u8,
    /// A team forms from this many, a general team below `max_players`.
    pub(crate) min_players: u8,
    pub(crate) guest_confirm: Duration,
    pub(crate) rematch_limit: u32,
    pub(crate) slot: Duration,
    pub(crate) host_timeout: Duration,
    pub(crate) sync_timeout: Duration,
    pub(crate) team_confirm: Duration,
    pub(crate) new_player: Option<NewPlayerRule>,
}
