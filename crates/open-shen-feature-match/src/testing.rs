//! Test-only `Harness`: a host (and a guest) in one world, match tables, the intents captured.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{prop, set_prop};
use open_shen_player_core::dungeon_records::DungeonRecords;
use open_shen_proto::Packet;
use open_shen_proto::game::MpSettingType;
use open_shen_resources::{
    AvatarTables, DraftPosition, DraftRow, DungeonRow, DungeonTables, GcgTables, ItemTables,
    MatchPunishRow, MatchRow, MpPlayMatchRow, OpenStateRow, ResourcePack, Table, WeaponTables,
};
use open_shen_types::{ClientSeq, DungeonId, GroupId, SceneId, Uid, UnixMillis};

use crate::draft::{MoveToDraftPositions, RunDraftExec};
use crate::facts::MatchFacts;
use crate::join::{JoinHostWorld, PreApproveGuests, SetWorldMpMode, StartMatchedPlay};
use crate::match_state::{Confirming, MatchState, MatchTarget};
use crate::mp_play::JumpMpPlay;
use crate::play::{PlayRecord, PlayRecords};
use crate::punish::{self, MatchPunish, PunishEntry};
use crate::request::{CancelMatch, ConfirmMatch, ReportMatchMember, StartMatch, SyncMatchUnit};
use crate::scene_play::EnableDirectBattle;

pub(crate) const HOST: Uid = Uid(10001);
pub(crate) const GUEST: Uid = Uid(20001);
pub(crate) const OTHER: Uid = Uid(30001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

pub(crate) const DUNGEON: DungeonId = DungeonId(5101);
pub(crate) const SINGLE_DUNGEON: DungeonId = DungeonId(5102);
pub(crate) const HIGH_DUNGEON: DungeonId = DungeonId(5103);
pub(crate) const CHESS_DUNGEON: DungeonId = DungeonId(5104);
pub(crate) const DYNAMIC_DUNGEON: DungeonId = DungeonId(5105);
/// A general match row, and the card game match id the tests reuse.
pub(crate) const GENERAL: u32 = 7;
pub(crate) const ACTIVITY_MATCH: u32 = 8;
/// Two to four players, as every 7.2 `MpPlayMatchExcelConfigData` row.
pub(crate) const MP_PLAY: u32 = 3;
/// Its row must be matched into, as the 7.2 row 1.
pub(crate) const NECESSARY_MP_PLAY: u32 = 1;
/// No row in the pack.
pub(crate) const UNKNOWN_MP_PLAY: u32 = 99;
pub(crate) const GALLERY_DRAFT: u32 = 1001;
pub(crate) const THREE_PLAYER_DRAFT: u32 = 1002;
pub(crate) const ACTIVITY_DRAFT: u32 = 2001;
pub(crate) const ONE_ROUND_DRAFT: u32 = 4001;
pub(crate) const ISLAND_PARTY_DRAFT: u32 = 5001;
pub(crate) const AUTOSTART_DRAFT: u32 = 6001;

#[derive(Resource, Default)]
pub(crate) struct Captured {
    pub starts: Vec<StartMatch>,
    pub cancels: Vec<CancelMatch>,
    pub confirms: Vec<ConfirmMatch>,
    pub reports: Vec<ReportMatchMember>,
    pub syncs: Vec<SyncMatchUnit>,
    pub mp_modes: Vec<SetWorldMpMode>,
    pub approvals: Vec<PreApproveGuests>,
    pub joins: Vec<JoinHostWorld>,
    pub plays: Vec<StartMatchedPlay>,
    pub jumps: Vec<JumpMpPlay>,
    pub directs: Vec<EnableDirectBattle>,
    pub drafts: Vec<RunDraftExec>,
    pub moves: Vec<MoveToDraftPositions>,
}

fn captured(world: &mut World) -> Mut<'_, Captured> {
    world.get_resource_or_init::<Captured>()
}

