use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem;
use std::time::{Duration, Instant};

use std::num::NonZeroU16;

use open_shen_proto::game::GCGGameBusinessType;
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::{game, multi};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    AddMatchUnitReq, AddMatchUnitRsp, ConfirmMatchReq, ConfirmMatchRsp, CreateGcgDuelReq,
    CreateGcgDuelRsp, GcgMatchDeck, GcgPlayerData, MatchMemberNotify, MatchPlayerInfo,
    MatchResultNotify, RemoveMatchUnitReq, RemoveMatchUnitRsp, SyncMatchUnitReq, SyncMatchUnitRsp,
    match_result_notify,
};
use open_shen_transport::{Broker, ClockOffset, Context, ServerId};
use open_shen_types::{Retcode, Uid};
use rand::SeedableRng;
use rand::rngs::StdRng;
use tracing::{debug, warn};

use super::bin::{Clock, notifies};
use super::pool::{MatchEffect, MatchError, Pool, RemoveReason};
use super::unit::{GcgUnit, MatchKind, MatchPlayer, MatchUnit, PoolRules};
use crate::config::MatchConfig;
use crate::limits::MatchSizes;
use crate::plugin::Plugins;
use crate::service::Fail;

/// A card game team is two players.
const GCG_PLAYERS: u8 = 2;

/// The pools of every match kind in one partition and the game each queued player is on.
pub(super) struct MatchService {
    broker: Broker,
    config: MatchConfig,
    match_sizes: MatchSizes,
    partitions: PartitionMap,
    partition: Partition,
    pools: BTreeMap<MatchKind, Pool>,
    games: HashMap<Uid, ServerId>,
    /// A queued card game unit's deck by its player, read again once its team forms.
    gcg_decks: HashMap<Uid, GcgUnit>,
    rng: StdRng,
    clock: ClockOffset,
    plugins: Plugins,
}

impl MatchService {
    pub(super) fn new(
        broker: Broker,
        config: MatchConfig,
        match_sizes: MatchSizes,
        partitions: NonZeroU16,
        partition: Partition,
        clock: ClockOffset,
    ) -> Self {
        Self {
            broker,
            config,
            match_sizes,
            partitions: PartitionMap::new(partitions),
            partition,
            pools: BTreeMap::new(),
            games: HashMap::new(),
            gcg_decks: HashMap::new(),
            rng: StdRng::seed_from_u64(rand::random()),
            clock,
            plugins: Plugins::default(),
        }
    }

    pub(super) fn with_plugins(self, plugins: Plugins) -> Self {
        Self { plugins, ..self }
    }

    pub(super) fn add(
        &mut self,
        mut request: AddMatchUnitReq,
        game: ServerId,
    ) -> Result<AddMatchUnitRsp, Fail> {
        let Some(kind) = MatchKind::from_bin(request.kind, request.target_id) else {
            return Err(Fail::bad_request(format!("match kind {:?}", request.kind)));
        };

        // A game from before the match pools split sends every unit to partition 0.
        let pool = self.partitions.of_key(request.target_id);
        if pool != self.partition {
            warn!(
                "match {} belongs to partition {}, not {}; is the game older than multi?",
                request.target_id, pool.0, self.partition.0
            );
            return Ok(refused(Retcode::SVR_ERROR));
        }

        let players = checked_players(mem::take(&mut request.players), game)?;

        let Some(rules) = self.rules(kind) else {
            return Ok(refused(Retcode::MP_MATCH_PLAY_NOT_OPEN));
        };

        if let Some(queued) = self.queued(&players) {
            debug!("{queued} is already matching");
            return Ok(refused(Retcode::MATCH_ALREADY_IN_MATCH));
        }

        let now = now();
        let unit = self.new_unit(kind, players, request, now);
        let effects = match self.enqueue(kind, rules, unit, now) {
            Ok(effects) => effects,
            Err(error) => return Ok(refused(retcode(&error))),
        };

        Ok(AddMatchUnitRsp {
            estimate_ms: started_estimate(&effects).map_or(0, millis),
            ..AddMatchUnitRsp::default()
        })
    }

    /// Builds the unit with the first player as its host.
    fn new_unit(
        &self,
        kind: MatchKind,
        mut players: Vec<MatchPlayer>,
        request: AddMatchUnitReq,
        now: Instant,
    ) -> MatchUnit {
        let host = players.remove(0);
        let pick_ai_after = Duration::from_millis(self.config.gcg_pick_ai_ms);
        let mut unit = MatchUnit::new(kind, host, players, request.wants_host, now);
        unit.gcg = request.gcg.map(|deck| gcg_unit(deck, pick_ai_after));
        unit.params = request.params.into_iter().collect();

        unit
    }

