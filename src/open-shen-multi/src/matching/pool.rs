use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use open_shen_types::Uid;
use rand::seq::IndexedRandom;
use rand::{Rng, RngExt};

use super::unit::{Identity, MatchKind, MatchPlayer, MatchUnit, MatchUnitId, PoolRules, Slot};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TeamId(pub(crate) NonZeroU32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MatchEffect {
    Started {
        uids: Vec<Uid>,
        estimate: Duration,
    },
    Host {
        host: Uid,
    },
    GuestOffered {
        guest: Uid,
        host: Uid,
        deadline: Instant,
    },
    GuestAgreed {
        guest: Uid,
        host: Uid,
    },
    /// `param`: a general team's draw from the params its units share, 0 with none.
    TeamConfirm {
        team: TeamId,
        members: Vec<MatchPlayer>,
        deadline: Instant,
        param: u32,
        ai_seat: bool,
    },
    /// `agreed` just agreed; `Uid(0)` is the AI seat, as officially.
    Agreed {
        team: TeamId,
        uids: Vec<Uid>,
        agreed: Vec<Uid>,
    },
    /// `uids` did not agree and are out; `requeued` wait again.
    Dismissed {
        team: TeamId,
        uids: Vec<Uid>,
        reason: RemoveReason,
        requeued: Vec<Uid>,
    },
    TeamFormed {
        team: TeamId,
        kind: MatchKind,
        members: Vec<Uid>,
    },
    Removed {
        uids: Vec<Uid>,
        reason: RemoveReason,
    },
    Requeued {
        uids: Vec<Uid>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemoveReason {
    Cancelled,
    Logout,
    Interrupted,
    Refused,
    ConfirmTimeout,
    Finished,
    Timeout,
    Failed,
    Transferred,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum MatchError {
    #[error("unit has {0} players, pool allows {1}")]
    TooManyPlayers(usize, u8),
    #[error("{0} is already queued")]
    AlreadyQueued(Uid),
    #[error("{0} has no unit")]
    NoSuchUnit(Uid),
    #[error("{0} has no confirm prompt open")]
    NotConfirming(Uid),
    #[error("{0} does not host")]
    NotHosting(Uid),
}

/// Official `processMatchUnitWithoutTeam` stops collecting at this many waiting units.
const MAX_WAITING_PER_PASS: usize = 2000;
/// Official `selectSuitableMatchTeam` draws this many candidate hosts.
const CANDIDATE_SAMPLE: usize = 20;
/// The AI seat's uid in `Agreed`, as official `aiConfirm` sends it.
const AI_SEAT: Uid = Uid(0);

/// Official `MatchCostTimeInfo`: the last 100 waits, guessed at 30 min below 50 samples.
#[derive(Debug, Default)]
struct Waits {
    samples: VecDeque<Duration>,
}

impl Waits {
    const KEPT: usize = 100;
    const TRUSTED: usize = 50;
    const GUESS: Duration = Duration::from_secs(1800);

    fn record(&mut self, wait: Duration) {
        if self.samples.len() == Self::KEPT {
            self.samples.pop_front();
        }
        self.samples.push_back(wait);
    }

    fn estimate(&self) -> Duration {
        if self.samples.len() < Self::TRUSTED {
            return Self::GUESS;
        }

        let total: u64 = self.samples.iter().map(Duration::as_secs).sum();
        let average = total / self.samples.len() as u64;

        Duration::from_secs(average.max(1))
    }
}

#[derive(Debug)]
struct Team {
    members: Vec<MatchUnitId>,
    deadline: Instant,
    agreed: BTreeSet<Uid>,
    ai: Option<AiSeat>,
}

#[derive(Clone, Copy, Debug)]
struct AiSeat {
    agrees_at: Instant,
    agreed: bool,
}

/// One official match pool: host and guest placement, or team confirmation.
#[derive(Debug)]
pub(crate) struct Pool {
    kind: MatchKind,
    rules: PoolRules,
    units: BTreeMap<MatchUnitId, MatchUnit>,
    teams: BTreeMap<TeamId, Team>,
    last_team: u32,
    waits: Waits,
}

impl Pool {
    pub(crate) fn new(kind: MatchKind, rules: PoolRules) -> Self {
        Self {
            kind,
            rules,
            units: BTreeMap::new(),
            teams: BTreeMap::new(),
            last_team: 0,
            waits: Waits::default(),
        }
    }

    /// Whether `uid` plays in any unit of this pool.
    pub(crate) fn holds(&self, uid: Uid) -> bool {
        self.units.values().any(|unit| unit.holds(uid))
    }

    pub(crate) fn players(&self) -> impl Iterator<Item = Uid> + '_ {
        let units = self.units.values();
        units.flat_map(|unit| unit.players.iter().map(|player| player.uid))
    }

    /// Nothing queued and no wait sample, so dropping it loses nothing.
    pub(crate) fn is_idle(&self) -> bool {
        self.units.is_empty() && self.teams.is_empty() && self.waits.samples.is_empty()
    }

    pub(crate) fn has_unit(&self, uid: Uid) -> bool {
        self.units.contains_key(&MatchUnitId(uid))
    }

    pub(crate) fn add(
        &mut self,
        mut unit: MatchUnit,
        now: Instant,
    ) -> Result<Vec<MatchEffect>, MatchError> {
        if let Some(queued) = unit.players.iter().find(|player| self.holds(player.uid)) {
            return Err(MatchError::AlreadyQueued(queued.uid));
        }
        let cap = self.unit_cap();
        if unit.players.len() > usize::from(cap) {
            return Err(MatchError::TooManyPlayers(unit.players.len(), cap));
        }

        unit.begin = now;
        unit.synced = now;
        let started = MatchEffect::Started {
            uids: vec![unit.id.0],
            estimate: self.waits.estimate(),
        };
        self.units.insert(unit.id, unit);

        Ok(vec![started])
    }

    pub(crate) fn remove(
        &mut self,
        uid: Uid,
        reason: RemoveReason,
    ) -> Result<Vec<MatchEffect>, MatchError> {
        let id = MatchUnitId(uid);
        if !self.units.contains_key(&id) {
            return Err(MatchError::NoSuchUnit(uid));
        }

        let mut effects = Vec::new();
        match self.team_of(id) {
            Some(team) => self.dismiss(team, &[id], reason, &mut effects),
            None => self.drop_unit(id, reason, &mut effects),
        }

        Ok(effects)
    }

    pub(crate) fn confirm(
        &mut self,
        uid: Uid,
        agree: bool,
        now: Instant,
    ) -> Result<Vec<MatchEffect>, MatchError> {
        let id = MatchUnitId(uid);
        let Some(unit) = self.units.get(&id) else {
            return Err(MatchError::NoSuchUnit(uid));
        };

        let mut effects = Vec::new();
        if let Some(team) = self.team_of(id) {
            self.confirm_team(team, id, agree, &mut effects);
        } else if let Identity::Guest(host) = unit.identity {
            self.confirm_guest(id, host, agree, now, &mut effects);
        } else {
            return Err(MatchError::NotConfirming(uid));
        }

        Ok(effects)
    }

    /// The host's game reports a player entering or leaving its world.
    pub(crate) fn member(&mut self, host: Uid, uid: Uid, joined: bool) -> Result<(), MatchError> {
        let Some(unit) = self.units.get_mut(&MatchUnitId(host)) else {
            return Err(MatchError::NoSuchUnit(host));
        };
        if unit.identity != Identity::Host {
            return Err(MatchError::NotHosting(host));
        }

        let slot = unit.slots.remove(&uid);
        if !joined {
            if uid != host {
                unit.players.retain(|player| player.uid != uid);
            }
            return Ok(());
        }

        if !unit.holds(uid) {
            // Only the level is known until the host's next sync brings the profile.
            let arrived = MatchPlayer {
                uid,
                game: unit.host().game,
                nickname: String::new(),
                level: slot.map_or(0, |slot| slot.level),
                world_level: 0,
                name_card_id: 0,
                signature: String::new(),
                head_avatar_id: 0,
                head_costume_id: 0,
                blacklist: Vec::new(),
                hider_count: 0,
            };
            unit.players.push(arrived);
        }

        Ok(())
    }

    /// Refreshes the unit's sync time and the profiles of the players it already holds.
    pub(crate) fn sync(
        &mut self,
        uid: Uid,
        players: Vec<MatchPlayer>,
        now: Instant,
    ) -> Result<(), MatchError> {
        let Some(unit) = self.units.get_mut(&MatchUnitId(uid)) else {
            return Err(MatchError::NoSuchUnit(uid));
        };

        unit.synced = now;
        for fresh in players {
            let known = unit
                .players
                .iter_mut()
                .find(|player| player.uid == fresh.uid);
            if let Some(known) = known {
                *known = fresh;
            }
        }

        Ok(())
    }

    /// Expiries first, then placement, as one official `dealMatch` pass.
    pub(crate) fn tick(&mut self, now: Instant, rng: &mut impl Rng) -> Vec<MatchEffect> {
        let mut effects = Vec::new();
        if self.kind.forms_teams() {
            self.expire_waiting(now, &mut effects);
            self.refresh_teams(now, &mut effects);
            self.form_teams(now, rng, &mut effects);
        } else {
            self.expire_hosts_and_guests(now, &mut effects);
            self.place(now, rng, &mut effects);
        }

        effects
    }

    /// A card game unit is one player, as official `GCGMatchUnit::initMaxPlayers`.
    fn unit_cap(&self) -> u8 {
        match self.kind {
            MatchKind::Gcg(_) => 1,
            _ => self.rules.max_players,
        }
    }

    /// Takes a unit out of the pool and out of the host it was offered to.
    fn drop_unit(&mut self, id: MatchUnitId, reason: RemoveReason, effects: &mut Vec<MatchEffect>) {
        let Some(unit) = self.units.remove(&id) else {
            return;
        };

        if let Identity::Guest(host) = unit.identity {
            self.withdraw_offer(host, id);
        }
        effects.push(MatchEffect::Removed {
            uids: vec![id.0],
            reason,
        });
    }

    fn withdraw_offer(&mut self, host: MatchUnitId, guest: MatchUnitId) {
        if let Some(host) = self.units.get_mut(&host) {
            host.offered.remove(&guest);
        }
    }

    fn expire_hosts_and_guests(&mut self, now: Instant, effects: &mut Vec<MatchEffect>) {
        let ids: Vec<MatchUnitId> = self.units.keys().copied().collect();
        for id in ids {
            let Some(unit) = self.units.get_mut(&id) else {
                continue;
            };

            if now > unit.synced + self.rules.sync_timeout {
                self.drop_unit(id, RemoveReason::Failed, effects);
                continue;
            }
            match unit.identity {
                Identity::None => {}
                Identity::Host => {
                    let slot = self.rules.slot;
                    unit.slots.retain(|_, held| now <= held.since + slot);
                    let alone = unit.offered.is_empty();
                    let full = unit.players.len() >= usize::from(self.rules.max_players);
                    let waited = now > unit.begin + self.rules.host_timeout;
                    let no_slots = unit.slots.is_empty();
                    if alone && full {
                        self.drop_unit(id, RemoveReason::Finished, effects);
                    } else if alone && waited && no_slots {
                        self.drop_unit(id, RemoveReason::Timeout, effects);
                    }
                }
                Identity::Guest(host) => {
                    let offered = unit.joined_team.unwrap_or(unit.begin);
                    if now <= offered + self.rules.guest_confirm {
                        continue;
                    }
                    if unit.rematches > self.rules.rematch_limit {
                        self.drop_unit(id, RemoveReason::Failed, effects);
                        continue;
                    }

                    unit.rematch(now);
                    self.withdraw_offer(host, id);
                    effects.push(MatchEffect::Requeued { uids: vec![id.0] });
                }
            }
        }
    }

    fn place(&mut self, now: Instant, rng: &mut impl Rng, effects: &mut Vec<MatchEffect>) {
        let waiting = self
            .units
            .values()
            .filter(|unit| unit.identity == Identity::None)
            .take(MAX_WAITING_PER_PASS);
        let (singles, hosts): (Vec<&MatchUnit>, Vec<&MatchUnit>) =
            waiting.partition(|unit| unit.players.len() == 1 && !unit.wants_host);
        let singles: Vec<MatchUnitId> = singles.into_iter().map(|unit| unit.id).collect();
        let hosts: Vec<MatchUnitId> = hosts.into_iter().map(|unit| unit.id).collect();

        for host in hosts {
            self.open_team(host, now, effects);
        }
        for guest in singles {
            match self.best_host(guest, now, rng) {
                Some(host) => self.offer(guest, host, now, effects),
                None => self.open_team(guest, now, effects),
            }
        }
    }

    fn open_team(&mut self, id: MatchUnitId, now: Instant, effects: &mut Vec<MatchEffect>) {
        let unit = self
            .units
            .get_mut(&id)
            .expect("placed units are in the pool");
        unit.identity = Identity::Host;
        unit.joined_team = Some(now);
        effects.push(MatchEffect::Host { host: id.0 });
    }

    fn offer(
        &mut self,
        guest: MatchUnitId,
        host: MatchUnitId,
        now: Instant,
        effects: &mut Vec<MatchEffect>,
    ) {
        let unit = self
            .units
            .get_mut(&guest)
            .expect("placed units are in the pool");
        unit.identity = Identity::Guest(host);
        unit.joined_team = Some(now);
        self.waits.record(now.saturating_duration_since(unit.begin));

        let team = self
            .units
            .get_mut(&host)
            .expect("candidate hosts are in the pool");
        team.offered.insert(guest);
        effects.push(MatchEffect::GuestOffered {
            guest: guest.0,
            host: host.0,
            deadline: now + self.rules.guest_confirm,
        });
    }

    /// Official `selectSuitableMatchTeam` then `computeBestMatchTeam`; `None` hosts alone.
    fn best_host(
        &self,
        guest: MatchUnitId,
        now: Instant,
        rng: &mut impl Rng,
    ) -> Option<MatchUnitId> {
        let guest = &self.units[&guest];
        let hosts: Vec<MatchUnitId> = self
            .units
            .values()
            .filter(|unit| unit.identity == Identity::Host)
            .map(|unit| unit.id)
            .collect();
        let fitting: Vec<&MatchUnit> = hosts
            .sample(rng, CANDIDATE_SAMPLE)
            .map(|id| &self.units[id])
            .filter(|host| self.fits(guest, host))
            .collect();

        let max_players = usize::from(self.rules.max_players);
        let Some(rule) = self.rules.new_player.filter(|_| max_players > 1) else {
            return best_by_world_level(&fitting);
        };

        let guest_is_old = guest.host().level >= rule.level_boundary;
        let context = NewRuleContext {
            max_players,
            time_boundary_secs: rule.time_boundary.as_secs(),
            guest_is_old,
        };
        let mut best: Option<(&MatchUnit, TeamView)> = None;
        for &host in &fitting {
            let view = self.view(host, now, rule.level_boundary);
            match best {
                Some((_, leader)) if !new_rule_before(view, leader, context) => {}
                _ => best = Some((host, view)),
            }
        }

        let (host, view) = best?;
        let last_slot = view.possible == max_players - 1;
        if !guest_is_old && last_slot && self.levels(host).all(|level| level < rule.level_boundary)
        {
            return None;
        }

        Some(host.id)
    }

    /// World level, room and blacklists both ways, as official `selectSuitableMatchTeam`.
    fn fits(&self, guest: &MatchUnit, host: &MatchUnit) -> bool {
        if host.host().world_level > guest.host().world_level
            || host.possible_players() >= usize::from(self.rules.max_players)
        {
            return false;
        }

        let team: Vec<&MatchPlayer> = self.team_players(host).collect();
        let guest_uids: Vec<Uid> = guest.players.iter().map(|player| player.uid).collect();
        let team_blocks = team
            .iter()
            .any(|player| player.blacklist.iter().any(|uid| guest_uids.contains(uid)));
        let guest_blocks = guest.players.iter().any(|player| {
            let blocked = |uid: &Uid| team.iter().any(|member| member.uid == *uid);
            player.blacklist.iter().any(blocked)
        });

        !team_blocks && !guest_blocks
    }

    /// The host's players, then those of the guests offered to it.
    fn team_players<'a>(&'a self, host: &'a MatchUnit) -> impl Iterator<Item = &'a MatchPlayer> {
        let offered = host.offered.iter().filter_map(|id| self.units.get(id));
        host.players
            .iter()
            .chain(offered.flat_map(|guest| guest.players.iter()))
    }

    /// Every player level in the host's team, slots included.
    fn levels<'a>(&'a self, host: &'a MatchUnit) -> impl Iterator<Item = u32> + 'a {
        let slots = host.slots.values().map(|slot| slot.level);
        self.team_players(host)
            .map(|player| player.level)
            .chain(slots)
    }

    fn view(&self, host: &MatchUnit, now: Instant, level_boundary: u32) -> TeamView {
        let created = host.joined_team.unwrap_or(host.begin);
        let old_players = self.levels(host).filter(|&level| level >= level_boundary);

        TeamView {
            wait_secs: now.saturating_duration_since(created).as_secs(),
            possible: host.possible_players(),
            old_players: old_players.count(),
        }
    }

    fn confirm_guest(
        &mut self,
        guest: MatchUnitId,
        host: MatchUnitId,
        agree: bool,
        now: Instant,
        effects: &mut Vec<MatchEffect>,
    ) {
        if !agree {
            self.drop_unit(guest, RemoveReason::Refused, effects);
            return;
        }

        let hosting = self
            .units
            .get(&host)
            .is_some_and(|unit| unit.identity == Identity::Host && unit.offered.contains(&guest));
        if !hosting {
            let unit = self
                .units
                .get_mut(&guest)
                .expect("confirmed units are in the pool");
            unit.rematch(now);
            self.withdraw_offer(host, guest);
            effects.push(MatchEffect::Requeued {
                uids: vec![guest.0],
            });
            return;
        }

        let unit = self
            .units
            .remove(&guest)
            .expect("confirmed units are in the pool");
        let slot = Slot {
            since: now,
            level: unit.host().level,
        };
        let team = self.units.get_mut(&host).expect("checked above");
        team.offered.remove(&guest);
        team.slots.insert(guest.0, slot);
        effects.push(MatchEffect::GuestAgreed {
            guest: guest.0,
            host: host.0,
        });
    }

    fn team_of(&self, id: MatchUnitId) -> Option<TeamId> {
        let mut teams = self.teams.iter();
        teams
            .find(|(_, team)| team.members.contains(&id))
            .map(|(&team, _)| team)
    }

    fn member_uids(&self, team: TeamId) -> Vec<Uid> {
        self.teams[&team].members.iter().map(|id| id.0).collect()
    }

    fn confirm_team(
        &mut self,
        team: TeamId,
        id: MatchUnitId,
        agree: bool,
        effects: &mut Vec<MatchEffect>,
    ) {
        if !agree {
            self.dismiss(team, &[id], RemoveReason::Refused, effects);
            return;
        }

        let uids = self.member_uids(team);
        let confirming = self.teams.get_mut(&team).expect("found by team_of");
        if !confirming.agreed.insert(id.0) {
            return;
        }

        effects.push(MatchEffect::Agreed {
            team,
            uids,
            agreed: vec![id.0],
        });
        self.form_if_agreed(team, effects);
    }

    /// Every player agreed, and the AI seat if there is one: the units leave as one team.
    fn form_if_agreed(&mut self, team: TeamId, effects: &mut Vec<MatchEffect>) {
        let confirming = &self.teams[&team];
        let players_agreed = confirming
            .members
            .iter()
            .all(|id| confirming.agreed.contains(&id.0));
        let ai_agreed = confirming.ai.is_none_or(|seat| seat.agreed);
        if !players_agreed || !ai_agreed {
            return;
        }

        let formed = self.teams.remove(&team).expect("checked above");
        for id in &formed.members {
            self.units.remove(id);
        }
        effects.push(MatchEffect::TeamFormed {
            team,
            kind: self.kind,
            members: formed.members.iter().map(|id| id.0).collect(),
        });
    }

    /// `out` leave the pool, the other members wait again where they stood.
    fn dismiss(
        &mut self,
        team: TeamId,
        out: &[MatchUnitId],
        reason: RemoveReason,
        effects: &mut Vec<MatchEffect>,
    ) {
        let dismissed = self.teams.remove(&team).expect("dismissed teams exist");
        for id in out {
            self.units.remove(id);
        }

        let requeued = dismissed.members.iter().filter(|id| !out.contains(id));
        effects.push(MatchEffect::Dismissed {
            team,
            uids: out.iter().map(|id| id.0).collect(),
            reason,
            requeued: requeued.map(|id| id.0).collect(),
        });
    }

    /// Official `isMatchTimeout` and sync check; `updateMatchTeam` skips a confirming team.
    fn expire_waiting(&mut self, now: Instant, effects: &mut Vec<MatchEffect>) {
        let expired: Vec<(MatchUnitId, RemoveReason)> = self
            .units
            .values()
            .filter(|unit| self.team_of(unit.id).is_none())
            .filter_map(|unit| {
                if now > unit.synced + self.rules.sync_timeout {
                    Some((unit.id, RemoveReason::Failed))
                } else if now > unit.begin + self.rules.host_timeout {
                    Some((unit.id, RemoveReason::Timeout))
                } else {
                    None
                }
            })
            .collect();
        for (id, reason) in expired {
            self.drop_unit(id, reason, effects);
        }
    }

    /// The AI seat agrees once its delay passed; a deadline drops whoever did not agree.
    fn refresh_teams(&mut self, now: Instant, effects: &mut Vec<MatchEffect>) {
        let teams: Vec<TeamId> = self.teams.keys().copied().collect();
        for team in teams {
            let uids = self.member_uids(team);
            let confirming = self.teams.get_mut(&team).expect("listed above");
            if let Some(seat) = confirming.ai.as_mut()
                && !seat.agreed
                && now >= seat.agrees_at
            {
                seat.agreed = true;
                effects.push(MatchEffect::Agreed {
                    team,
                    uids,
                    agreed: vec![AI_SEAT],
                });
                self.form_if_agreed(team, effects);
                continue;
            }

            if now <= confirming.deadline {
                continue;
            }
            let late: Vec<MatchUnitId> = confirming
                .members
                .iter()
                .filter(|id| !confirming.agreed.contains(&id.0))
                .copied()
                .collect();
            self.dismiss(team, &late, RemoveReason::ConfirmTimeout, effects);
        }
    }

    /// Official `processSingleMatchUnit` in uid order; leftovers confirm from the minimum.
    fn form_teams(&mut self, now: Instant, rng: &mut impl Rng, effects: &mut Vec<MatchEffect>) {
        let size = usize::from(self.rules.max_players);
        let waiting: Vec<MatchUnitId> = self
            .units
            .keys()
            .copied()
            .filter(|&id| self.team_of(id).is_none())
            .take(MAX_WAITING_PER_PASS)
            .collect();

        let mut forming: Vec<Forming> = Vec::new();
        for id in waiting {
            let unit = &self.units[&id];
            let count = unit.players.len();
            if count > size {
                continue;
            }
            let index = match join_forming(&mut forming, id, count, &unit.params, size) {
                Some(index) => index,
                None => {
                    forming.push(Forming {
                        members: vec![id],
                        players: count,
                        params: unit.params.clone(),
                    });
                    forming.len() - 1
                }
            };
            if forming[index].players == size {
                let team = forming.remove(index);
                self.open_forming(team, now, rng, effects);
            }
        }

        let min = usize::from(self.rules.min_players);
        for team in forming {
            if team.players >= min {
                self.open_forming(team, now, rng, effects);
            } else if let [alone] = team.members[..] {
                self.seat_ai(alone, now, rng, effects);
            }
        }
    }

    fn open_forming(
        &mut self,
        team: Forming,
        now: Instant,
        rng: &mut impl Rng,
        effects: &mut Vec<MatchEffect>,
    ) {
        let param = draw_param(team.params, rng);
        self.open_confirm(team.members, param, None, now, effects);
    }

    /// A late lone AI-deck or pick unit gets an AI seat.
    fn seat_ai(
        &mut self,
        alone: MatchUnitId,
        now: Instant,
        rng: &mut impl Rng,
        effects: &mut Vec<MatchEffect>,
    ) {
        let unit = &self.units[&alone];
        let ai_time = unit
            .gcg
            .as_ref()
            .filter(|gcg| gcg.ai_deck.is_some() || gcg.pick)
            .and_then(|gcg| gcg.ai_after);
        if ai_time.is_none_or(|after| now < unit.begin + after) {
            return;
        }

        let delay = Duration::from_secs(rng.random_range(1..=3));
        let seat = AiSeat {
            agrees_at: now + delay,
            agreed: false,
        };
        self.open_confirm(vec![alone], 0, Some(seat), now, effects);
    }

    fn open_confirm(
        &mut self,
        members: Vec<MatchUnitId>,
        param: u32,
        ai: Option<AiSeat>,
        now: Instant,
        effects: &mut Vec<MatchEffect>,
    ) {
        self.last_team = self.last_team.wrapping_add(1).max(1);
        let team = TeamId(NonZeroU32::new(self.last_team).expect("kept above zero"));
        let deadline = now + self.rules.team_confirm;
        let players = members
            .iter()
            .flat_map(|id| self.units[id].players.iter().cloned());
        effects.push(MatchEffect::TeamConfirm {
            team,
            members: players.collect(),
            deadline,
            param,
            ai_seat: ai.is_some(),
        });

        let confirming = Team {
            members,
            deadline,
            agreed: BTreeSet::new(),
            ai,
        };
        self.teams.insert(team, confirming);
    }
}

/// A general team being filled during one pass.
struct Forming {
    members: Vec<MatchUnitId>,
    players: usize,
    params: BTreeSet<u32>,
}

/// Official `joinCandidateTeam`: the unit joins the first team with room sharing a param.
fn join_forming(
    forming: &mut [Forming],
    id: MatchUnitId,
    count: usize,
    params: &BTreeSet<u32>,
    size: usize,
) -> Option<usize> {
    for (index, team) in forming.iter_mut().enumerate() {
        if team.players + count > size {
            continue;
        }
        let Some(shared) = shared_params(&team.params, params) else {
            continue;
        };
        team.members.push(id);
        team.players += count;
        team.params = shared;
        return Some(index);
    }

    None
}

/// Official `GeneralMatchTeam::addMatchUnit`: a team with params keeps only units sharing one.
fn shared_params(team: &BTreeSet<u32>, unit: &BTreeSet<u32>) -> Option<BTreeSet<u32>> {
    let shared: BTreeSet<u32> = team.intersection(unit).copied().collect();
    if !team.is_empty() && shared.is_empty() {
        return None;
    }

    Some(shared)
}

/// Official `GeneralMatchTeam::onMatchSucc`'s random pick; 0 without params.
fn draw_param(params: BTreeSet<u32>, rng: &mut impl Rng) -> u32 {
    let params: Vec<u32> = params.into_iter().collect();
    params.choose(rng).copied().unwrap_or(0)
}

/// A host's team as `DungeonMatchPool::computeBestMatchTeam` compares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TeamView {
    wait_secs: u64,
    possible: usize,
    old_players: usize,
}

/// The comparator's captures: the guest's side and the rule row.
#[derive(Clone, Copy, Debug)]
struct NewRuleContext {
    max_players: usize,
    time_boundary_secs: u64,
    guest_is_old: bool,
}

/// `lhs` ranks strictly before `rhs`, the official lambda ported as written.
fn new_rule_before(lhs: TeamView, rhs: TeamView, context: NewRuleContext) -> bool {
    let boundary = context.time_boundary_secs;
    let last = context.max_players - 1;
    let by_old_players = || {
        if context.guest_is_old {
            lhs.old_players < rhs.old_players
        } else {
            lhs.old_players > rhs.old_players
        }
    };
    let final_compare = || {
        if lhs.wait_secs != rhs.wait_secs {
            lhs.wait_secs > rhs.wait_secs
        } else if lhs.possible == rhs.possible {
            by_old_players()
        } else {
            lhs.possible < rhs.possible
        }
    };

    let (lhs_waited, rhs_waited) = (lhs.wait_secs >= boundary, rhs.wait_secs >= boundary);
    if lhs_waited != rhs_waited {
        return lhs_waited;
    }
    if lhs_waited {
        return final_compare();
    }

    let (lhs_room, rhs_room) = (lhs.possible < last, rhs.possible < last);
    if lhs_room != rhs_room {
        return lhs_room;
    }
    if lhs_room || lhs.old_players == rhs.old_players {
        return final_compare();
    }

    by_old_players()
}

/// Official `MatchPoolBase::computeBestMatchTeam`: highest world level, then fewest players.
fn best_by_world_level(hosts: &[&MatchUnit]) -> Option<MatchUnitId> {
    let mut best: Option<&MatchUnit> = None;
    for &host in hosts {
        let before = best.is_none_or(|leader| {
            let (level, leading) = (host.host().world_level, leader.host().world_level);
            if level == leading {
                host.possible_players() < leader.possible_players()
            } else {
                level > leading
            }
        });
        if before {
            best = Some(host);
        }
    }

    best.map(|host| host.id)
}

#[cfg(test)]
mod tests {
    use open_shen_transport::ServerId;
    use open_shen_types::DungeonId;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::super::unit::{GcgUnit, NewPlayerRule};
    use super::*;

    const DUNGEON: MatchKind = MatchKind::Dungeon(DungeonId(5101));
    const GCG: MatchKind = MatchKind::Gcg(1);
    const GENERAL: MatchKind = MatchKind::General(7);

    fn rules(max_players: u8) -> PoolRules {
        PoolRules {
            max_players,
            min_players: max_players,
            guest_confirm: Duration::from_secs(30),
            rematch_limit: 4,
            slot: Duration::from_secs(360),
            host_timeout: Duration::from_secs(3600),
            sync_timeout: Duration::from_secs(20),
            team_confirm: Duration::from_secs(60),
            new_player: None,
        }
    }

    fn player(uid: u32, world_level: u32) -> MatchPlayer {
        MatchPlayer {
            uid: Uid(uid),
            game: ServerId::new(4).unwrap(),
            nickname: format!("p{uid}"),
            level: 40,
            world_level,
            name_card_id: 210001,
            signature: format!("s{uid}"),
            head_avatar_id: 10000007,
            head_costume_id: 0,
            blacklist: Vec::new(),
            hider_count: 0,
        }
    }

    fn solo(kind: MatchKind, player: MatchPlayer, now: Instant) -> MatchUnit {
        MatchUnit::new(kind, player, Vec::new(), false, now)
    }

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    /// Keeps every pool unit synced so only the clock under test expires anything.
    fn sync_all(pool: &mut Pool, now: Instant) {
        let ids: Vec<Uid> = pool.units.keys().map(|id| id.0).collect();
        for uid in ids {
            pool.sync(uid, Vec::new(), now).unwrap();
        }
    }

    fn identity(pool: &Pool, uid: u32) -> Identity {
        pool.units[&MatchUnitId(Uid(uid))].identity
    }

    fn host_unit(pool: &mut Pool, host: MatchPlayer, now: Instant) {
        let mut unit = solo(pool.kind, host, now);
        unit.wants_host = true;
        pool.add(unit, now).unwrap();
    }

    fn offered_host(effects: &[MatchEffect], guest: u32) -> Option<Uid> {
        effects.iter().find_map(|effect| match effect {
            MatchEffect::GuestOffered {
                guest: offered,
                host,
                ..
            } if *offered == Uid(guest) => Some(*host),
            _ => None,
        })
    }

    #[test]
    fn adding_starts_the_unit_and_refuses_a_queued_player_or_too_many_players() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));

        let started = pool.add(solo(DUNGEON, player(1, 4), now), now).unwrap();
        let estimate = Duration::from_secs(1800);
        let expected = MatchEffect::Started {
            uids: vec![Uid(1)],
            estimate,
        };
        assert_eq!(started, [expected]);
        let again = MatchUnit::new(DUNGEON, player(2, 4), vec![player(1, 4)], false, now);
        assert_eq!(pool.add(again, now), Err(MatchError::AlreadyQueued(Uid(1))));
        let others = (3..7).map(|uid| player(uid, 4)).collect();
        let five = MatchUnit::new(DUNGEON, player(7, 4), others, false, now);
        assert_eq!(pool.add(five, now), Err(MatchError::TooManyPlayers(5, 4)));
    }

    #[test]
    fn a_unit_of_two_players_becomes_a_host() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        let pair = MatchUnit::new(DUNGEON, player(1, 4), vec![player(2, 4)], false, now);
        pool.add(pair, now).unwrap();
        host_unit(&mut pool, player(3, 4), now);

        let effects = pool.tick(now, &mut rng());
        assert!(effects.contains(&MatchEffect::Host { host: Uid(1) }));
        assert!(effects.contains(&MatchEffect::Host { host: Uid(3) }));
        assert_eq!(identity(&pool, 1), Identity::Host);
        assert_eq!(identity(&pool, 3), Identity::Host);
    }

    #[test]
    fn a_single_player_is_offered_to_the_highest_world_level_host_that_fits() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 3), now);
        host_unit(&mut pool, player(2, 5), now);
        let crowd = vec![player(31, 5), player(32, 5)];
        let two = MatchUnit::new(DUNGEON, player(3, 5), crowd, false, now);
        pool.add(two, now).unwrap();
        pool.tick(now, &mut rng());

        pool.add(solo(DUNGEON, player(9, 6), now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        assert_eq!(offered_host(&effects, 9), Some(Uid(2)));
        let deadline = now + Duration::from_secs(30);
        let offered = MatchEffect::GuestOffered {
            guest: Uid(9),
            host: Uid(2),
            deadline,
        };
        assert!(effects.contains(&offered));
        assert_eq!(identity(&pool, 9), Identity::Guest(MatchUnitId(Uid(2))));
    }

    #[test]
    fn a_host_above_the_guests_world_level_is_never_offered() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 6), now);
        pool.tick(now, &mut rng());

        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        assert_eq!(offered_host(&effects, 9), None);
        assert!(effects.contains(&MatchEffect::Host { host: Uid(9) }));
    }

    #[test]
    fn a_lower_world_level_single_hosts_apart_but_a_higher_one_joins_the_waiting_host() {
        let now = Instant::now();
        let (higher, lower) = (player(9, 8), player(12, 5));

        let mut pool = Pool::new(DUNGEON, rules(4));
        pool.add(solo(DUNGEON, higher.clone(), now), now).unwrap();
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, lower.clone(), now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        assert_eq!(effects, [MatchEffect::Host { host: Uid(12) }]);
        assert!(pool.tick(now, &mut rng()).is_empty());

        let mut pool = Pool::new(DUNGEON, rules(4));
        pool.add(solo(DUNGEON, lower, now), now).unwrap();
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, higher, now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        assert_eq!(offered_host(&effects, 9), Some(Uid(12)));
    }

    #[test]
    fn a_blacklist_either_way_keeps_a_guest_from_a_host() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        let mut blocks_guest = player(1, 5);
        blocks_guest.blacklist = vec![Uid(9)];
        host_unit(&mut pool, blocks_guest, now);
        host_unit(&mut pool, player(2, 5), now);
        pool.tick(now, &mut rng());
        let mut guest = player(9, 5);
        guest.blacklist = vec![Uid(2)];

        pool.add(solo(DUNGEON, guest, now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        assert_eq!(offered_host(&effects, 9), None);
        assert_eq!(identity(&pool, 9), Identity::Host);
    }

    #[test]
    fn no_fitting_host_makes_the_single_player_a_host() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();

        let effects = pool.tick(now, &mut rng());
        assert_eq!(effects, [MatchEffect::Host { host: Uid(9) }]);
    }

    #[test]
    fn an_agreed_guest_takes_a_slot_and_leaves_the_pool() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());

        let agreed = pool.confirm(Uid(9), true, now).unwrap();
        let expected = MatchEffect::GuestAgreed {
            guest: Uid(9),
            host: Uid(1),
        };
        assert_eq!(agreed, [expected]);
        assert!(!pool.has_unit(Uid(9)));
        let host = &pool.units[&MatchUnitId(Uid(1))];
        assert!(host.offered.is_empty());
        assert_eq!(host.slots[&Uid(9)].since, now);
        assert_eq!(
            pool.confirm(Uid(9), true, now),
            Err(MatchError::NoSuchUnit(Uid(9)))
        );
    }

    #[test]
    fn a_refusing_guest_is_removed_and_the_host_keeps_matching() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());

        let refused = pool.confirm(Uid(9), false, now).unwrap();
        let expected = MatchEffect::Removed {
            uids: vec![Uid(9)],
            reason: RemoveReason::Refused,
        };
        assert_eq!(refused, [expected]);
        assert!(!pool.has_unit(Uid(9)));
        pool.add(solo(DUNGEON, player(8, 5), now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        assert_eq!(offered_host(&effects, 8), Some(Uid(1)));
    }

    #[test]
    fn a_guest_agreeing_after_its_host_left_is_requeued() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());
        pool.remove(Uid(1), RemoveReason::Cancelled).unwrap();

        let later = now + Duration::from_secs(5);
        let agreed = pool.confirm(Uid(9), true, later).unwrap();
        assert_eq!(agreed, [MatchEffect::Requeued { uids: vec![Uid(9)] }]);
        let unit = &pool.units[&MatchUnitId(Uid(9))];
        assert_eq!(
            (unit.identity, unit.begin, unit.rematches),
            (Identity::None, later, 1)
        );
    }

    #[test]
    fn a_guest_that_does_not_confirm_in_30_s_is_rematched_with_a_fresh_begin() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());

        let on_time = now + Duration::from_secs(30);
        sync_all(&mut pool, on_time);
        assert!(pool.tick(on_time, &mut rng()).is_empty());
        let late = on_time + Duration::from_secs(1);
        sync_all(&mut pool, late);
        let effects = pool.tick(late, &mut rng());
        assert_eq!(effects[0], MatchEffect::Requeued { uids: vec![Uid(9)] });
        assert_eq!(offered_host(&effects, 9), Some(Uid(1)));
        let unit = &pool.units[&MatchUnitId(Uid(9))];
        assert_eq!((unit.begin, unit.rematches), (late, 1));
    }

    #[test]
    fn the_sixth_confirm_timeout_fails_the_guest() {
        let mut now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());

        for rematches in 1..=5 {
            now += Duration::from_secs(31);
            sync_all(&mut pool, now);
            let effects = pool.tick(now, &mut rng());
            assert_eq!(effects[0], MatchEffect::Requeued { uids: vec![Uid(9)] });
            assert_eq!(pool.units[&MatchUnitId(Uid(9))].rematches, rematches);
        }
        now += Duration::from_secs(31);
        sync_all(&mut pool, now);
        let effects = pool.tick(now, &mut rng());
        let failed = MatchEffect::Removed {
            uids: vec![Uid(9)],
            reason: RemoveReason::Failed,
        };
        assert_eq!(effects, [failed]);
        assert!(pool.units[&MatchUnitId(Uid(1))].offered.is_empty());
    }

    #[test]
    fn an_agreed_guests_slot_expires_after_360_s() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(2));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());
        pool.confirm(Uid(9), true, now).unwrap();

        let kept = now + Duration::from_secs(360);
        sync_all(&mut pool, kept);
        pool.add(solo(DUNGEON, player(8, 5), kept), kept).unwrap();
        let effects = pool.tick(kept, &mut rng());
        assert_eq!(offered_host(&effects, 8), None);
        assert!(pool.units[&MatchUnitId(Uid(1))].slots.contains_key(&Uid(9)));

        let expired = kept + Duration::from_secs(1);
        pool.remove(Uid(8), RemoveReason::Cancelled).unwrap();
        sync_all(&mut pool, expired);
        pool.add(solo(DUNGEON, player(7, 5), expired), expired)
            .unwrap();
        let effects = pool.tick(expired, &mut rng());
        assert!(pool.units[&MatchUnitId(Uid(1))].slots.is_empty());
        assert_eq!(offered_host(&effects, 7), Some(Uid(1)));
    }

    #[test]
    fn a_host_finishes_when_its_world_reaches_the_cap() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        let others = vec![player(2, 5), player(3, 5)];
        let three = MatchUnit::new(DUNGEON, player(1, 5), others, false, now);
        pool.add(three, now).unwrap();
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());
        pool.confirm(Uid(9), true, now).unwrap();
        pool.member(Uid(1), Uid(9), true).unwrap();

        let finished = MatchEffect::Removed {
            uids: vec![Uid(1)],
            reason: RemoveReason::Finished,
        };
        assert_eq!(pool.tick(now, &mut rng()), [finished]);
        assert!(!pool.has_unit(Uid(1)));
    }

    #[test]
    fn a_chess_dungeon_caps_at_two() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(2));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(8, 5), now), now).unwrap();
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();

        let effects = pool.tick(now, &mut rng());
        assert_eq!(offered_host(&effects, 8), Some(Uid(1)));
        assert_eq!(offered_host(&effects, 9), None);
        let three = vec![player(2, 5), player(3, 5)];
        let unit = MatchUnit::new(DUNGEON, player(4, 5), three, false, now);
        assert_eq!(pool.add(unit, now), Err(MatchError::TooManyPlayers(3, 2)));
    }

    #[test]
    fn a_host_times_out_after_an_hour_without_guests() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());

        let hour = now + Duration::from_secs(3600);
        sync_all(&mut pool, hour);
        assert!(pool.tick(hour, &mut rng()).is_empty());
        let past = hour + Duration::from_secs(1);
        sync_all(&mut pool, past);
        let timeout = MatchEffect::Removed {
            uids: vec![Uid(1)],
            reason: RemoveReason::Timeout,
        };
        assert_eq!(pool.tick(past, &mut rng()), [timeout]);
    }

    #[test]
    fn a_host_with_a_guest_on_its_way_does_not_time_out() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        let late = now + Duration::from_secs(3500);
        pool.add(solo(DUNGEON, player(9, 5), late), late).unwrap();
        sync_all(&mut pool, late);
        pool.tick(late, &mut rng());
        pool.confirm(Uid(9), true, late).unwrap();

        let past = now + Duration::from_secs(3601);
        sync_all(&mut pool, past);
        assert!(pool.tick(past, &mut rng()).is_empty());
    }

    #[test]
    fn an_unsynced_unit_is_removed_after_20_s() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.sync(Uid(1), vec![player(1, 6)], now + Duration::from_secs(10))
            .unwrap();
        assert_eq!(pool.units[&MatchUnitId(Uid(1))].players[0].world_level, 6);

        assert!(
            pool.tick(now + Duration::from_secs(30), &mut rng())
                .is_empty()
        );
        let failed = MatchEffect::Removed {
            uids: vec![Uid(1)],
            reason: RemoveReason::Failed,
        };
        assert_eq!(
            pool.tick(now + Duration::from_secs(31), &mut rng()),
            [failed]
        );
        let missing = pool.sync(Uid(1), Vec::new(), now);
        assert_eq!(missing, Err(MatchError::NoSuchUnit(Uid(1))));
    }

    #[test]
    fn a_member_report_fills_the_host_and_frees_the_slot() {
        let now = Instant::now();
        let mut pool = Pool::new(DUNGEON, rules(4));
        host_unit(&mut pool, player(1, 5), now);
        pool.tick(now, &mut rng());
        pool.add(solo(DUNGEON, player(9, 5), now), now).unwrap();
        pool.tick(now, &mut rng());
        pool.confirm(Uid(9), true, now).unwrap();

        pool.member(Uid(1), Uid(9), true).unwrap();
        let host = &pool.units[&MatchUnitId(Uid(1))];
        assert!(host.slots.is_empty());
        assert!(host.holds(Uid(9)));
        pool.member(Uid(1), Uid(9), false).unwrap();
        assert!(!pool.units[&MatchUnitId(Uid(1))].holds(Uid(9)));
        let missing = pool.member(Uid(5), Uid(9), true);
        assert_eq!(missing, Err(MatchError::NoSuchUnit(Uid(5))));
    }

    fn view(wait_secs: u64, possible: usize, old_players: usize) -> TeamView {
        TeamView {
            wait_secs,
            possible,
            old_players,
        }
    }

    /// Golden cases read off `DungeonMatchPool::computeBestMatchTeam`'s lambdas in hk4e-sources.
    #[test]
    fn the_new_player_comparator_matches_the_official_lambdas() {
        let new_guest = NewRuleContext {
            max_players: 4,
            time_boundary_secs: 5,
            guest_is_old: false,
        };
        let old_guest = NewRuleContext {
            guest_is_old: true,
            ..new_guest
        };
        let cases = [
            (view(5, 3, 0), view(4, 1, 2), new_guest, true),
            (view(4, 1, 2), view(5, 3, 0), new_guest, false),
            (view(9, 3, 0), view(6, 1, 0), new_guest, true),
            (view(6, 1, 0), view(6, 2, 0), new_guest, true),
            (view(6, 2, 2), view(6, 2, 1), new_guest, true),
            (view(6, 2, 2), view(6, 2, 1), old_guest, false),
            (view(1, 2, 0), view(3, 3, 3), new_guest, true),
            (view(3, 3, 3), view(1, 2, 0), new_guest, false),
            (view(1, 3, 1), view(3, 3, 0), new_guest, true),
            (view(1, 3, 0), view(3, 3, 1), old_guest, true),
            (view(3, 2, 0), view(1, 1, 1), new_guest, true),
            (view(1, 3, 1), view(3, 3, 1), new_guest, false),
            (view(4, 2, 0), view(4, 2, 0), new_guest, false),
        ];
        for (index, (lhs, rhs, context, before)) in cases.into_iter().enumerate() {
            assert_eq!(new_rule_before(lhs, rhs, context), before, "case {index}");
        }
    }

    fn new_rule_pool() -> Pool {
        let mut rules = rules(4);
        rules.new_player = Some(NewPlayerRule {
            level_boundary: 50,
            time_boundary: Duration::from_secs(5),
        });
        Pool::new(DUNGEON, rules)
    }

    fn leveled(uid: u32, level: u32) -> MatchPlayer {
        MatchPlayer {
            level,
            ..player(uid, 5)
        }
    }

    #[test]
    fn the_new_player_rule_keeps_the_last_slot_for_an_experienced_player() {
        let now = Instant::now();
        let mut pool = new_rule_pool();
        let others = vec![leveled(2, 30), leveled(3, 30)];
        let unit = MatchUnit::new(DUNGEON, leveled(1, 30), others, false, now);
        pool.add(unit, now).unwrap();
        pool.tick(now, &mut rng());

        let soon = now + Duration::from_secs(3);
        pool.add(solo(DUNGEON, leveled(9, 30), soon), soon).unwrap();
        let effects = pool.tick(soon, &mut rng());
        assert_eq!(offered_host(&effects, 9), None);
        assert_eq!(identity(&pool, 9), Identity::Host);

        let waited = now + Duration::from_secs(6);
        pool.add(solo(DUNGEON, leveled(8, 55), waited), waited)
            .unwrap();
        let effects = pool.tick(waited, &mut rng());
        assert_eq!(offered_host(&effects, 8), Some(Uid(1)));
    }

    #[test]
    fn the_new_player_rule_sends_a_new_player_to_the_host_with_experienced_players() {
        let now = Instant::now();
        let mut pool = new_rule_pool();
        let veteran = MatchUnit::new(DUNGEON, leveled(1, 55), vec![leveled(2, 55)], false, now);
        let rookies = MatchUnit::new(DUNGEON, leveled(3, 30), vec![leveled(4, 30)], false, now);
        pool.add(veteran, now).unwrap();
        pool.add(rookies, now).unwrap();
        pool.tick(now, &mut rng());

        pool.add(solo(DUNGEON, leveled(9, 30), now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        assert_eq!(offered_host(&effects, 9), Some(Uid(1)));
    }

    #[test]
    fn waits_guess_30_minutes_until_50_samples_then_average_the_last_100() {
        let mut waits = Waits::default();
        assert_eq!(waits.estimate(), Duration::from_secs(1800));
        for _ in 0..49 {
            waits.record(Duration::from_secs(10));
        }
        assert_eq!(waits.estimate(), Duration::from_secs(1800));
        waits.record(Duration::from_secs(60));
        assert_eq!(waits.estimate(), Duration::from_secs(11));
        for _ in 0..100 {
            waits.record(Duration::from_secs(20));
        }
        assert_eq!(waits.estimate(), Duration::from_secs(20));
        let mut instant = Waits::default();
        for _ in 0..50 {
            instant.record(Duration::ZERO);
        }
        assert_eq!(instant.estimate(), Duration::from_secs(1));
    }

    fn gcg_rules() -> PoolRules {
        rules(2)
    }

    fn team_of(effects: &[MatchEffect]) -> Option<(TeamId, Vec<MatchPlayer>, Instant)> {
        effects.iter().find_map(|effect| match effect {
            MatchEffect::TeamConfirm {
                team,
                members,
                deadline,
                ..
            } => Some((*team, members.clone(), *deadline)),
            _ => None,
        })
    }

    fn ai_seat_of(effects: &[MatchEffect]) -> Option<bool> {
        effects.iter().find_map(|effect| match effect {
            MatchEffect::TeamConfirm { ai_seat, .. } => Some(*ai_seat),
            _ => None,
        })
    }

    #[test]
    fn two_card_game_units_pair_and_form_after_both_agree() {
        let now = Instant::now();
        let mut pool = Pool::new(GCG, gcg_rules());
        pool.add(solo(GCG, player(1, 5), now), now).unwrap();
        pool.add(solo(GCG, player(2, 5), now), now).unwrap();
        let effects = pool.tick(now, &mut rng());
        let (team, _, deadline) = team_of(&effects).unwrap();
        assert_eq!(deadline, now + Duration::from_secs(60));
        assert_eq!(ai_seat_of(&effects), Some(false));

        let first = pool.confirm(Uid(1), true, now).unwrap();
        let agreed = MatchEffect::Agreed {
            team,
            uids: vec![Uid(1), Uid(2)],
            agreed: vec![Uid(1)],
        };
        assert_eq!(first, [agreed]);
        let second = pool.confirm(Uid(2), true, now).unwrap();
        let formed = MatchEffect::TeamFormed {
            team,
            kind: GCG,
            members: vec![Uid(1), Uid(2)],
        };
        assert_eq!(second.last(), Some(&formed));
        assert!(!pool.has_unit(Uid(1)) && !pool.has_unit(Uid(2)));
    }

    #[test]
    fn a_card_game_team_confirm_carries_both_members_profiles() {
        let now = Instant::now();
        let mut pool = Pool::new(GCG, gcg_rules());
        let mut first = player(1, 5);
        first.blacklist = vec![Uid(40)];
        pool.add(solo(GCG, first.clone(), now), now).unwrap();
        pool.add(solo(GCG, player(2, 6), now), now).unwrap();

        let (_, members, _) = team_of(&pool.tick(now, &mut rng())).unwrap();
        assert_eq!(members, [first, player(2, 6)]);
    }

    #[test]
    fn a_card_game_refusal_dismisses_the_team_and_requeues_the_other() {
        let now = Instant::now();
        let mut pool = Pool::new(GCG, gcg_rules());
        pool.add(solo(GCG, player(1, 5), now), now).unwrap();
        pool.add(solo(GCG, player(2, 5), now), now).unwrap();
        let (team, _, _) = team_of(&pool.tick(now, &mut rng())).unwrap();

        let refused = pool.confirm(Uid(2), false, now).unwrap();
        let dismissed = MatchEffect::Dismissed {
            team,
            uids: vec![Uid(2)],
            reason: RemoveReason::Refused,
            requeued: vec![Uid(1)],
        };
        assert_eq!(refused, [dismissed]);
        assert!(!pool.has_unit(Uid(2)));
        assert_eq!(identity(&pool, 1), Identity::None);
        pool.add(solo(GCG, player(3, 5), now), now).unwrap();
        assert!(team_of(&pool.tick(now, &mut rng())).is_some());
    }

    #[test]
    fn a_confirming_team_outlives_its_match_timeout_and_sync_loss_until_its_deadline() {
        let now = Instant::now();
        let rules = PoolRules {
            host_timeout: Duration::from_secs(10),
            ..gcg_rules()
        };
        let mut pool = Pool::new(GCG, rules);
        pool.add(solo(GCG, player(1, 5), now), now).unwrap();
        pool.add(solo(GCG, player(2, 5), now), now).unwrap();
        let (team, _, deadline) = team_of(&pool.tick(now, &mut rng())).unwrap();

        assert!(pool.tick(deadline, &mut rng()).is_empty());
        let late = deadline + Duration::from_secs(1);
        let dismissed = MatchEffect::Dismissed {
            team,
            uids: vec![Uid(1), Uid(2)],
            reason: RemoveReason::ConfirmTimeout,
            requeued: Vec::new(),
        };
        assert_eq!(pool.tick(late, &mut rng()), [dismissed]);
    }

    #[test]
    fn a_lone_pick_unit_past_its_ai_time_meets_the_ai_seat_without_an_ai_deck() {
        let now = Instant::now();
        let mut pool = Pool::new(GCG, gcg_rules());
        let mut unit = solo(GCG, player(1, 5), now);
        unit.gcg = Some(GcgUnit {
            deck: vec![1, 2],
            ai_deck: None,
            game_id: 25,
            ai_after: Some(Duration::from_secs(20)),
            pick: true,
            business_type: 0,
        });
        pool.add(unit, now).unwrap();

        let ai_time = now + Duration::from_secs(20);
        sync_all(&mut pool, ai_time);
        let effects = pool.tick(ai_time, &mut rng());
        let (_, members, _) = team_of(&effects).unwrap();

        assert_eq!(members, [player(1, 5)]);
        assert_eq!(ai_seat_of(&effects), Some(true));
    }

    #[test]
    fn a_card_game_unit_past_its_ai_time_is_paired_with_an_ai_seat() {
        let now = Instant::now();
        let mut pool = Pool::new(GCG, gcg_rules());
        let mut unit = solo(GCG, player(1, 5), now);
        unit.gcg = Some(GcgUnit {
            deck: vec![1, 2],
            ai_deck: Some(9),
            game_id: 0,
            ai_after: Some(Duration::from_secs(20)),
            pick: false,
            business_type: 0,
        });
        pool.add(unit, now).unwrap();
        assert!(team_of(&pool.tick(now, &mut rng())).is_none());

        let ai_time = now + Duration::from_secs(20);
        sync_all(&mut pool, ai_time);
        let (team, members, _) = team_of(&pool.tick(ai_time, &mut rng())).unwrap();
        assert_eq!(members, [player(1, 5)]);
        pool.confirm(Uid(1), true, ai_time).unwrap();
        let after = ai_time + Duration::from_secs(3);
        sync_all(&mut pool, after);
        let effects = pool.tick(after, &mut rng());
        let ai_agreed = MatchEffect::Agreed {
            team,
            uids: vec![Uid(1)],
            agreed: vec![AI_SEAT],
        };
        assert_eq!(effects[0], ai_agreed);
        let formed = MatchEffect::TeamFormed {
            team,
            kind: GCG,
            members: vec![Uid(1)],
        };
        assert_eq!(effects[1], formed);
    }

    #[test]
    fn a_general_team_confirms_within_its_confirm_time_and_requeues_the_agreed() {
        let now = Instant::now();
        let mut pool = Pool::new(GENERAL, rules(3));
        let pair = MatchUnit::new(GENERAL, player(1, 5), vec![player(2, 5)], false, now);
        pool.add(pair, now).unwrap();
        pool.add(solo(GENERAL, player(3, 5), now), now).unwrap();
        pool.add(solo(GENERAL, player(4, 5), now), now).unwrap();
        let (team, members, deadline) = team_of(&pool.tick(now, &mut rng())).unwrap();
        assert_eq!(members.len(), 3);
        assert_eq!(identity(&pool, 4), Identity::None);
        pool.confirm(Uid(1), true, now).unwrap();

        sync_all(&mut pool, deadline);
        assert!(team_of(&pool.tick(deadline, &mut rng())).is_none());
        let late = deadline + Duration::from_secs(1);
        sync_all(&mut pool, late);
        let effects = pool.tick(late, &mut rng());
        let dismissed = MatchEffect::Dismissed {
            team,
            uids: vec![Uid(3)],
            reason: RemoveReason::ConfirmTimeout,
            requeued: vec![Uid(1)],
        };
        assert_eq!(effects[0], dismissed);
        assert!(!pool.has_unit(Uid(3)));
        let (_, members, _) = team_of(&effects).unwrap();
        let uids: Vec<Uid> = members.iter().map(|member| member.uid).collect();
        assert_eq!(uids, [Uid(1), Uid(2), Uid(4)]);
    }

    #[test]
    fn a_general_team_confirms_once_its_minimum_waits_below_the_maximum() {
        let now = Instant::now();
        let rules = PoolRules {
            min_players: 2,
            ..rules(4)
        };
        let mut pool = Pool::new(GENERAL, rules);
        pool.add(solo(GENERAL, player(1, 5), now), now).unwrap();
        assert!(team_of(&pool.tick(now, &mut rng())).is_none());

        pool.add(solo(GENERAL, player(2, 5), now), now).unwrap();
        let (_, members, _) = team_of(&pool.tick(now, &mut rng())).unwrap();
        let uids: Vec<Uid> = members.iter().map(|member| member.uid).collect();
        assert_eq!(uids, [Uid(1), Uid(2)]);
    }

    fn with_params(uid: u32, params: &[u32], now: Instant) -> MatchUnit {
        let mut unit = solo(GENERAL, player(uid, 5), now);
        unit.params = params.iter().copied().collect();
        unit
    }

    fn drawn_param(effects: &[MatchEffect]) -> Option<u32> {
        effects.iter().find_map(|effect| match effect {
            MatchEffect::TeamConfirm { param, .. } => Some(*param),
            _ => None,
        })
    }

    #[test]
    fn a_general_team_takes_only_units_sharing_a_param_and_draws_a_shared_one() {
        let now = Instant::now();
        let mut pool = Pool::new(GENERAL, rules(2));
        pool.add(with_params(1, &[11, 12], now), now).unwrap();
        pool.add(with_params(2, &[15], now), now).unwrap();
        pool.add(with_params(3, &[12, 13], now), now).unwrap();

        let effects = pool.tick(now, &mut rng());

        let (_, members, _) = team_of(&effects).unwrap();
        let uids: Vec<Uid> = members.iter().map(|member| member.uid).collect();
        assert_eq!(uids, [Uid(1), Uid(3)]);
        assert_eq!(drawn_param(&effects), Some(12));
        assert_eq!(identity(&pool, 2), Identity::None);
    }

    #[test]
    fn a_team_without_params_takes_any_unit_and_draws_0_but_one_with_params_refuses_none() {
        let now = Instant::now();
        let mut open = Pool::new(GENERAL, rules(2));
        open.add(with_params(1, &[], now), now).unwrap();
        open.add(with_params(2, &[11], now), now).unwrap();
        let effects = open.tick(now, &mut rng());
        assert!(team_of(&effects).is_some());
        assert_eq!(drawn_param(&effects), Some(0));

        let mut limited = Pool::new(GENERAL, rules(2));
        limited.add(with_params(1, &[11], now), now).unwrap();
        limited.add(with_params(2, &[], now), now).unwrap();
        assert!(team_of(&limited.tick(now, &mut rng())).is_none());
    }

    #[test]
    fn a_unit_sharing_no_param_with_the_first_starts_its_own_team_instead_of_blocking() {
        let now = Instant::now();
        let mut pool = Pool::new(GENERAL, rules(4));
        pool.add(with_params(1, &[1], now), now).unwrap();
        for uid in 2..=5 {
            pool.add(with_params(uid, &[2], now), now).unwrap();
        }

        let effects = pool.tick(now, &mut rng());

        let (_, members, _) = team_of(&effects).unwrap();
        let uids: Vec<Uid> = members.iter().map(|member| member.uid).collect();
        assert_eq!(uids, [Uid(2), Uid(3), Uid(4), Uid(5)]);
        assert_eq!(drawn_param(&effects), Some(2));
        assert_eq!(identity(&pool, 1), Identity::None);
    }
}