const CAPTURE: Plugin = Plugin {
    name: "test-capture",
    api: 1,
    build: |r| {
        r.on_intent::<StartMatch>(|world, intent| captured(world).starts.push(intent));
        r.on_intent::<CancelMatch>(|world, intent| captured(world).cancels.push(intent));
        r.on_intent::<ConfirmMatch>(|world, intent| captured(world).confirms.push(intent));
        r.on_intent::<ReportMatchMember>(|world, intent| captured(world).reports.push(intent));
        r.on_intent::<SyncMatchUnit>(|world, intent| captured(world).syncs.push(intent));
        r.on_intent::<SetWorldMpMode>(|world, intent| captured(world).mp_modes.push(intent));
        r.on_intent::<PreApproveGuests>(|world, intent| captured(world).approvals.push(intent));
        r.on_intent::<JoinHostWorld>(|world, intent| captured(world).joins.push(intent));
        r.on_intent::<StartMatchedPlay>(|world, intent| captured(world).plays.push(intent));
        r.on_intent::<JumpMpPlay>(|world, intent| captured(world).jumps.push(intent));
        r.on_intent::<EnableDirectBattle>(|world, intent| captured(world).directs.push(intent));
        r.on_intent::<RunDraftExec>(|world, intent| captured(world).drafts.push(intent));
        r.on_intent::<MoveToDraftPositions>(|world, intent| captured(world).moves.push(intent));
    },
};

fn dungeon(id: DungeonId, involve_type: &str, limit_level: u32, dungeon_type: &str) -> DungeonRow {
    DungeonRow {
        id,
        scene_id: SceneId(id.0),
        dungeon_type: dungeon_type.to_owned(),
        involve_type: involve_type.to_owned(),
        limit_level,
        ..DungeonRow::default()
    }
}

fn draft(id: u32, exec: &str) -> DraftRow {
    DraftRow {
        id,
        exec: exec.to_owned(),
        exec_sub_type: String::new(),
        need_twice_confirm: true,
        param: id,
        scene_id: SceneId(3),
        min_player_count: 2,
        confirm_secs: 20,
        twice_confirm_secs: 15,
        transfer_config: vec![DraftPosition {
            group_id: GroupId(133003788),
            config_id: 788171,
        }],
    }
}

fn dungeon_tables() -> DungeonTables {
    let dungeons = vec![
        dungeon(DUNGEON, "INVOLVE_ONLY_MULTIPLE", 1, "DUNGEON_PLOT"),
        dungeon(SINGLE_DUNGEON, "INVOLVE_ONLY_SINGLE", 1, "DUNGEON_PLOT"),
        dungeon(HIGH_DUNGEON, "INVOLVE_SINGLE_MULTIPLE", 60, "DUNGEON_PLOT"),
        dungeon(CHESS_DUNGEON, "INVOLVE_SINGLE_MULTIPLE", 1, "DUNGEON_CHESS"),
        dungeon(
            DYNAMIC_DUNGEON,
            "INVOLVE_DYNAMIC_MULTIPLE",
            1,
            "DUNGEON_PLOT",
        ),
    ];
    let general = MatchRow {
        id: GENERAL,
        min_player_num: 2,
        max_player_num: 4,
        confirm_secs: 10,
        match_sub_type: "MATCH_SUB_TYPE_NONE".to_owned(),
    };
    let activity = MatchRow {
        id: ACTIVITY_MATCH,
        min_player_num: 4,
        max_player_num: 4,
        match_sub_type: "MATCH_SUB_TYPE_HIDE".to_owned(),
        ..MatchRow::default()
    };
    let punishes = [(1, 60), (2, 180), (3, 1800)]
        .map(|(times, punish_secs)| MatchPunishRow { times, punish_secs });
    let one_round = DraftRow {
        need_twice_confirm: false,
        ..draft(ONE_ROUND_DRAFT, "DRAFT_EXEC_GALLERY")
    };
    let island_party = DraftRow {
        exec_sub_type: "DRAFT_EXEC_SUB_ISLAND_PARTY".to_owned(),
        ..draft(ISLAND_PARTY_DRAFT, "DRAFT_EXEC_AUTOSTART_GALLERY")
    };
    let three_players = DraftRow {
        min_player_count: 3,
        ..draft(THREE_PLAYER_DRAFT, "DRAFT_EXEC_GALLERY")
    };
    let drafts = vec![
        draft(GALLERY_DRAFT, "DRAFT_EXEC_GALLERY"),
        three_players,
        draft(ACTIVITY_DRAFT, "DRAFT_EXEC_BRICK_BREAKER"),
        one_round,
        island_party,
        draft(AUTOSTART_DRAFT, "DRAFT_EXEC_AUTOSTART_GALLERY"),
    ];
    let mp_play = MpPlayMatchRow {
        id: MP_PLAY,
        min_players: 2,
        max_players: 4,
        ..MpPlayMatchRow::default()
    };
    let necessary_mp_play = MpPlayMatchRow {
        id: NECESSARY_MP_PLAY,
        is_match_necessary: true,
        ..mp_play
    };
    DungeonTables {
        dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
        matches: Table::from_rows("matches", vec![general, activity]).unwrap(),
        mp_play_matches: Table::from_rows("mp plays", vec![necessary_mp_play, mp_play]).unwrap(),
        match_punishes: Table::from_rows("punishes", punishes.into()).unwrap(),
        drafts: Table::from_rows("drafts", drafts).unwrap(),
        ..DungeonTables::default()
    }
}