    /// Adds the unit to its kind's pool, then records its players' games and a card game deck.
    fn enqueue(
        &mut self,
        kind: MatchKind,
        rules: PoolRules,
        unit: MatchUnit,
        now: Instant,
    ) -> Result<Vec<MatchEffect>, MatchError> {
        let player_games: Vec<(Uid, ServerId)> = unit
            .players
            .iter()
            .map(|player| (player.uid, player.game))
            .collect();
        let host_deck = unit.gcg.clone().map(|deck| (unit.host().uid, deck));
        let pool = self
            .pools
            .entry(kind)
            .or_insert_with(|| Pool::new(kind, rules));
        let effects = pool.add(unit, now)?;

        self.games.extend(player_games);
        self.gcg_decks.extend(host_deck);

        Ok(effects)
    }

    pub(super) async fn remove(
        &mut self,
        request: RemoveMatchUnitReq,
    ) -> Result<RemoveMatchUnitRsp, Fail> {
        let Some(reason) = RemoveReason::from_bin(request.reason) else {
            return Err(Fail::bad_request(format!(
                "remove reason {:?}",
                request.reason
            )));
        };

        let uid = Uid(request.uid);
        let removed = self.in_pool(uid, |pool, _| pool.remove(uid, reason)).await;

        Ok(RemoveMatchUnitRsp {
            retcode: removed.0,
            ..RemoveMatchUnitRsp::default()
        })
    }

    pub(super) async fn confirm(&mut self, request: ConfirmMatchReq) -> ConfirmMatchRsp {
        let uid = Uid(request.uid);
        let agree = request.agree;
        let confirmed = self
            .in_pool(uid, |pool, now| pool.confirm(uid, agree, now))
            .await;

        ConfirmMatchRsp { retcode: confirmed.0, ..ConfirmMatchRsp::default() }
    }

    pub(super) fn member(&mut self, notify: &MatchMemberNotify) {
        let (host, uid) = (Uid(notify.host_uid), Uid(notify.uid));
        let Some(pool) = self.pools.values_mut().find(|pool| pool.has_unit(host)) else {
            debug!("member report for {uid} in {host}'s world, which is not matching");
            return;
        };

        if let Err(error) = pool.member(host, uid, notify.joined) {
            debug!("member report for {uid} dropped: {error}");
            return;
        }

        if let Some(&game) = self.games.get(&host).filter(|_| notify.joined) {
            self.games.insert(uid, game);
        }
    }

    pub(super) fn sync(&mut self, request: SyncMatchUnitReq, game: ServerId) -> SyncMatchUnitRsp {
        let uid = Uid(request.uid);
        let players: Vec<MatchPlayer> = request
            .players
            .into_iter()
            .map(|info| MatchPlayer::from_bin(info, game))
            .collect();
        let Some(pool) = self.pools.values_mut().find(|pool| pool.has_unit(uid)) else {
            return SyncMatchUnitRsp {
                retcode: Retcode::MATCH_NOT_IN_MATCH.0,
                ..SyncMatchUnitRsp::default()
            };
        };

        let uids: Vec<Uid> = players.iter().map(|player| player.uid).collect();
        if let Err(error) = pool.sync(uid, players, now()) {
            warn!("sync for {uid} refused: {error}");
        }
        for uid in uids {
            if let Some(known) = self.games.get_mut(&uid) {
                *known = game;
            }
        }

        SyncMatchUnitRsp::default()
    }

    /// Each unit node reports offline leaves its pool as `Logout`.
    pub(super) async fn offline(&mut self, uids: Vec<Uid>) {
        for uid in uids {
            if self.pools.values().any(|pool| pool.has_unit(uid)) {
                self.in_pool(uid, |pool, _| pool.remove(uid, RemoveReason::Logout))
                    .await;
            }
        }
    }

    /// One placement pass over every pool.
    pub(super) async fn tick(&mut self) {
        let now = now();
        let mut effects = Vec::new();

        for (&kind, pool) in &mut self.pools {
            let ticked = pool.tick(now, &mut self.rng);
            effects.extend(ticked.into_iter().map(|effect| (kind, effect)));
        }

        self.push(effects, now).await;
        self.pools.retain(|_, pool| !pool.is_idle());
        self.forget_unqueued();
    }