fn test_pack(avatars: AvatarTables) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(avatars);
    pack.set_weapon(WeaponTables::default());
    pack.set_item(ItemTables::default());
    pack.set_dungeon(dungeon_tables());
    pack
}

pub(crate) fn queued_for(target: MatchTarget) -> MatchState {
    MatchState::Queued {
        target,
        params: Vec::new(),
        begin: NOW,
        estimate: Duration::from_secs(60),
    }
}

pub(crate) fn queued(dungeon: DungeonId) -> MatchState {
    queued_for(MatchTarget::Dungeon(dungeon))
}

pub(crate) fn hosting_for(target: MatchTarget) -> MatchState {
    MatchState::Hosting {
        target,
        begin: NOW,
        estimate: Duration::from_secs(60),
        guests: BTreeSet::new(),
    }
}

pub(crate) fn hosting(dungeon: DungeonId) -> MatchState {
    hosting_for(MatchTarget::Dungeon(dungeon))
}

/// A guest offered to `host`, not answered yet.
pub(crate) fn offered(dungeon: DungeonId, host: Uid) -> MatchState {
    MatchState::Confirming(Confirming {
        target: MatchTarget::Dungeon(dungeon),
        params: Vec::new(),
        host: Some(host),
        deadline: UnixMillis(NOW.0 + 30_000),
        reply: None,
        agreed: BTreeSet::new(),
        estimate: Duration::from_secs(60),
        members: Vec::new(),
    })
}

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub host: Entity,
    /// `Entity::PLACEHOLDER` when alone.
    pub guest: Entity,
}