    /// Keeps a game only for players a pool still holds.
    ///
    /// A pass's own pushes already went out.
    fn forget_unqueued(&mut self) {
        let held: HashSet<Uid> = self.pools.values().flat_map(Pool::players).collect();
        self.games.retain(|uid, _| held.contains(uid));
        self.gcg_decks.retain(|uid, _| held.contains(uid));
    }

    /// Runs `operate` on the pool holding `uid`'s unit and pushes what it caused.
    async fn in_pool(
        &mut self,
        uid: Uid,
        operate: impl FnOnce(&mut Pool, Instant) -> Result<Vec<MatchEffect>, MatchError>,
    ) -> Retcode {
        let now = now();
        let Some((&kind, pool)) = self.pools.iter_mut().find(|(_, pool)| pool.has_unit(uid)) else {
            return Retcode::MATCH_NOT_IN_MATCH;
        };

        match operate(pool, now) {
            Ok(effects) => {
                let effects = effects.into_iter().map(|effect| (kind, effect)).collect();
                self.push(effects, now).await;
                Retcode::SUCC
            }
            Err(error) => {
                debug!("match call for {uid} refused: {error}");
                retcode(&error)
            }
        }
    }

    /// Publishes each notify to the player's game.
    async fn push(&mut self, effects: Vec<(MatchKind, MatchEffect)>, now: Instant) {
        let clock = Clock { now, unix: self.clock.now() };

        for (kind, effect) in effects {
            match &effect {
                MatchEffect::TeamFormed { members, .. } => {
                    self.plugins.matched(kind.target(), members);
                }
                MatchEffect::GuestAgreed { guest, host } => {
                    self.plugins.matched(kind.target(), &[*host, *guest]);
                }
                _ => {}
            }
            let mut addressed = notifies(&effect, kind, clock);
            if let (MatchKind::Gcg(match_id), MatchEffect::TeamFormed { members, .. }) =
                (kind, &effect)
            {
                let duel = self.create_duel(members, match_id).await;
                for notify in &mut addressed {
                    if let Some(match_result_notify::Event::Formed(formed)) = &mut notify.event {
                        formed.duel = Some(duel.clone());
                    }
                }
            }

            for notify in addressed {
                self.publish(Uid(notify.uid), &notify).await;
            }
        }
    }

    /// A formed team's `MATCH` or `ARENA` duel, or its pick draft, in its first player's partition.
    async fn create_duel(&self, members: &[Uid], match_id: u32) -> CreateGcgDuelRsp {
        let failed = |retcode: Retcode| CreateGcgDuelRsp {
            retcode: retcode.0,
            ..CreateGcgDuelRsp::default()
        };
        let (first, request) = match self.duel_request(members, match_id) {
            Ok(planned) => planned,
            Err(retcode) => return failed(retcode),
        };

        let route = self
            .broker
            .route_part(&multi::GCG_DUEL_CREATE, self.partitions.of_uid(first).0);

        match self
            .broker
            .request(&route, &request, &Context::default())
            .await
        {
            Ok(created) => created,
            Err(error) => {
                warn!("card game team duel for {first} not created: {error}");
                failed(Retcode::FAIL)
            }
        }
    }

    /// The team's create request and its first player.
    ///
    /// A lone player is the match's AI fallback.
    fn duel_request(
        &self,
        members: &[Uid],
        match_id: u32,
    ) -> Result<(Uid, CreateGcgDuelReq), Retcode> {
        let players = self.team_players(members)?;

        let Some(&first) = members.first() else {
            return Err(Retcode::FAIL);
        };

        let game_id = self.gcg_decks.get(&first).map_or(0, |unit| unit.game_id);
        let pick = self.gcg_decks.get(&first).is_some_and(|unit| unit.pick);
        let (ai_deck, ai_match_id) = match members {
            [alone] => (
                self.gcg_decks.get(alone).and_then(|unit| unit.ai_deck),
                match_id,
            ),
            _ => (None, 0),
        };

        let business = self
            .gcg_decks
            .get(&first)
            .map_or(0, |unit| unit.business_type);
        let request = CreateGcgDuelReq {
            business_type: match business {
                0 => u32::try_from(GCGGameBusinessType::MATCH.0)
                    .expect("business types are positive"),
                business => business,
            },
            game_id,
            players,
            ai_deck: ai_deck.unwrap_or(0),
            pick_match_id: if pick { match_id } else { 0 },
            ai_match_id,
            ..CreateGcgDuelReq::default()
        };

        Ok((first, request))
    }

    /// Each member's drafted deck with its uid and game.
    fn team_players(&self, members: &[Uid]) -> Result<Vec<GcgPlayerData>, Retcode> {
        let mut players = Vec::new();

        for uid in members {
            let decoded = self
                .gcg_decks
                .get(uid)
                .map(|unit| GcgPlayerData::decode(unit.deck.as_slice()));
            let Some(Ok(mut player)) = decoded else {
                warn!("card game team member {uid} has no readable deck");
                return Err(Retcode::GCG_CUR_DECK_INVALID);
            };

            player.uid = uid.0;
            player.game = self.games.get(uid).map_or(0, |game| game.get());
            players.push(player);
        }

        Ok(players)
    }

    async fn publish(&self, uid: Uid, notify: &MatchResultNotify) {
        let Some(&game) = self.games.get(&uid) else {
            debug!("no game known for {uid}; match result dropped");
            return;
        };

        let route = self.broker.topic_to(&game::MATCH_RESULT, game);
        let published = self
            .broker
            .publish(&route, notify, &Context::for_player(uid))
            .await;
        if let Err(error) = published {
            warn!("match result for {uid} not published: {error}");
        }
    }

    /// The first player found in any pool already.
    fn queued(&self, players: &[MatchPlayer]) -> Option<Uid> {
        let uids = players.iter().map(|player| player.uid);
        uids.into_iter()
            .find(|&uid| self.pools.values().any(|pool| pool.holds(uid)))
    }

    /// `None` keeps the kind closed: a general id without a row.
    fn rules(&self, kind: MatchKind) -> Option<PoolRules> {
        let config = &self.config;
        let gcg_confirm = Duration::from_millis(config.gcg_team_confirm_ms);
        let (min_players, max_players, team_confirm) = match kind {
            MatchKind::Dungeon(dungeon) => {
                let max = self.match_sizes.dungeon(dungeon);
                (max, max, gcg_confirm)
            }
            MatchKind::MpPlay(id) => {
                let max = self.match_sizes.mp_play(id);
                (max, max, gcg_confirm)
            }
            MatchKind::General(id) => {
                let team = self.match_sizes.general(id)?;
                (team.min_players, team.max_players, team.confirm)
            }
            MatchKind::Gcg(_) => (GCG_PLAYERS, GCG_PLAYERS, gcg_confirm),
        };
        let new_player = match kind {
            MatchKind::Dungeon(dungeon) => self.match_sizes.new_player(dungeon),
            _ => None,
        };

        Some(PoolRules {
            max_players,
            min_players,
            guest_confirm: Duration::from_millis(config.guest_confirm_ms),
            rematch_limit: config.rematch_limit,
            slot: Duration::from_millis(config.slot_ms),
            host_timeout: Duration::from_millis(config.host_timeout_ms),
            sync_timeout: Duration::from_millis(config.sync_timeout_ms),
            team_confirm,
            new_player,
        })
    }
}

fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// At least one player, each with a nonzero uid no other player shares.
fn checked_players(infos: Vec<MatchPlayerInfo>, game: ServerId) -> Result<Vec<MatchPlayer>, Fail> {
    let players: Vec<MatchPlayer> = infos
        .into_iter()
        .map(|info| MatchPlayer::from_bin(info, game))
        .collect();
    if players.is_empty() {
        return Err(Fail::bad_request("a match unit without players"));
    }

    let distinct: HashSet<Uid> = players.iter().map(|player| player.uid).collect();
    if distinct.contains(&Uid(0)) || distinct.len() < players.len() {
        return Err(Fail::bad_request(
            "a match unit with a zero or repeated uid",
        ));
    }

    Ok(players)
}

/// The queue estimate of the unit that started a match, if the add did.
fn started_estimate(effects: &[MatchEffect]) -> Option<Duration> {
    effects.iter().find_map(|effect| match effect {
        MatchEffect::Started { estimate, .. } => Some(*estimate),
        _ => None,
    })
}

/// A pick match's lone player meets the AI seat after `pick_ai_after`, 0 never.
fn gcg_unit(deck: GcgMatchDeck, pick_ai_after: Duration) -> GcgUnit {
    let ai_after = (deck.pick && !pick_ai_after.is_zero()).then_some(pick_ai_after);

    GcgUnit {
        deck: deck.deck,
        ai_deck: Some(deck.ai_deck_id).filter(|&id| id != 0),
        game_id: deck.game_id,
        ai_after,
        pick: deck.pick,
        business_type: deck.business_type,
    }
}