impl Harness {
    /// `HOST` alone in its own world.
    pub fn alone() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
        registrar.add(CAPTURE);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: HOST,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack(AvatarTables::default())),
            now: NOW,
        };
        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            host: Entity::PLACEHOLDER,
            guest: Entity::PLACEHOLDER,
        };
        harness.host = harness.spawn(HOST, "host");
        harness.settle();
        harness.sent();
        harness
    }

    /// `HOST` and `GUEST` in the host's world.
    pub fn host_with_guest() -> Self {
        let mut harness = Self::alone();
        harness.guest = harness.spawn(GUEST, "guest");
        let members = vec![HOST, GUEST];
        harness.facts_mut(harness.host).world_members = members.clone();
        harness.facts_mut(harness.guest).world_members = members;
        harness.settle();
        harness.sent();
        harness
    }

    fn spawn(&mut self, uid: Uid, nickname: &str) -> Entity {
        let role = if uid == HOST {
            WorldRole::Owner
        } else {
            WorldRole::Guest
        };
        let player = self
            .registry
            .restore_player(&mut self.world, uid, &SaveEnvelope::default(), role)
            .unwrap();
        let facts = MatchFacts {
            world_host: Some(HOST),
            world_members: vec![HOST],
            in_dungeon: false,
            scene_play_battles: Vec::new(),
        };
        self.world.entity_mut(player).insert(facts);
        self.world.get_mut::<Profile>(player).unwrap().nickname = nickname.to_owned();
        set_prop(&mut self.world, player, PlayerProp::PlayerLevel, 30);
        player
    }

    pub fn ctx(&self, player: Entity, uid: Uid) -> HandlerCtx {
        HandlerCtx {
            uid,
            player,
            client_seq: ClientSeq(7),
            sent_ms: None,
        }
    }

    pub fn facts_mut(&mut self, player: Entity) -> Mut<'_, MatchFacts> {
        self.world.get_mut::<MatchFacts>(player).unwrap()
    }

    pub fn state(&self) -> MatchState {
        self.world
            .get::<MatchState>(self.host)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_state(&mut self, state: MatchState) {
        self.world.entity_mut(self.host).insert(state);
    }

    pub fn set_mp_play(&mut self, player: Entity, play_id: u32, record: PlayRecord) {
        let mut entity = self.world.entity_mut(player);
        let mut records = entity.entry::<PlayRecords>().or_default().into_mut();
        records.mp_plays.insert(play_id, record);
    }

    pub fn mp_play(&self, player: Entity, play_id: u32) -> PlayRecord {
        self.world.get::<PlayRecords>(player).unwrap().mp_plays[&play_id].clone()
    }

    pub fn enter_setting(&self) -> MpSettingType {
        MpSettingType(prop(&self.world, self.host, PlayerProp::MpSettingType) as i32)
    }

    /// Gives the pack a closed `OPEN_STATE_MULTIPLAYER` row; without one it reads open.
    pub fn close_multiplayer(&mut self) {
        let closed = OpenStateRow {
            id: 49,
            ..OpenStateRow::default()
        };
        let avatars = AvatarTables {
            open_states: Table::from_rows("open states", vec![closed]).unwrap(),
            ..AvatarTables::default()
        };
        self.world.resource_mut::<GameData>().0 = Arc::new(test_pack(avatars));
    }

    pub fn set_gcg(&mut self, tables: GcgTables) {
        let mut pack = test_pack(AvatarTables::default());
        pack.set_gcg(tables);
        self.world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    pub fn pass_dungeon(&mut self, dungeon: DungeonId) {
        let mut records = self.world.get_mut::<DungeonRecords>(self.host).unwrap();
        records.passed.insert(dungeon);
    }

    /// Bans `HOST` from `match_id` for `secs` from `NOW`.
    pub fn ban(&mut self, match_id: u32, secs: u64) {
        let entry = PunishEntry {
            times: 1,
            end: UnixMillis(NOW.0 + secs * 1000),
        };
        let punishes = MatchPunish {
            entries: BTreeMap::from([(match_id, entry)]),
            last_refresh: NOW,
        };
        self.world.entity_mut(self.host).insert(punishes);
    }

    pub fn ban_end(&self, match_id: u32) -> Option<UnixMillis> {
        let punishes = self.world.get::<MatchPunish>(self.host)?;
        punish::ban_end(punishes, match_id, NOW)
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    /// Moves the wall clock on by `by` and fires the timers due by then.
    pub fn advance(&mut self, by: Duration) {
        let now = self.world.resource::<WallClock>().now().saturating_add(by);
        self.set_now(now);
        fire_due(&mut self.world, &mut |_| {});
        self.settle();
    }

    pub fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    /// The intents pushed since the last call.
    pub fn captured(&mut self) -> Captured {
        self.world.remove_resource::<Captured>().unwrap_or_default()
    }

    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    /// Every sent message of type `M`, decoded, in send order.
    pub fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        self.sent()
            .into_iter()
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }
}