fn refused(retcode: Retcode) -> AddMatchUnitRsp {
    AddMatchUnitRsp { retcode: retcode.0, ..AddMatchUnitRsp::default() }
}

fn retcode(error: &MatchError) -> Retcode {
    match error {
        MatchError::TooManyPlayers(..) => Retcode::MP_MATCH_FULL,
        MatchError::AlreadyQueued(_) => Retcode::MATCH_ALREADY_IN_MATCH,
        MatchError::NoSuchUnit(_) => Retcode::MATCH_NOT_IN_MATCH,
        MatchError::NotConfirming(_) | MatchError::NotHosting(_) => Retcode::FAIL,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{DungeonRow, DungeonTables, MatchRow, MpPlayMatchRow, Table};
    use open_shen_transport::proto::{MatchKindBin, MatchPlayerInfo, MatchRemoveReason};
    use open_shen_transport::{FailStatus, InProcessBus, ServiceKind};
    use open_shen_types::DungeonId;

    use super::*;
    use crate::mail::fake::broker;

    const ONE: NonZeroU16 = NonZeroU16::MIN;
    const PARTITIONS: NonZeroU16 = NonZeroU16::new(4).unwrap();

    fn service() -> MatchService {
        let multi = broker(&InProcessBus::new(), ServiceKind::Multi, 1);
        MatchService::new(
            multi,
            MatchConfig::default(),
            MatchSizes::default(),
            ONE,
            Partition(0),
            ClockOffset::default(),
        )
    }

    fn dungeon(uids: &[u32], target_id: u32) -> AddMatchUnitReq {
        let players = uids
            .iter()
            .map(|&uid| MatchPlayerInfo { uid, ..MatchPlayerInfo::default() })
            .collect();
        AddMatchUnitReq {
            kind: MatchKindBin::DUNGEON,
            target_id,
            players,
            ..AddMatchUnitReq::default()
        }
    }

    #[tokio::test]
    async fn a_chess_dungeons_pool_takes_two_players() {
        let multi = broker(&InProcessBus::new(), ServiceKind::Multi, 1);
        let chess = DungeonRow {
            id: DungeonId(5101),
            dungeon_type: "DUNGEON_CHESS".to_owned(),
            ..DungeonRow::default()
        };
        let tables = DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![chess]).unwrap(),
            ..DungeonTables::default()
        };
        let players = MatchSizes::read(&tables);
        let config = MatchConfig::default();
        let service = MatchService::new(
            multi,
            config,
            players,
            ONE,
            Partition(0),
            ClockOffset::default(),
        );

        let max = |id| {
            service
                .rules(MatchKind::Dungeon(DungeonId(id)))
                .unwrap()
                .max_players
        };
        assert_eq!((max(5101), max(5102)), (2, 4));
    }

    #[tokio::test]
    async fn mp_play_general_and_card_game_pools_open() {
        let general = MatchRow {
            id: 103801,
            min_player_num: 2,
            max_player_num: 4,
            confirm_secs: 10,
            ..MatchRow::default()
        };
        let mp_play = MpPlayMatchRow {
            id: 1,
            min_players: 2,
            max_players: 3,
            ..MpPlayMatchRow::default()
        };
        let tables = DungeonTables {
            matches: Table::from_rows("matches", vec![general]).unwrap(),
            mp_play_matches: Table::from_rows("mp plays", vec![mp_play]).unwrap(),
            ..DungeonTables::default()
        };
        let multi = broker(&InProcessBus::new(), ServiceKind::Multi, 1);
        let sizes = MatchSizes::read(&tables);
        let config = MatchConfig::default();
        let service = MatchService::new(
            multi,
            config,
            sizes,
            ONE,
            Partition(0),
            ClockOffset::default(),
        );

        let team = service.rules(MatchKind::General(103801)).unwrap();
        assert_eq!((team.min_players, team.max_players), (2, 4));
        assert_eq!(team.team_confirm, Duration::from_secs(10));
        let mp_play = |id| service.rules(MatchKind::MpPlay(id)).unwrap().max_players;
        assert_eq!((mp_play(1), mp_play(2)), (3, 4));
        assert!(service.rules(MatchKind::General(1)).is_none());
        let gcg = service.rules(MatchKind::Gcg(1)).unwrap();
        assert_eq!((gcg.min_players, gcg.max_players), (2, 2));
    }

    #[test]
    fn only_a_pick_unit_waits_the_configured_time_for_an_ai_seat() {
        let wait = Duration::from_secs(120);
        let deck = |pick| GcgMatchDeck {
            ai_deck_id: 0,
            game_id: 25,
            pick,
            ..GcgMatchDeck::default()
        };

        let pick = gcg_unit(deck(true), wait);
        let plain = gcg_unit(deck(false), wait);
        let never = gcg_unit(deck(true), Duration::ZERO);

        assert_eq!(
            (pick.ai_after, pick.ai_deck, pick.pick),
            (Some(wait), None, true)
        );
        assert_eq!(plain.ai_after, None);
        assert_eq!(never.ai_after, None);
    }

    fn card_game_deck(ai_deck: Option<u32>) -> GcgUnit {
        GcgUnit {
            deck: GcgPlayerData::default().encode_to_vec(),
            ai_deck,
            game_id: 10,
            ai_after: None,
            pick: false,
            business_type: 0,
        }
    }

    #[tokio::test]
    async fn a_lone_player_s_ai_fallback_names_its_match_and_a_pair_none() {
        let mut service = service();
        service.gcg_decks.insert(Uid(1), card_game_deck(Some(9)));
        service.gcg_decks.insert(Uid(2), card_game_deck(None));

        let (first, alone) = service.duel_request(&[Uid(1)], 3).unwrap();
        let (_, pair) = service.duel_request(&[Uid(1), Uid(2)], 3).unwrap();

        assert_eq!(first, Uid(1));
        assert_eq!(
            (alone.game_id, alone.ai_deck, alone.ai_match_id),
            (10, 9, 3)
        );
        assert_eq!((pair.ai_deck, pair.ai_match_id), (0, 0));
    }

    #[tokio::test]
    async fn a_unit_s_business_names_its_duel_s_and_none_is_a_match() {
        let business = |wire: GCGGameBusinessType| u32::try_from(wire.0).unwrap();
        let mut service = service();
        let arena = GcgMatchDeck {
            business_type: business(GCGGameBusinessType::ARENA),
            ..GcgMatchDeck::default()
        };
        service.gcg_decks.insert(Uid(1), card_game_deck(None));
        service
            .gcg_decks
            .insert(Uid(2), gcg_unit(arena, Duration::ZERO));

        let (_, plain) = service.duel_request(&[Uid(1)], 3).unwrap();
        let (_, arena) = service.duel_request(&[Uid(2)], 201).unwrap();

        assert_eq!(plain.business_type, business(GCGGameBusinessType::MATCH));
        assert_eq!(arena.business_type, business(GCGGameBusinessType::ARENA));
    }

    #[tokio::test]
    async fn a_unit_with_a_repeated_or_zero_uid_is_a_bad_request() {
        let mut service = service();
        let game = ServerId::new(4).unwrap();

        for uids in [&[1, 1][..], &[0][..], &[1, 0][..]] {
            let added = service.add(dungeon(uids, 5101), game);
            assert!(
                matches!(&added, Err(fail) if fail.status == FailStatus::BadRequest),
                "{uids:?}: {added:?}"
            );
        }
        assert!(service.pools.is_empty());
    }

    #[tokio::test]
    async fn a_unit_whose_match_id_falls_in_another_partition_is_refused() {
        let multi = broker(&InProcessBus::new(), ServiceKind::Multi, 1);
        let (config, sizes) = (MatchConfig::default(), MatchSizes::default());
        let clock = ClockOffset::default();
        let mut service = MatchService::new(multi, config, sizes, PARTITIONS, Partition(1), clock);
        let game = ServerId::new(4).unwrap();

        let elsewhere = service.add(dungeon(&[1], 5100), game).unwrap();
        let here = service.add(dungeon(&[1], 5101), game).unwrap();

        assert_eq!(Retcode(elsewhere.retcode), Retcode::SVR_ERROR);
        assert_eq!(Retcode(here.retcode), Retcode::SUCC);
    }

    #[tokio::test(start_paused = true)]
    async fn a_pass_drops_pools_left_without_units_or_wait_samples() {
        let mut service = service();
        let game = ServerId::new(4).unwrap();
        service.add(dungeon(&[1], 5101), game).unwrap();
        service.add(dungeon(&[2, 3, 4, 5, 6], 5102), game).unwrap();

        let cancel = RemoveMatchUnitReq {
            uid: 1,
            reason: MatchRemoveReason::CANCELLED,
            ..RemoveMatchUnitReq::default()
        };
        service.remove(cancel).await.unwrap();
        service.tick().await;
        assert!(service.pools.is_empty(), "{:?}", service.pools.keys());
    }
}
