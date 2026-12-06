# Human - Multi Match and Co-op

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"Official transfer"

"In the host's world task"

"make a best judgement call"

"Pure logic, outbox + events"

- How the co-op apply is relayed: "Through multi I think is the official behavior. If so, do through
  multi. Otherwise, do game-to-game."

---

# Agent - Multi Match and Co-op

## Scope

Human decisions this plan follows, in the ledger's words: multi emulates the official multiserver
next to a new node binary; a co-op guest is saved, the gate re-points the session to the host's
game server and the guest loads into the host's world task, the same in-process and cross-server;
dungeons run in the host's world task, homes get their own; shared state is the agent's best
judgement; logic crates never see the broker and push intents the game executes.

Builds three services of `src/open-shen-multi`, on the framework of `036_MULTI_SERVICES`:

- `mp`: the co-op directory. Who is open for co-op, who hosts whom, the "join a world" list.
- `match`: the official match pools (dungeon, mp play, general and card game), match units, guest
  offers and team confirmation, and the hand-off that brings matched guests into the host's world
  or, for a card game, into one duel.
- `gcg`: card duel hosting. Rooms that own an `open-shen-gcg-engine` duel, relay each player's
  operations from their game server, push message packs back, run AI seats and timers, settle
  results, and snapshot every running room so a multi restart resumes it. Rooms are partitioned
  across multi processes by duel id and sharded over actor tasks inside one.

Left to other plans: the duel rules and AI (`076_GCG_ENGINE`); the player-side card game, decks,
invitations and the duel table dungeon (`074_FEATURE_GCG`); the player-side match state, start
and cancel packets and punishments (`071_FEATURE_MATCH`); the co-op apply, accept and transfer
itself, including the game-to-game apply relay (`033_GAME_COOP_TRANSFER`); the domain team and
entering a dungeon (`050_WORLD_DUNGEON`); the service framework, partitions, `Pusher` and
`offline::append` (036).

## Depends on

- `036_MULTI_SERVICES`: `MultiService::{Mp, Match, Gcg}`, `run`, the per-partition single
  instance guard, `Partition`, `PartitionMap`, the region-wide services on partition 0,
  `BlobStore`, `BlobKind::GcgRoom`, `Pusher`, `Pushed`, `offline::append`, `ServerCalls`,
  `PlayerLocator::world_of` (assumed there).
- `011_TRANSPORT_BROKER`: `Broker`, `Rpc`, `Topic`, `InstanceTopic`, `PartitionRpc`,
  `PartitionTopic`, `Broker::{route_part, topic_part}`, `Incoming`, `Sender`, `Context`, catalogue
  lines `R.multi.mp.status.*`, `R.multi.match.unit.*`, `R.multi.gcg.duel.create`,
  `R.game.{id}.match.result`.
- `028_NODE`: `PlayerStatusNotify` on `R.node.player.status` (a fanout subscription in each
  process serving `mp` or `match`), `PlayerPresence`.
- `010_INTERNAL_MESSAGES`: `GamePayload::{from_packet, to_packet}`.
- `076_GCG_ENGINE`: `Duel`, `DuelSetup` (with `timers: Option<PhaseTimers>`), `SeatSetup`,
  `DeckList`, `Controller`, `Operation`, `Output`, `Pack`, `Outcome`, `EndReason`, `CardCatalog`,
  `DeckId`, `ai::decide`, `SetupError`, `OpError`, `StoreError`, `CardCatalog::fingerprint`;
  `Duel::apply(catalog, who, op, now) -> Result<Vec<Pack>, OpError>` and
  `Duel::tick(catalog, now) -> Vec<(Controller, Operation, Vec<Pack>)>`, which returns each
  default operation it ran so the host can log it. A duel is deterministic for one seed, setup
  and operation list, and `DuelSetup::{to_bin, from_bin}` and `Operation::{to_bin, from_bin}`
  convert to `open_shen.gcg_engine.DuelSetupBin` and `OperationBin` (076's `proto/store.proto`),
  so a room can be rebuilt by replay.
- `071_FEATURE_MATCH`: `MatchReply::{Agree, Refuse}`, which the game maps onto `confirm(uid,
  agree)` (`Agree` is `true`) when it builds `ConfirmMatchReq` (032).
- `074_FEATURE_GCG`: the `GcgSettle` offline op kind and its message (defined there);
  `check_can_match` and `duel::on_match_formed` on the game side of a card game match.
- `033_GAME_COOP_TRANSFER`: `MpApplyReq` on `R.game.{id}.mp.apply`;
  a host-side pre-approval `coop::pre_approve(&mut World, host: Uid, guests: &[Uid], until)`;
  `TransferReason::MatchJoin`.
- `071_FEATURE_MATCH`: `MatchState` and the intents `StartMatch`, `CancelMatch`, `ConfirmMatch`,
  `ReportMatchMember`, `SyncMatchUnit`.
- `050_WORLD_DUNGEON`: the candidate team the matched players enter the domain through; the
  dungeon row's `type` (`DUNGEON_CHESS` halves the player cap) and its sub type
  (`DungeonDef.sub_kind`, `DUNGEON_SUB_*`), the key of `MatchNewRuleExcelConfigData`.
- `003_TYPES` (assumed): `Uid`, `UnixMillis`, `DungeonId`.
- `open-shen-proto` base messages: `GCGMessagePackNotify`, `GCGAskDuelRsp`, `GCGOperationReq`,
  `GCGOperationRsp`, `GCGHeartBeatNotify`, `GCGSkillPreviewNotify`, `GCGBackToDuelRsp`.

## Design

### Module layout

```
src/open-shen-multi/src/
  mp.rs               MpDirectory (pure) and the mp service loop
  status.rs           node's offline players, one subscription for mp and match (agent)
  matching/unit.rs    MatchUnit, MatchPlayer, MatchKind, Identity (pure)
  matching/pool.rs    Pool: host and guest placement, team pools, expiries (pure)
  matching/bin.rs     multi.proto conversions, effects to MatchResultNotify (pure)
  matching/mod.rs     start: the match.unit subjects and the actor loop
  matching/service.rs MatchService, the state one actor task owns over every pool
  gcg/room.rs         Room around an engine Duel: seats, sequence numbers, timers (pure)
  gcg/snapshot.rs     RoomBin from and to a Room, replay (pure, golden-tested)
  gcg/wire.rs         engine Output and views to base GCG messages (pure, golden-tested)
  gcg/service.rs      the partition's shard actors, snapshot writes, restore at start
```

Each service runs as actor tasks, like node (028): requests, notifies, node status changes and a
1 s `interval` are handled in sequence by one `tokio::select!` per actor, so every operation on a
pool or room is atomic (agent). No I/O is awaited while a decision is half made: pushes are
published after the state change, and settle appends and snapshot writes run as child tasks in a
`JoinSet` reporting back through a channel.

Placement over 036's partitions:

- `mp` and `match` are region-wide state (the directory's join list and each pool need every
  listing and unit in one place, as the official match service keeps one pool per kind), so they
  run on partition 0 only, one actor each.
- `gcg` is partitioned by duel id. The partition that creates a room allocates a `DuelId`
  congruent to its own number modulo the partition count, so every later call reaches it with
  `PartitionMap::of_key(duel_id)`. Inside a partition, rooms are sharded over `gcg.shards` actor
  tasks (default 4, agent) by `(duel_id / partition_count) % shards`; a request goes to its
  room's shard through a channel, and each shard keeps 011's per-viewer push order.

A multi restart loses the directory and the pools. The directory refills within one refresh
interval; a queued unit's next sync is answered `MATCH_NOT_IN_MATCH` and 071 ends the match.
Running duels survive: each room is restored from its snapshot (below).

Metrics, on 036's `/metrics`: units waiting and hosting per pool, offers, confirm timeouts and
rematches, formed teams, rooms per shard, snapshot writes and their latency, restored rooms.

### Co-op directory (`mp`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MpSetting { Refuse, Ask, Free }          // MpSettingType without NONE

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldRole { Solo, Hosting { guests: Vec<Uid> }, GuestOf(Uid) }

pub struct MpListing {
    pub uid: Uid,
    pub nickname: String,
    pub level: u32,
    pub world_level: u32,
    pub head_avatar_id: u32,
    pub head_costume_id: u32,
    pub name_card_id: u32,
    pub signature: String,
    pub setting: MpSetting,
    pub role: WorldRole,
    pub blacklist: Vec<Uid>,         // the listed player's own blacklist
    pub version: Option<ListingVersion>, // None from a game that predates the version
    pub refreshed: Instant,
}

/// Node's login epoch, then the game's count within it; the derived order is the publish order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ListingVersion { pub login_epoch: u64, pub sequence: u64 }

pub struct MpDirectory {
    by_uid: HashMap<Uid, MpListing>,
    host_of: HashMap<Uid, Uid>,
    removed: HashMap<Uid, Tombstone>,   // a removal's version and time, kept for the TTL
}

impl MpDirectory {
    /// Replaces the listing and rebuilds `host_of` entries for its guests; a versioned update
    /// older than the uid's listing or tombstone is dropped.
    pub fn update(&mut self, listing: MpListing);
    /// Unlists unless the listing is newer than `version`, and leaves a tombstone at `version`;
    /// `None` unlists whatever the listing's version and leaves no tombstone.
    pub fn remove(&mut self, uid: Uid, version: Option<ListingVersion>, now: Instant) -> bool;
    pub fn get(&self, uid: Uid) -> Option<&MpListing>;
    pub fn host_of(&self, uid: Uid) -> Option<Uid>;
    /// Official `onGetPlayerMpStatusListRsp`: every listing but the viewer and the viewer's
    /// blacklist; a random sample of at most `limit`.
    pub fn joinable(&self, viewer: Uid, viewer_blacklist: &[Uid], limit: usize,
        below: &mut dyn FnMut(u32) -> u32) -> Vec<&MpListing>;
    /// Drops listings not refreshed within `ttl`, and tombstones older than `ttl`.
    pub fn expire(&mut self, now: Instant, ttl: Duration) -> Vec<Uid>;
}
```

- The game publishes `UpdateMpStatusNotify` (topic) after login, on every change of setting,
  role, level or profile, and every 60 s; `RemoveMpStatusNotify` on any leave of a listed player
  (logout, kick, grace expiry, shutdown, foreign write, transfer), and while a player stops
  passing 033's listing condition (official `checkMpSceneEnterable` as far as the game has the
  facts: only a world's owner, never a full world, a single player scene, an owner leaving for
  another owner's world or a player alone in a dungeon in single mode), relisted with an update
  when it passes again;
  `NO_ENTER` leaves the last listing up unrefreshed, as official, also when another check fails
  later. So the directory holds no guests and no full worlds, a refusing player only until
  its held listing expires, and `joinable` filters only what official's
  list answer does. Listings expire after 180 s without a refresh
  (agent), and a node `PLAYER_PRESENCE_OFFLINE` status removes one at once.
- `mp.status.list` (`GetMpStatusListReq { viewer, blacklist }`) answers `joinable` with
  `limit = 20` (agent; the client list holds about that many).
- `mp.status.get` (`GetMpStatusReq { uid }`) answers one listing, and `PLAYER_NOT_ONLINE` for
  an unlisted uid. The game lists no guest, so a guest's uid answers `PLAYER_NOT_ONLINE` too, and
  the reply's `host` (filled for a `GuestOf` listing) is never set from the game's publishes. 033
  uses it to resolve "join X"; 071's "in co-op" on profiles cannot come from it.
- Agent picks from the build: `MpListing` keeps no `game` (nothing reads it; node locates a
  player); `host_of` is built from the hosts' guest lists only, and a `GuestOf` role answers
  `host_of` first, a branch the game's publishes no longer reach; node's
  `player.status` is read by one fanout subscription per process (`status.rs`) that feeds both
  the directory and the pools, so `mp` and `match` served by two processes each see every status.
- The update and remove topics, like `match.unit.member`, are served in delivery order
  (`serve_topic_in_order`), never a task per message, so one game's notifies on one subject
  reach the actor in the order it published them. Order across the two subjects, and across
  games, comes from a per-uid version (open question 1, human answer): every update and remove
  carries `MpStatusVersion { login_epoch, sequence }`, node's login epoch of the session (a
  transfer to another game is a new login at a higher epoch) and the game's count within it,
  compared in that order. The directory keeps each listing's version, and a removal leaves a
  tombstone with its version for the 180 s listing expiry (agent pick: the expiry bounds the
  tombstones' memory); an update older than the listing or tombstone of its uid is dropped, and
  so is a removal older than the listing. Node's offline status removes at `(login_epoch,
  u64::MAX)`, everything that login published, so an offline for an older login keeps a newer
  login's listing. An update or remove without a version, from a game that predates it, is
  judged as before the version: the update is applied and the remove unlists whatever the
  listing's version, leaving no tombstone (fix review).

```proto
enum MpSettingKind { MP_SETTING_KIND_NONE = 0; MP_SETTING_KIND_REFUSE = 1; MP_SETTING_KIND_ASK = 2;
                     MP_SETTING_KIND_FREE = 3; }           // REFUSE is the client's NO_ENTER
message MpListingBin { uint32 uid = 1; string nickname = 2; uint32 level = 3; uint32 world_level = 4;
                       uint32 head_avatar_id = 5; uint32 head_costume_id = 6; uint32 name_card_id = 7;
                       string signature = 8; MpSettingKind setting = 9;
                       repeated uint32 guests = 10;      // Hosting
                       uint32 host_uid = 11;             // GuestOf; both empty is Solo
                       repeated uint32 blacklist = 12; }
message MpStatusVersion { fixed64 login_epoch = 1; uint64 sequence = 2; }
message UpdateMpStatusNotify { MpListingBin listing = 1; MpStatusVersion version = 2; }
message RemoveMpStatusNotify { uint32 uid = 1; MpStatusVersion version = 2; }
message GetMpStatusListReq { uint32 viewer = 1; repeated uint32 blacklist = 2; }
message GetMpStatusListRsp { int32 retcode = 1; repeated MpListingBin listings = 2; }
message GetMpStatusReq { uint32 uid = 1; }
message GetMpStatusRsp { int32 retcode = 1; MpListingBin listing = 2; MpListingBin host = 3; }
```

An unlisted uid answers `PLAYER_NOT_ONLINE`; a listing with `MP_SETTING_KIND_NONE`, uid 0, or both
`guests` and `host_uid` is a bad request.

The apply and accept relay is not here, as officially: `PlayerMpComp::applyEnterMp` builds
`PlayerApplyEnterMpNotify` with the applicant's game (`src_app_id`), addresses it to the host's
uid and sends it to the game service without a target game; the game's network manager hands it
to node, and `NodeserverService::defaultProcessPacketFunc` looks the uid up
(`PlayerMgr::findPlayerGameserverId`) and forwards it to the host's game, dropping it when the
host is offline. `MpHandler::onPlayerApplyEnterMpNotify` answers back to `src_app_id` directly.
Multiserver never sees an apply. So 033 locates the host through node and sends `MpApplyReq`
straight to the host's game (`R.game.{id}.mp.apply`), with the reply game in the request.

### Matching (`match`)

The pools copy the official multiserver match service (`MatchPoolBase` and its dungeon, mp play,
general and card game pools). Two shapes exist: host and guest (dungeon, mp play), where single
players are offered one at a time to a host's world, and team (general, card game), where a team
forms and every member confirms.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MatchUnitId(Uid);                       // the unit's host uid, as officially

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MatchKind {
    Dungeon(DungeonId),
    MpPlay(u32),                                   // MpPlayMatchExcelConfigData id
    General(u32),                                  // MatchExcelConfigData id
    Gcg(u32),                                      // GCGMatchExcelConfigData id
}

pub struct MatchPlayer {
    pub uid: Uid, pub game: ServerId,
    pub nickname: String, pub level: u32, pub world_level: u32,
    /// Profile for the confirm prompt's player list (`OnlinePlayerInfo`, rebuilt by 071).
    pub name_card_id: u32, pub signature: String,
    pub head_avatar_id: u32, pub head_costume_id: u32,
    pub blacklist: Vec<Uid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity { None, Host, Guest(MatchUnitId) }   // a guest names the host it was offered to

/// Official `SlotContext`: the join time and the guest's player level, for the new player rule.
pub struct Slot { pub since: Instant, pub level: u32 }

pub struct MatchUnit {
    pub id: MatchUnitId,
    pub kind: MatchKind,
    pub players: Vec<MatchPlayer>,                 // host first; the players in its world
    pub wants_host: bool,                          // official expect identity HOST
    pub identity: Identity,
    pub begin: Instant,                            // reset on rematch
    pub joined_team: Option<Instant>,              // a guest's offer time
    pub rematches: u32,
    pub slots: BTreeMap<Uid, Slot>,                // a host's agreed guests on their way
    pub offered: BTreeSet<MatchUnitId>,            // a host's guests offered, not yet answered
    pub synced: Instant,
    pub gcg: Option<GcgUnit>,                      // card game: deck and optional AI deck
}

pub struct PoolRules {
    pub max_players: u8,
    pub guest_confirm: Duration,     // 30 s, MatchUnitBase::isMatchConfirmTimeout
    pub rematch_limit: u32,          // 4, past it the unit fails
    pub slot: Duration,              // 360 s, MatchUnitBase::removeExpiredSlotUid
    pub host_timeout: Duration,      // 3600 s, MatchUnitBase::isMatchTimeout
    pub sync_timeout: Duration,      // 20 s, MatchPoolBase::processMatchTeamVec
    pub team_confirm: Duration,      // general: confirmTime; card game: 60 s
    pub new_player: Option<NewPlayerRule>,  // an enabled MatchNewRuleExcelConfigData row
}

pub struct NewPlayerRule { pub level_boundary: u32, pub time_boundary: Duration }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TeamId(NonZeroU32);

/// A card game unit's duel deck, and the AI deck an AI fallback would use (none for plain PvP).
pub struct GcgUnit {
    pub deck: Vec<u8>,
    pub ai_deck: Option<DeckId>,
    pub ai_after: Option<Duration>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchEffect {
    Started { uids: Vec<Uid>, estimate: Duration },
    Host { host: Uid },
    GuestOffered { guest: Uid, host: Uid, deadline: Instant },
    GuestAgreed { guest: Uid, host: Uid },
    TeamConfirm { team: TeamId, members: Vec<MatchPlayer>, deadline: Instant },
    Agreed { team: TeamId, uids: Vec<Uid>, agreed: Vec<Uid> },
    Dismissed { team: TeamId, uids: Vec<Uid>, reason: RemoveReason, requeued: Vec<Uid> },
    TeamFormed { team: TeamId, kind: MatchKind, members: Vec<Uid> },
    Removed { uids: Vec<Uid>, reason: RemoveReason },
    Requeued { uids: Vec<Uid> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveReason {
    Cancelled, Logout, Interrupted, Refused, ConfirmTimeout, Finished, Timeout, Failed,
    Transferred,
}

impl Pool {
    pub fn new(kind: MatchKind, rules: PoolRules) -> Self;
    pub fn add(&mut self, unit: MatchUnit, now: Instant) -> Result<Vec<MatchEffect>, MatchError>;
    pub fn remove(&mut self, uid: Uid, reason: RemoveReason)
        -> Result<Vec<MatchEffect>, MatchError>;
    pub fn confirm(&mut self, uid: Uid, agree: bool, now: Instant)
        -> Result<Vec<MatchEffect>, MatchError>;
    /// The host's game reports a player entering or leaving its world.
    pub fn member(&mut self, host: Uid, uid: Uid, joined: bool) -> Result<(), MatchError>;
    pub fn sync(&mut self, uid: Uid, players: Vec<MatchPlayer>, now: Instant)
        -> Result<(), MatchError>;
    /// Expiries first, then placement, as one official dealMatch pass.
    pub fn tick(&mut self, now: Instant, rng: &mut impl Rng) -> Vec<MatchEffect>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MatchError {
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
```

Host and guest pools, each `tick` (official `MatchPoolBase::processMatchTeamVec` then
`processMatchUnitWithoutTeam`, at most 2000 waiting units per pass):

1. A unit not synced within `sync_timeout` is removed with `Failed`.
2. A host drops agreed-guest slots older than `slot`. It is finished (`Finished`) when no guest
   is offered to it and its players reach `max_players`; it times out (`Timeout`) after
   `host_timeout` since `begin` with no guest offered or on its way.
3. A guest offered longer than `guest_confirm` without agreeing is rematched: back to waiting
   with a fresh `begin` and `rematches + 1`, `Requeued`; once `rematches` is past
   `rematch_limit` the next timeout removes it with `Failed`, so with the official 4 the sixth
   timeout fails it (`getRematchCount() > 4` in `processMatchTeamVec`).
4. Waiting units without identity: a unit of two or more players, or one with `wants_host`,
   becomes a host (`Host`). A single player is offered to a host chosen from a random sample of up
   to 20 hosts of the pool (official `selectSuitableMatchTeam`; the 100 is `processMatchTeamVec`'s
   expiry sample, and every host is checked for expiry here, agent): the host's world level is not above the guest's, its players plus
   offered guests plus slots are below `max_players`, and no blacklist holds either side
   (`MatchUnitBase::isPlayerInBlacklist`); among those the highest world level wins, then the
   fewest possible players (`MatchPoolBase::computeBestMatchTeam`). A dungeon whose sub type
   (`DUNGEON_SUB_*`) has an enabled `MatchNewRuleExcelConfigData` row (the 7.2 rows are keyed by
   dungeon sub type, not by dungeon) uses the dungeon pool's own rule instead
   (`DungeonMatchPool::computeBestMatchTeam`): hosts are ranked by how many of their players are
   at or past `playerLevelBoundary`, by their wait against `timeBoundary`, then by player count,
   and a guest below the boundary does not fill a host's last slot when no player there is at or
   past it. The comparator is ported as written there, with golden cases: levels are player
   levels (adventure rank) of the host's players, its slots and its offered guests, and the
   wait is whole seconds since the host's team opened. The rule applies to a dungeon when its
   `MatchNewRuleSpecifiedExcelConfigData` row exists (empty in 7.2), else when its sub type row
   is enabled and the dungeon's `limitLevel` is at least the row's `minLevel`
   (`MatchExcelConfigMgr::rewriteMatchNewRuleConfig`).
   No host fits: the single player becomes a host itself.
5. An offer is `GuestOffered`; the guest's agreement is `GuestAgreed` to both, a slot on the
   host, and the guest's unit leaves the pool; a refusal removes the guest (`Refused`) and the
   host keeps matching.
6. `member(host, uid, joined)` adds or drops the player on the host's unit and clears its slot,
   so the host fills as guests actually arrive (official `MatchPlayerJoinNotify` and
   `MatchPlayerQuitNotify`).

`max_players` is 4 for a dungeon, 2 when the dungeon's `type` is `DUNGEON_CHESS`
(`DungeonMatchUnit::initMaxPlayers`), and the mp play row's `maxPlayers`, 4 without a row
(`MatchUnitBase`'s default).

Team pools: general teams form from the row's min player count (`updateMatchTeam`) up to its max
(`isFull`) and confirm within `confirmTime` as it stands, 0 included (`GeneralMatchTeam`). A
general team keeps the params its units share (official `addMatchUnit`: a team with params takes
only a unit sharing one, a team without takes any and stays without) and draws one at its
confirm (`onMatchSucc`), sent as `MatchTeamConfirm.param`, 0 without; each member carries its
`hide_and_seek_hider_count` for 071's hunter pick. Each pass, in uid order, a unit joins the
first forming team it fits or starts one of its own (`processSingleMatchUnit`), so a unit sharing
no param with the others never holds them back. The
card game pool copies the official `gcg_match_pool` and `gcg_match_team`: it pairs two
one-player units (071 adds the player alone) and confirms within 60 s
(`GCGMatchTeam::refreshConfirm`). `TeamConfirm` carries both members' profiles, from which 071
sends `PlayerMatchSuccNotify` with `gcg_match_info` (`notifyMatchSuccToAll`);
each agree is an `Agreed`, which 071 relays as
`PlayerGCGMatchConfirmNotify`; a dismissal is a `Dismissed`, sent as
`PlayerGCGMatchDismissNotify` (`onTeamDismiss`). A unit whose `GcgUnit.ai_deck` is set and whose
wait passed its AI time is paired with an AI seat instead, which agrees after a random 1 to 3 s
(`GCGMatchTeam::onMatchAISucc`); its `TeamConfirm` sets `ai_seat`, so 071 lists the AI after
the player as `notifyMatchSuccToAll` does; plain random PvP units carry none. A refusal or the
deadline removes who did not agree (`Refused`, `ConfirmTimeout`) and puts the rest back with
`Dismissed { requeued }`; so does removing a member mid-confirm (cancel, logout, interrupt,
transfer: the team's `removeMatchUnit`). The match timeout and the sync check skip a confirming
team's members, as official `updateMatchTeam` checks them only while `isInMatch`; its deadline
ends it instead. All agreed: `TeamFormed`; for a card game, multi then creates a
`Match` duel itself (below), and 074's `duel::on_match_formed` takes it on each player's game.

Units leave a pool when the client cancels (`match.unit.remove`, `Cancelled`), when the player
sends a successful domain team invite while matching (`Interrupted`, 071, official
`onDungeonCandidateTeamInviteReq`), when node reports a member offline (`Logout`), and when 071
reports a member transferred (`Transferred`).

The host's dungeon entry is not multi's: after `Host`, the host's world turns multiplayer (071,
033), agreed guests join it (033), and the players enter through 050's candidate team as any
co-op world does.

Matching messages (`multi.proto`):

```proto
enum MatchKindBin { MATCH_KIND_BIN_NONE = 0; MATCH_KIND_BIN_DUNGEON = 1; MATCH_KIND_BIN_MP_PLAY = 2;
                    MATCH_KIND_BIN_GENERAL = 3; MATCH_KIND_BIN_GCG = 4; }
enum MatchRemoveReason { MATCH_REMOVE_REASON_NONE = 0; ... CANCELLED = 1 to TRANSFERRED = 9 }
message MatchPlayerInfo { uint32 uid = 1; string nickname = 2; uint32 level = 3;
                          uint32 world_level = 4; repeated uint32 blacklist = 5;
                          uint32 name_card_id = 6; string signature = 7;
                          uint32 head_avatar_id = 8; uint32 head_costume_id = 9; }
message GcgMatchDeck { bytes deck = 1; uint32 ai_deck_id = 2;       // 074's duel deck, store form
                       uint32 game_id = 3;                           // 0: the default PvP game
                       bool pick = 4; uint32 business_type = 5; }    // business 0: MATCH
message AddMatchUnitReq { MatchKindBin kind = 1; uint32 target_id = 2;  // dungeon, mp play or match id
                          repeated MatchPlayerInfo players = 3; bool wants_host = 4;
                          GcgMatchDeck gcg = 5; repeated uint32 params = 6; }
message AddMatchUnitRsp { int32 retcode = 1; uint64 estimate_ms = 2; }
message RemoveMatchUnitReq { uint32 uid = 1; MatchRemoveReason reason = 2; }
message RemoveMatchUnitRsp { int32 retcode = 1; }
message ConfirmMatchReq { uint32 uid = 1; bool agree = 2; }   // 071 MatchReply::Agree = true
message ConfirmMatchRsp { int32 retcode = 1; }
message MatchMemberNotify { uint32 host_uid = 1; uint32 uid = 2; bool joined = 3; }
message SyncMatchUnitReq { uint32 uid = 1; repeated MatchPlayerInfo players = 2; }
message SyncMatchUnitRsp { int32 retcode = 1; }               // MATCH_NOT_IN_MATCH: no unit
message MatchResultNotify {
  uint32 uid = 1;
  oneof event {
    MatchStarted started = 2; MatchHost host = 3; MatchGuestOffered offered = 4;
    MatchGuestAgreed guest_agreed = 5; MatchTeamConfirm team_confirm = 6; MatchAgreed agreed = 7;
    MatchDismissed dismissed = 8; MatchTeamFormed formed = 9; MatchRemoved removed = 10;
    MatchRequeued requeued = 11;
  }
}
message MatchStarted { uint64 estimate_ms = 1; }
message MatchHost {}
message MatchGuestOffered { uint32 host_uid = 1; uint64 deadline_ms = 2; }
message MatchGuestAgreed { uint32 host_uid = 1; uint32 guest_uid = 2; }
// match_id: the target id (GCGMatchExcelConfigData id for a card game); blacklists left empty
message MatchTeamConfirm { uint32 team_id = 1; uint32 match_id = 2; uint64 deadline_ms = 3;
                           repeated MatchPlayerInfo members = 4; uint32 param = 5;
                           bool ai_seat = 6; }  // ai_seat: a card game's second seat is the AI
message MatchAgreed { uint32 team_id = 1; repeated uint32 agreed = 2; }  // 0: the AI seat
message MatchDismissed { uint32 team_id = 1; MatchRemoveReason reason = 2;
                         repeated uint32 uids = 3; bool requeued = 4; }  // uids: did not agree
message MatchTeamFormed { uint32 team_id = 1; repeated uint32 members = 2; }
message MatchRemoved { MatchRemoveReason reason = 1; }
message MatchRequeued {}
```

The kind and reason are enums with the plan's numbering (wire-identical to `uint32`, agent).
Deadlines are wall clock milliseconds.

`MatchResultNotify` is pushed per player to that player's game (the `game` of the unit's player,
taken from the envelope sender of `AddMatchUnitReq` and refreshed by each sync). A game that gets
an event for a player it no longer holds ignores it; multi's own timers then clean up.

Agent picks from the build:

- Who is pushed, as the official notifies are addressed: `Host` and `Requeued` and `Removed` to
  the unit's owner, `GuestOffered` to the guest, `GuestAgreed` to the guest and its host, team
  events to every member. `Started` answers `AddMatchUnitRsp.estimate_ms` and is not pushed
  (071's `MatchEvent` has no such arm). A member joining the host's world is pushed through the
  host's game.
- The estimate is official `MatchCostTimeInfo`: the last 100 offer waits of the pool averaged,
  1800 s below 50 samples, at least 1 s.
- `remove`, `confirm`, `member` and `sync` answer `MatchError`, mapped to
  `MATCH_NOT_IN_MATCH` (no unit), `MATCH_ALREADY_IN_MATCH`, `MP_MATCH_FULL` and `FAIL` (no prompt
  open, not hosting). A guest that agrees after its host left the pool is rematched (official
  `HOST_UNIT_QUIT`). A player reported joining a host's world is counted with the level its slot
  held until the host's next sync brings its profile; a sync only refreshes players the unit
  already holds.
- Team pools fill in uid order; a dismissed team's remaining members keep their place and
  `begin`. A unit in a confirming team that is removed or expires dismisses the team.
- The service sizes its pools from the `Area::Dungeon` tables multi loads beside `Area::Item`
  (`MatchSizes`): a dungeon at the cap official `DungeonMatchUnit::initMaxPlayers` gives, 2 for a
  `DUNGEON_CHESS` dungeon, else 4, without the new player rule; an mp play at its
  `MpPlayMatchExcelConfigData.maxPlayers` (`MpPlayMatchUnit::initMaxPlayers`; an id without a
  row keeps `MatchUnitBase`'s 4, as official only logs it); a general team from its
  `MatchExcelConfigData` min player count up to its max, confirmed within the row's
  `confirmTime` seconds as they stand, 0 included (`GeneralMatchTeam::initWithMatchUnit`). A
  general team confirms at once when it fills to the max (`isFull`) and otherwise on the pass
  where the units gathered reach the min (`GeneralMatchPool::updateMatchTeam`); a min below 1
  forms at 1 and one above the max at the max, which is what official's two checks give. The
  match rows ride `DungeonTables` (`matches`, `mp_play_matches`), so multi asks for no new area
  (agent). A general id without a row is answered `MP_MATCH_PLAY_NOT_OPEN`, as official
  `GeneralMatchTeam::initWithMatchUnit` fails the team; card game units still are, until the
  duel creation below exists. The `MatchNewRuleExcelConfigData` rows are read into
  `MatchSizes::new_player` per dungeon (Data). The pure pool
  takes every one of these as `PoolRules` and is tested with them.
- A match for a dungeon id missing from the pack keeps the cap of 4; official `initMaxPlayers`
  logs the missing row and keeps `MatchUnitBase`'s 4.

### Card game hosting (`gcg`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuelId(NonZeroU32);            // GCGGameBriefData.game_uid
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifyCode(u32);               // random per room; a stale client is told apart

pub enum Seat {
    Player { uid: Uid, game: ServerId, link: Link },
    Ai { deck: DeckId },                  // 076's NPC deck; 076 has no AI profile type
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link { Loading, Ready, Disconnected { since: Instant } }

pub struct Room {
    pub id: DuelId,
    pub verify: VerifyCode,
    /// The client's `GCGGameBusinessType` value; 074 maps its own `BusinessType` to it.
    pub business: u32,
    pub game_id: u32,                     // GCGGameExcelConfigData id
    pub custom_params: Vec<u32>,
    duel: Duel,
    ops: Vec<(Controller, Operation)>,    // every applied operation in order, for RoomBin.ops
    seats: [Seat; 2],                     // index = Controller::index()
    server_seq: [u32; 2],                 // per viewer, +1 per pushed notify
    ai_due: Option<Instant>,
    state: RoomState,
}

pub enum RoomState {
    WaitingInit { deadline: Instant },
    Running,
    Finished { outcome: Outcome, linger_until: Instant },
}

/// Packets for one viewer, already in client order.
pub struct Delivery { pub uid: Uid, pub game: ServerId, pub packets: Vec<Packet> }

impl Room {
    pub fn create(id: DuelId, verify: VerifyCode, setup: DuelSetup, seats: [Seat; 2],
        catalog: &CardCatalog, seed: u64, now: Instant) -> Result<Self, SetupError>;
    pub fn init_finished(&mut self, uid: Uid, catalog: &CardCatalog, now: Instant)
        -> Vec<Delivery>;
    pub fn operate(&mut self, uid: Uid, op_seq: u32, op: Operation, catalog: &CardCatalog,
        now: Instant) -> Vec<Delivery>;   // ends with GCGOperationRsp for the operator
    pub fn ask(&self, uid: Uid) -> Option<Packet>;           // GCGAskDuelRsp
    pub fn back(&mut self, uid: Uid, game: ServerId) -> Option<Packet>;  // GCGBackToDuelRsp
    pub fn give_up(&mut self, uid: Uid, catalog: &CardCatalog, now: Instant) -> Vec<Delivery>;
    pub fn disconnected(&mut self, uid: Uid, now: Instant);
    /// Timeouts, AI moves, heartbeats.
    pub fn tick(&mut self, catalog: &CardCatalog, now: Instant) -> Vec<Delivery>;
    pub fn outcome(&self) -> Option<&Outcome>;
}
```

Room life:

1. **Create** (`gcg.duel.create`, rpc, to the partition of the first player's uid; or internal,
   when a card game team forms): `CreateGcgDuelReq { business_type (uint32), game_id,
   custom_params, players }` with one or two `GcgPlayerData { uid, nickname, head_avatar_id,
   head_costume_id, characters, cards, card_faces, card_back_id, field_id,
   forbid_finish_challenges }`. One player: the
   other seat is AI with the deck `GCGGameExcelConfigData.enemyCardGroupId` names. Two players:
   both seats are players (PvP invite). The engine validates both decks (076 `SetupError`): a
   table deck (the AI's, or the game row's `cardGroupId` deck a player is given) goes in as 076's
   `SeatKind::Fixed`, a player's own deck as `SeatKind::Built`. A player seat keeps its
   `forbid_finish_challenges` (074's level challenges the bag cannot take, official
   `GCGDuelExtra.forbid_finish_challenge_list`) in its `SeatShow`, shows them to that seat as
   `GCGDuel.forbid_finish_challenge_list` and returns them in its `GcgSettle`.
   Allocate a `DuelId` (a counter in steps of the partition count, starting at the partition's
   number, wrapping, skipping live ids), a random `VerifyCode`, a seed from `rand`. Reply
   `{ retcode, duel_id, verify_code, brief }` where `brief` is a `GamePayload` of
   `GCGGameBriefDataNotify` for the caller to forward. A uid already seated in a running room is
   refused (`GCG_ALREADY_IN_DUEL`); the check and the seating share one lock across the process's
   shards, and a room the engine refuses frees its seats again. A formed card game team creates its duel the same way, in the
   partition of its first player, with `GCGGameBusinessType` `Match`, game
   `CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID` and both units' decks, then pushes `MatchTeamFormed` with
   the duel's brief to each player's game, where 074's `duel::on_match_formed` takes it.
   Every create fills 076's `DuelSetup.timers` from `[multi.gcg.operation_timers]` (default
   none). It is an operator override: set, it times every duel in place of the rule row's own
   timers (076, `RuleConfig::timers`); unset, each duel runs its row's timers, and a row without
   them runs none, as official.
2. **Init** (`gcg.duel.init`, topic): each player's client finishes loading; when every player
   seat is `Ready`, `Duel::start` runs and the first packs go out. Not ready within the rule's
   `initTimeOut` (076's `RuleConfig::init_timeout_ms`; official `GCGPhaseStart` arms it for the
   start confirm, which this wait stands for; read by `GCGGameMode::init`; the obfuscated 7.2 field
   `NHAGNPBLKNA`, matched by value, 100 s for rule 1): the duel ends with
   `EndReason::InitTimeout`.
3. **Operate** (`gcg.duel.operate`, topic): `GcgOperateNotify { duel_id, verify_code, uid,
   request }` where `request` is the client's `GCGOperationReq` as a `GamePayload`. A wrong
   verify code or a uid not seated is dropped at `debug!`. `Duel::apply` applies it; an accepted
   operation is appended to the room's operation log, and every resulting pack is rendered per
   viewer by `wire.rs`. An init or operation from a seat `Disconnected` since a restore is that
   player back: the seat turns `Ready`, re-bound to the notify's `game` when it names one (agent).
4. **Ask** and **back** (rpc): the snapshot for that viewer (`GCGAskDuelRsp` or
   `GCGBackToDuelRsp`), taken after every pack already pushed. `back` also re-binds the seat's
   game to the envelope sender, since a reconnect may land on another game server, and turns the
   seat `Ready` once the duel runs; before the start it stays `Loading`, as its client loads the
   table again. The ask that starts the duel pushes the start to every other `Ready` seat, never
   to the asker, whose snapshot already holds it (agent). As official
   `fillDuelInfo`, the snapshot carries the history: every pack sent since the start, rendered
   for the viewer (`history_msg_pack_list`, official `history_msg_pack_vec_`), and the cards the
   viewer saw once the duel started (`history_card_list`, official `recordHistoryCard`, which
   keeps the cards not hidden then). The room holds both in memory and a replay rebuilds them. A
   seat still loading, so the ask that starts the duel, gets no history: official has sent it
   nothing before its init finish (agent).
5. **Tick**: `Room::tick` calls `Duel::tick`, which runs the default operation of each expired
   timer (076 decides it) and returns every `(Controller, Operation, packs)` it ran; each pair is
   appended to the operation log before its packs go out. An AI seat whose turn it is acts when
   `ai_due` passes: `ai::decide` picks the operation, `Duel::apply` runs it, and it is logged the
   same way, with the tree of its deck's `DeckAi` row (076 "Official trees and AI rows"). The
   think time is drawn per wait from the rule's `Server/Gcg/RuleAi.json` row, official 3.4's five
   `ai_*_think_time` lists (`think.rs`, official `getThinkTime`); a rule without a row waits
   `gcg.ai_think_ms` (1 s, `079#gcg-ai-trees-and-timing`) in every tree phase, and a wait no tree
   phase covers is answered at once under either. A PvE intention seat waits the row's flat
   `monsterThinkMs` (official `monster_think_time_ms`) when the row carries it. The think starts
   when the duel begins waiting on the AI seat (the operation, the AI's own move or the start that
   opened the wait), not at the next 100 ms room pass, so a drawn 5 s goes out 5.0 to 5.1 s after
   the pack before it (agent; official `onTick` arms it on its next pass). `GCGHeartBeatNotify { server_seq }` goes to each ready player every 10 s (agent).
6. **Disconnect**: a node offline status for a seated uid marks it `Disconnected`; the engine keeps
   running and timeouts play its default operations. Not back within the rule's
   `disconnectTimeOut` (`GCGGameMode::init` copies it into the duel's rule): the duel ends with
   `EndReason::Disconnected`. The 7.2 rule 1 holds 120 s (the obfuscated field `EGFNJPBJFGM`,
   matching AstaPS-Resource's `disconnectTimeOut` by value, 018); a rule without the field uses
   `gcg.reconnect_window_ms` (180 s). The in-game check below confirms the client's own
   countdown.
7. **Finish**: after the game-over pack, for each player seat append the `GcgSettle` offline op
   (074) through `offline::append` and push `OfflineOpNotify`, exactly as the official
   `sendGameSettle` uses `SendGCGOfflineOpReq`. The settle survives a game server crash and is
   applied once: its request id is the duel id and verify code, the same on every retry and
   restart, and dbgate queues a request id once per uid. The appends of one room run in one child
   task. Every seat's computed settle is first written into the room's snapshot
   (`RoomBin.pending_settles`, replacing the replay fields), and the appends start only once that
   write landed (at once if the room's writes stopped, or once that write failed `SETTLE_TRIES`
   times in a row, agent), so, unless the room's writes stopped or kept failing, a restart never
   replays a room after one of its seats was queued. Once the room's appends have finished, the
   snapshot keeps only the unqueued settles, or is deleted when none are left (after a write in
   flight landed).
   An append still refused after its tries (`error!`) keeps that seat's settle and the duel id:
   the next start appends exactly the stored settles under the same request ids, without
   replaying (human ruling 2026-11-21). A multi crash before the pending write lands restores the
   room as it was before its last move, with every player away, and no seat was queued yet. A
   stored settle that does not decode is dropped alone (`error!`). The room lingers 60 s so late
   `ask` or `back` calls get the final state, then is dropped.

Snapshots (`gcg/snapshot.rs`). A running room is written to `multi_blob` as
`BlobKind::GcgRoom` (owner the partition, key the duel id) after create and after every change of
its operation list or a seat's `server_seq`, by a child task per room: one write in flight, the
next coalesced, so a burst of operations costs one write after it. A failed write is tried again
after a backoff doubling from 1 s to 60 s; a version conflict or an oversized room stops the
room's writes, logged at `error!` (agent). The snapshot holds what replays the duel, not the engine's
state:

```proto
message RoomBin {               // store.proto, BlobKind::GcgRoom
  uint32 duel_id = 1; uint32 verify_code = 2; uint32 business_type = 3; uint32 game_id = 4;
  repeated uint32 custom_params = 5;
  bytes setup = 6;              // open_shen.gcg_engine.DuelSetupBin, DuelSetup::to_bin
  uint64 seed = 7;
  repeated SeatBin seats = 8;   // player uid and game, or the AI deck
  repeated OpBin ops = 9;       // every applied operation in order: player operations,
                                // Duel::tick defaults and ai::decide moves
  repeated uint32 server_seq = 10;
  uint64 started_at_ms = 11;
  uint64 rules_fingerprint = 12; // 076's CardCatalog::fingerprint when the room was created
  repeated SettleBin pending_settles = 13; // a finished room: only these and duel_id are set
}
message SeatBin { uint32 uid = 1; uint32 game = 2; uint32 ai_deck = 3;
                  repeated uint32 forbid_finish_challenges = 7; }  // 4 to 6: the show
message OpBin { uint32 controller = 1; bytes op = 2; }   // op: OperationBin, Operation::to_bin
message SettleBin { uint32 uid = 1; bytes settle = 2; } // settle: transport's GcgSettle
```

`snapshot::pending_bin(id, &[Settle]) -> RoomBin` writes a finished room; `snapshot::restore`
returns `Restored::Room(Room)` for a running room and `Restored::Settles(Vec<Settle>)` for one
with pending settles, checked before the rules fingerprint, so a stored settle is appended as it
was computed even under other rules. Unit tests: the pending settles' round trip through
`pending_bin` and `restore`, the replay choice (pending settles over a replay or a disconnect
settle), the `SettleBin` golden bytes, an undecodable stored settle dropped alone. Service
tests: one seat's append refused, its settle alone stays in the snapshot, and after a restart it
is appended with the duel's real result; no append goes out while the pending write is held.

At start, each gcg partition loads its `GcgRoom` blobs (`load_all`), replays each with 076's
engine (`DuelSetup::from_bin`, `Duel::new` with the seed, then `Duel::apply` for every logged
operation in order after `Operation::from_bin`), marks every player seat `Disconnected` from now
(so each player has the full reconnect window), restarts timers from now, and serves again; a
client returns through `back`. A snapshot whose `rules_fingerprint` differs from the running
catalog's is not replayed (076; human ruling) and is settled like one that fails to replay. A
snapshot that fails to replay (a decode `StoreError`, a `SetupError`, or `apply` refusing a
logged operation) is logged at `error!`, its players get a `GcgSettle` with
`EndReason::Disconnected` for both sides (no winner, agent), stored as its pending settles, and
the snapshot is deleted once they are queued. Snapshots carry no
`GamePayload` (010: persisted messages never do).

Ordering (agent): every packet for one viewer, including the `GCGOperationRsp` that answers
their operation, rides `R.game.{id}.push.gcg` from the room's one shard actor, so 011's S4 keeps
them in order. Operations come in on a topic for the same reason; a request and reply would race the
pushes. The official order, message packs before the operation response, is kept inside
`Room::operate`'s output.

```proto
message GcgPushNotify {
  uint32 uid = 1;
  uint32 duel_id = 2;
  repeated GamePayload packets = 3;     // client commands for uid, in order
}
```

The game side (074) forwards each packet to the client through the outbox. It keeps a
`op_seq -> client_seq` map for the pending operations so the forwarded `GCGOperationRsp` carries
the client sequence of the `GCGOperationReq` it answers.

`wire.rs` (pure):

```rust
pub fn pack_notify(packs: &[Pack], viewer: Controller, server_seq: u32) -> GCGMessagePackNotify;
pub fn duel_snapshot(duel: &Duel, viewer: Controller, room: &RoomMeta) -> GCGDuel;
pub fn operation_from(request: &GCGOperationReq) -> Result<(u32, Operation), WireError>;
pub fn brief(room: &RoomMeta, players: &[GcgPlayerData]) -> GCGGameBriefData;

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    #[error("operation has no op set")] Empty,
    #[error("operation {0} is not supported")] Unsupported(&'static str),
}
```

Hidden information is decided by the engine's per-viewer view (076); `wire.rs` only maps fields.
A `CardHenshin` (076 "Character change vocabulary") goes out as `GCGMsgCardHenshin`, its card
filled as a card update's and its skill list from the message, which the 7.2 client files under
the guid in place of the old card's.
`GCGOperationVehicle` is the engine's `Operation::Attack` with its skill and dice, as 076 uses a
Technique through `Attack`; its target list is dropped, since no Technique script reads
`Selected` (agent). `Discover` is `Operation::Discover`. `DiscoverRefresh` and
`ChangeCharacterIndex` stay `WireError::Unsupported` until the client recovery below lands.

PvE intentions: `plan` fills the AI seat's `SeatSetup.intentions` from the game's
`GcgTables::pve_intentions` rows (076 "PvE intentions"); a player seat gets none. `wire.rs` maps
`Msg::PveIntentionInfo` to `GCGMsgPVEIntentionInfo` (the map keyed by card guid, each value
naming its guid again) and `Msg::PveIntentionChange` to `GCGMsgPVEIntentionChange`
(`GCG_INTENTION_CHANGE_TYPE_RM`), and `duel_snapshot` fills `GCGDuel.intention_list` from
`Duel::intentions`, as official `GCGMonsterController::toClient`.

#### Discover refresh and character order (7.2)

Official 3.4 has neither operation. What the 7.2 client holds (static, from its metadata and protobuf classes):

- `GCGMessage` has three cases 3.4 lacks: `change_character_index` (248: a side and its new
  character index list), `discover_refresh_count` (1137: a side and a count) and
  `discover_refresh` (1539: a side, the new offer guids and a count); also `discover_end` (230).
  The client raises `DiscoverRefreshCountUpdate`, `DiscoverCandidateUpdate` and
  `ChangeCharacterIndex` events from them.
- The 7.2 `Discover` phase detail carries five fields beside `guid_list` (three `uint32`, two
  `bool`); 6.6 named one of the bools `is_can_refresh`.
- No 7.2 card game table holds a refresh count, and no card script of the pack reorders
  characters; the client's `ABC_DISCOVER_PHASE` (beside the `ActivityGCGPVPABC*` tables) points
  at an activity duel mode as their source, not a card.
- Recovered from the 7.2 client (static, 11-26-2026):
  - Op 13 is sent by the discover page's refresh button with an empty
    `GCGOperationDiscoverRefresh`; what shows or enables the button is not located (still open
    after 11-28: 2 is named `is_can_refresh`, but no reader of it driving the button is located,
    and the button may hang on the player field's refresh count, 623, instead).
  - Op 3 is sent by a move-left or move-right on a character card: the list is the side's whole
    character zone as card guids, with the moved card swapped with its neighbour, so it holds
    guids in their new order, not slot indices. The client sends it only while its own controller
    has a non-zero entry in the current phase's allowed-controller map, the same check its other
    operations make; no phase is named.
  - `GCGMessage` cases 248, 1137, 1539 and 230 are turned into pooled client actions by one case
    switch; the readers of their fields are not located. The count's obfuscated name in 1137 and
    1539 is also `GCGPlayerField`'s 7.2 field 623 (dump), which points at a per-side refresh count
    kept on the player field.
  - The `Discover` detail's uint32s 1, 5 and 10 and bools 2 and 6 have no reader located; 5 shares
    its obfuscated name with `GCGMsgDiscoverEnd`'s 3.
- Recovered from the 7.2 client (static, 11-28-2026): the discover phase model's reader
  (0x1498DB360) copies every field of the `Discover` detail.
  - 5 is the offer's kind, held as the client enum `GCG_DISCOVER_CARD` 0, `_ALL` 1, `_CHARACTER`
    2, `_BUFF` 3, `_TALENT` 4; 10 is what picking does, the enum
    `GCG_DISCOVER_EFFECT_ADD_TO_HAND` 0, `_ADD_TO_ONSTAGE` 1, `_ADD_TO_DECK` 2,
    `_REPLACE_CHARACTER` 3, `_BREAK_UP_CHARACTER` 4. Neither enum is in base.
  - 2 is `is_can_refresh` (mapped, golden test): the 7.2 discover queue check (0x14C49D050)
    returns the model bool fed from 6, and the 7.0 client's twin of that check returns the model
    bool its writer fills from 7.0's unnamed 12, so 7.2's 6 is that unnamed bool and 2 is 7.0's
    `is_can_refresh` (11). What 6 means is not recovered; the check's caller is
    `HCKMGNPOMLC.LIABBPNLIKG` (0x151483ED0).
  - The obfuscated names prove it too, as one version names a field the same in every message:
    7.0's `is_can_refresh` name is also a bool of the two roguelike gacha messages, and 7.0's
    unnamed 12 shares its name with `{level_id, bool}` and `{repeated uint32, bool}` messages.
    7.2's 6 shares its name with the 7.2 twins of those two (the list's name matches 7.0's through
    `GCGAutoBattleCardDetailInfo`), and 7.2's 2 is named in no other message, so 2 is
    `is_can_refresh`.
  - 1 is 7.0's `extra_info`: both models keep one uint32, which 7.0 writes from its 4.
- Recovered from the 7.2 client (static, 11-29-2026):
  - The discover model (`EDABPJDJPOJ`, written by 0x1498DB360) keeps 6 at +0x20 and 2 at +0x21.
  - The refresh button is the card game main page's `BtnRefresh`. The discover page handler
    (0x1489F2390, base of both handlers of the `DiscoverToggleTableCardShow` event) shows it
    only outside a replay or a spectated duel, and only when the own side's current discover
    model has 2 (`is_can_refresh`) set (0x1489F2480). The count plays no part in it.
  - 6 has one reader, the queue check 0x14C49D050: it is true while a queued `Discover` phase
    change carries 6. Its only caller, the phase-entry turn tip (0x151483ED0), then skips the
    "your action" and "opponent's action" tips for the phase being entered. A server that never
    sets 6 keeps the tips; the discover flow does not change.
  - The readers of the three `GCGMessage` cases are client actions built from the message case:
    - 248 `change_character_index` (action `JJBFPFDKBKN`, message `{repeated uint32
      new_character_index_list = 12; uint32 controller_id = 10}`): replaces that side's character
      zone (zone type 3) card list with the guids in their new order, lays the zone out again
      and raises `ChangeCharacterIndex` (16), for either side.
    - 1137 `discover_refresh_count` (action `NHDCMMHLBKK`, message `{uint32 controller_id = 12;
      uint32 count = 11}`): stores the count on that side's player model (+0x5C, the field
      `GCGPlayerField` 623 serialises) and raises `DiscoverRefreshCountUpdate` (83).
    - 1539 `discover_refresh` (action `MOCIFGOKFNP`, message `{repeated uint32 guid_list = 13;
      uint32 count = 5; uint32 controller_id = 7}`): stores the count as 1137 does; for the own
      side it also replaces the current discover model's offer with `guid_list` and raises
      `DiscoverCandidateUpdate` (84) after 83. For the opponent only the count is kept.
  - Op 3 is sent by the main page's `AbcBtnMoveCharLeft` and `AbcBtnMoveCharRight` in
    `AbcMoveCharGrp`, the Automatic Artistry lineup controls; no other sender is located.
  - Both operations are Automatic Artistry's (074 "Heated Battle Mode", `ABC`, game 26
    `PVE_ABC`; GCG-65). Its rules (Fandom wiki, Heated Battle Mode: Automatic Artistry): lineups
    are drawn at random between battles, and before each battle the player can "adjust their
    position within the party". The client's discover kinds `_CHARACTER`, `_BUFF`, `_TALENT`,
    the effects `_ADD_TO_ONSTAGE`, `_REPLACE_CHARACTER` and `_BREAK_UP_CHARACTER`, its
    `ABC_DISCOVER_PHASE` and the wire phases `GcgPhaseAutoBattleCardStart` (13), `Main` (14)
    and `PreMain` (15) belong to the same mode. The wiki's card game rules name neither
    mechanic, no card script of the pack uses either (above), and the only 7.2 card game table
    that may hold a refresh count is `ActivityGCGPVPABCOverallExcelConfigData`, whose columns
    are unnamed.

Design: both operations are Automatic Artistry's (GCG-65's prerequisite). Built on the base
schema (GCG-30, 11-30-2026): `Operation::DiscoverRefresh` is taken in a `Discover` wait of its
side while the side's `Field.discover_refreshes` is above 0, and the detail's `is_can_refresh`
(2) is set from that count; it takes one off the count, draws a new offer of the same size from
the whole pool and sends `discover_refresh` (the new guids for the picker, the count only for the
opponent, as the client keeps only the count) then `discover_refresh_count`, and the old offer's
cards leave the duel. With no count left, or outside a discover, it is refused
(`GCG_OP_NOT_ALLOW`). Nothing grants a count yet, as no
duel the engine runs is Automatic Artistry's. `Operation::ChangeCharacterIndex` is parsed and
stored but refused in every phase, as no recovered phase takes it; the engine sends
`change_character_index` (the side's guids in their new order) when an effect swaps places
(rule 3's Overloaded, 076 "Rule 3 reactions (7.2)"). Still to recover with the mode: which wire
phase takes op 3 (the client checks only its controller permission), which overall column is
the refresh count, whether a refresh costs anything, and the player field's count (623), which
the base snapshot has no field for.

Built with the mode (12-01-2026, 076 "Automatic Artistry (7.2)"): an Automatic Artistry duel
starts each side at `discover_refreshes` (multi's `ARTISTRY_DISCOVER_REFRESHES`, 1, agent; 079
"Automatic Artistry runs") and sends each side's `discover_refresh_count` at its start. Op 3 is
taken in the preparation (`AUTO_BATTLE_CARD_PRE_MAIN`, 15), the one phase that allows both sides
while the lineup can still change (agent: the client checks only its controller permission);
every other phase still refuses it. The duel snapshot carries each side's count as the player
field's `refresh_count` (base 18, 7.2 623), which the 7.2 client's duel load copies into the
side's count (12-06-2026).

Subjects (lines for 011's catalogue, all `Q` except pushes; `{part}` is 036's partition token,
rendered `p<n>` by 011's grammar: `p0` for `mp` and `match`, `of_key(duel_id)` for a duel, `of_uid`
of the first player for a create). Every multi route is built with 011's `PartitionRpc` and
`PartitionTopic` (`Broker::route_part` and `topic_part`, passing `Partition.0`):

```
  R.multi.{part}.mp.status.update     topic  Q  game -> multi   UpdateMpStatusNotify
  R.multi.{part}.mp.status.remove     topic  Q  game -> multi   RemoveMpStatusNotify
  R.multi.{part}.mp.status.list       rpc    Q  game -> multi   GetMpStatusListReq
  R.multi.{part}.mp.status.get        rpc    Q  game -> multi   GetMpStatusReq
  R.multi.{part}.match.unit.add       rpc    Q  game -> multi   AddMatchUnitReq
  R.multi.{part}.match.unit.remove    rpc    Q  game -> multi   RemoveMatchUnitReq
  R.multi.{part}.match.unit.confirm   rpc    Q  game -> multi   ConfirmMatchReq
+ R.multi.{part}.match.unit.member    topic  Q  game -> multi   MatchMemberNotify
+ R.multi.{part}.match.unit.sync      rpc    Q  game -> multi   SyncMatchUnitReq
  R.multi.{part}.gcg.duel.create      rpc    Q  game -> multi   CreateGcgDuelReq
  R.multi.{part}.gcg.duel.init        topic  Q  game -> multi   GcgInitFinishNotify
  R.multi.{part}.gcg.duel.operate     topic  Q  game -> multi   GcgOperateNotify
  R.multi.{part}.gcg.duel.ask         rpc    Q  game -> multi   GcgAskDuelReq
  R.multi.{part}.gcg.duel.back        rpc    Q  game -> multi   GcgBackToDuelReq
  R.multi.{part}.gcg.duel.give_up     rpc    Q  game -> multi   GcgGiveUpReq
  R.multi.{part}.gcg.duel.gm          rpc    Q  game -> multi   GcgGmReq
  R.multi.{part}.gcg.duel.preview     topic  Q  game -> multi   GcgPreviewAskNotify
  R.multi.{part}.gcg.pick.call        rpc    Q  game -> multi   GcgPickCallReq
  R.game.{id}.match.result     topic  F  multi -> game   MatchResultNotify
+ R.game.{id}.push.gcg         topic  F  multi -> game   GcgPushNotify
```

`ask`, `back` and `give_up` on a room that no longer exists answer `GCG_DUEL_NOT_FOUND`; 074 then
ends the duel on its side and takes the player out of the duel table dungeon. After a multi
restart a restored room answers as before, so only a duel whose snapshot could not be replayed
surfaces this way.

### Configuration

```toml
[multi.match]
guest_confirm_ms = 30000        # official values; operators may tune them
rematch_limit = 4
slot_ms = 360000
host_timeout_ms = 3600000
sync_timeout_ms = 20000
gcg_team_confirm_ms = 60000
gcg_pick_ai_ms = 120000         # a lone pick match player's AI seat; 0 never (074, 079)

[multi.gcg]
shards = 4
reconnect_window_ms = 180000    # only for a rule row without disconnectTimeOut
ai_think_ms = 1000              # only for a rule without a RuleAi.json row
heartbeat_ms = 10000
linger_ms = 60000
# [multi.gcg.operation_timers]  # none by default; 076's PhaseTimers: turn_ms, start_bonus_ms,
#                               # roll_bonus_ms, round_bonus_ms
```

They deserialize into `MatchConfig` and `GcgConfig` (`serde(default, deny_unknown_fields)`), the
`r#match` and `gcg` fields of 036's `MultiConfig`; `GcgConfig::operation_timers` is an
`Option<PhaseTimers>` copied into every `DuelSetup.timers`, overriding the rule row's timers. The
init timeout has no key: it is always the rule's `initTimeOut`, which 076 carries as
`RuleConfig::init_timeout_ms` (no engine wait uses it).

## Persistence

Running duel rooms: `RoomBin` in `multi_blob` (`BlobKind::GcgRoom`, owner the partition, key
the duel id), deleted when the room is dropped; in 010's lock file and golden-tested with the
other `store.proto`
messages. A duel's result is persisted as a `GcgSettle` offline op, which is 015's queue. The
directory and the pools are memory only: a lost listing returns with the next refresh, and a
lost unit ends at its next sync.

## Events and intents

Multi has no ECS. Game side: 071 pushes `StartMatch`, `CancelMatch`, `ConfirmMatch`,
`ReportMatchMember`, `SyncMatchUnit`; 074 pushes
`CreateDuel` (`R.multi.gcg.duel.create`), `ForwardDuelInit` (`R.multi.gcg.duel.init`),
`ForwardDuelOperation` (`R.multi.gcg.duel.operate`), `AskDuel`, `BackToDuel`
(`R.multi.gcg.duel.back`), `GiveUpDuel`; 033 and 066 publish the mp status.
The game executes them through 036's `ServerCalls`; pushes come back through `WorldHandle::run`.

## Packets

None from multi directly, but multi builds these base messages for 074 to forward unchanged:
`GCGGameBriefDataNotify`, `GCGMessagePackNotify`, `GCGOperationRsp`, `GCGAskDuelRsp`,
`GCGBackToDuelRsp`, `GCGHeartBeatNotify`, `GCGSkillPreviewNotify`. Client order for one viewer:
all message packs an operation caused, then its `GCGOperationRsp`; `server_seq` increases by one
per `GCGMessagePackNotify` and `GCGHeartBeatNotify` repeats the latest.

## Data

- `DungeonExcelConfigData` `type` (`DUNGEON_CHESS` caps a match at 2) and its sub type (the
  `MatchNewRuleExcelConfigData` key): exist for 7.2.
- `MatchNewRuleExcelConfigData`: exists for 7.2, rows keyed by dungeon sub type
  (`BCMOHBGGMOD`, a `DUNGEON_SUB_*` string), not per dungeon. `IOIILDAEIBE` is `isEnable`,
  `AGHPDAGFGBD` `playerLevelBoundary` and `LLMLEMBBHAE` `timeBoundary` (11-24-2026). The 7.2
  client has no class for the table (none of its five keys is a field in the client metadata),
  so the reading rests on the data: `isEnable` is the one bool; the level boundary must sit above
  `minLevel` for the rule to split anyone (55 and 50 over 50 and 45, where 5 would rank every
  eligible player experienced); and AstaPS-Resource keeps this table's columns, as it keeps the
  other two tables no client code reads (`GCGWeekRefreshExcelConfigData`,
  `GCGSceneDistributionExcelConfigData`), in the 3.4 declaration order: sub type, `is_enable`,
  `min_level`, `player_level_boundary`, `time_boundary`. `MatchNewRuleSpecifiedExcelConfigData` is
  empty in 7.2 and not read.
- `MpPlayMatchExcelConfigData` (`maxPlayers`): exists, every row a past activity.
- `MatchExcelConfigData`: `confirmTime` named; the player counts are scrambled. 3.4 holds
  `min_player_num` and `max_player_num`, both read (the min in `GeneralMatchPool::updateMatchTeam`,
  the max in `GeneralMatchTeam::isFull`); in 7.2 `JNFFFEJOJCH` is never below `KPJOLGGKMLH` and
  three rows (103801 to 103803) read 4 and 2, so `JNFFFEJOJCH` is the max and `KPJOLGGKMLH` the
  min (agent, by value; the real-pack test asserts no row breaks it). AstaPS-Resource's
  `MatchExcelConfigData` (7.1 and 7.2, same ids) names the two the other way, `maxPlayerNum` 2
  and `minPlayerNum` 4 on those rows; that reading gives a max below the min, which no pool can
  fill, so the value reading stands until the 7.2 client confirms it (018's entries table).
  `MatchRow` reads `maxPlayerNum` and `minPlayerNum`, with the 7.2 keys as aliases, so 018's
  name map can rename them. `ConstValueExcelConfigData` `CONST_VALUE_GENERAL_MATCH` is not
  read.
- `GCGMatchExcelConfigData`: three rows, only `id` in the 7.2 dump; `GCGRuleExcelConfigData`:
  three rows, fields obfuscated in 7.2. 018's entries table names `NHAGNPBLKNA` as `initTimeOut`
  and `EGFNJPBJFGM` as `disconnectTimeOut`, matched by value against AstaPS-Resource's rule 1.
  The think time is not in the 7.2 client: its rule class holds two lists (`elementReactionList`
  and `PAIFIHPOAHB`, 1 to 10 on rule 1) and seventeen scalars, every one matched by value to a
  3.4 or client column, none a think time; the pack's `Server/Gcg/RuleAi.json` carries 3.4's
  (`079#gcg-ai-trees-and-timing`), and `gcg.ai_think_ms` stands in for a rule without a row.
- `GCGGameExcelConfigData` (`cardGroupId`, `enemyCardGroupId`, `ruleId`), `GCGDeckExcelConfigData`
  and every table 076 lists: exist; the skill logic does not (076).

## Tests

Unit tests:

- `joinable_drops_only_the_viewer_and_the_viewers_blacklist`
- `updating_a_host_rebuilds_host_of_for_its_guests`
- `listings_expire_after_the_ttl_without_a_refresh`
- `an_update_older_than_the_listing_is_dropped`
- `a_late_update_does_not_relist_a_removed_player`
- `a_removal_older_than_the_listing_keeps_it`
- `an_offline_ends_its_login_and_keeps_a_newer_logins_listing`
- `a_tombstone_expires_with_the_listing_ttl`
- `a_late_update_after_a_versioned_remove_is_not_listed` (service, on the in-process bus)
- `a_unit_of_two_players_becomes_a_host`
- `a_single_player_is_offered_to_the_highest_world_level_host_that_fits`
- `a_host_above_the_guests_world_level_is_never_offered`
- `a_blacklist_either_way_keeps_a_guest_from_a_host`
- `no_fitting_host_makes_the_single_player_a_host`
- `a_guest_that_does_not_confirm_in_30_s_is_rematched_with_a_fresh_begin`
- `the_sixth_confirm_timeout_fails_the_guest`
- `an_agreed_guests_slot_expires_after_360_s`
- `a_host_finishes_when_its_world_reaches_the_cap`
- `a_chess_dungeon_caps_at_two`
- `a_chess_dungeon_matches_two_players_and_any_other_four` (`MatchSizes` from dungeon rows)
- `match_rows_size_the_mp_play_and_general_pools_and_only_a_general_needs_its_row`
- `a_general_min_below_one_forms_at_one_and_above_the_max_forms_at_the_max`
- `a_general_row_without_a_confirm_time_confirms_at_once_as_official`
- `mp_play_and_general_pools_open_and_the_card_game_stays_closed`
- `a_general_team_confirms_once_its_minimum_waits_below_the_maximum`
- `a_general_match_row_reads_the_3_4_names_once_the_name_map_renames_them`
- `a_chess_dungeons_pool_takes_two_players`
- `a_host_times_out_after_an_hour_without_guests`
- `an_unsynced_unit_is_removed_after_20_s`
- `the_new_player_rule_keeps_the_last_slot_for_an_experienced_player` (golden cases from
  `DungeonMatchPool::computeBestMatchTeam`)
- `a_general_team_confirms_within_its_confirm_time_and_requeues_the_agreed`
- `two_card_game_units_pair_and_form_after_both_agree`
- `a_card_game_team_confirm_carries_both_members_profiles`
- `a_created_duel_takes_its_timers_from_config_and_none_by_default`
- `room_waits_for_every_player_seat_before_starting`
- `init_timeout_ends_the_duel_with_init_timeout`
- `operation_with_a_wrong_verify_code_is_ignored`
- `operator_receives_message_packs_before_the_operation_rsp`
- `server_seq_increases_by_one_per_pack_notify_per_viewer`
- `an_ai_seat_acts_once_its_think_time_passes`
- `the_ai_seats_first_action_of_a_round_is_timed_from_the_players_pass`
- `each_later_action_is_timed_from_the_ai_seats_own_last_move`
- `an_action_after_the_players_forced_choice_is_timed_from_the_choice`
- `timer_defaults_and_ai_moves_are_logged_in_the_order_they_ran`
- `a_disconnected_player_loses_after_the_rules_disconnect_timeout`
- `a_rule_without_disconnect_timeout_uses_the_configured_window`
- `init_waits_for_the_rules_init_timeout`
- `duel_ids_of_a_partition_are_congruent_to_its_number`
- `a_replayed_snapshot_reaches_the_same_state_and_server_seq`
- `a_snapshot_whose_logged_op_the_engine_refuses_settles_as_disconnected`
- `a_snapshot_with_another_rules_fingerprint_settles_without_replaying`
- `room_bin_encoding_matches_the_golden_bytes`
- `pending_settles_survive_a_snapshot_round_trip`
- `a_snapshot_with_pending_settles_restores_them_instead_of_replaying`
- `an_undecodable_pending_settle_drops_only_itself`
- `settle_bin_encoding_matches_the_golden_bytes`
- `back_to_duel_rebinds_the_seat_to_the_new_game_server`
- `pack_notify_encoding_matches_the_golden_bytes` (and one golden per `wire.rs` function)

Service tests on the in-process broker, time paused:

- `a_finished_duel_appends_one_settle_per_player_and_pushes_it`
- `a_settle_that_is_not_queued_keeps_the_snapshot_for_the_next_start`
- `a_seat_whose_settle_is_not_queued_gets_its_own_result_after_a_restart`
- `a_settle_is_appended_only_once_its_pending_write_landed`
- `a_settle_is_appended_once_its_pending_write_failed_every_try`
- `a_halted_room_appends_its_settles_at_once`
- `node_offline_status_removes_queued_units_and_directory_listings`
- `pushes_for_one_viewer_arrive_in_order_across_many_operations`
- `a_restarted_partition_restores_its_rooms_and_answers_back`
- `a_burst_of_operations_writes_one_coalesced_snapshot`
- `a_formed_card_game_team_creates_one_duel_and_pushes_it_to_both_games`
- `a_sync_after_a_restart_answers_not_in_match`

In-game checks live in `docs/CATALOGUE.md` (13.1, 13.6, 10.17, 12.6 and 12.9) under the feature
each proves:

- The co-op list and blacklist: MP-5.
- Co-op and general matching: MP-37, MP-42.
- Card game matching: FEA-212, GCG-45.
- Duels in multi: GCG-31, GCG-33, GCG-89 (reconnect), GCG-32 (a multi restart).

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `multiserver/src/mp/mp_player_mgr.cpp`, `multiserver/src/handler/mp_handler.cpp`
  (`onUpdateMpStatusNotify`, `onGetPlayerMpStatusListReq`).
- hk4e-sources: the apply relay, `gameserver/src/player/mp/player_mp_comp.cpp` (`applyEnterMp`),
  `gameserver/src/network/network_mgr.cpp` (`sendPacket`: a game-service packet with no target
  game goes to node), `nodeserver/src/service/nodeserver_service.cpp`
  (`defaultProcessPacketFunc`, `findPlayerGameserverId`), `gameserver/src/handler/mp_handler.cpp`
  (`onPlayerApplyEnterMpNotify`).
- hk4e-sources: `multiserver/src/service/match/match_pool_base.cpp` (`dealMatch`,
  `processMatchTeamVec`, `processMatchUnitWithoutTeam`, `selectSuitableMatchTeam`,
  `computeBestMatchTeam`, `confirmGuestUnit`, `rematch`, `notifyMatchStart`),
  `dungeon_match_pool.cpp` (`computeBestMatchTeam`, `computeOldPlayerCount`),
  `general_match_pool.cpp`, `general_match_team.cpp` (`refreshConfirm`), `gcg_match_pool.cpp`,
  `gcg_match_team.cpp` (`refreshConfirm`, `onMatchAISucc`), `match_unit_base.cpp`
  (`isMatchTimeout`, `isMatchConfirmTimeout`, `removeExpiredSlotUid`, `isMatchFinish`,
  `isPlayerInBlacklist`, `DungeonMatchUnit::initMaxPlayers`, `GCGMatchUnit::isMatchAI`),
  `match_team.cpp` (`getHostMatchUnit`).
- hk4e-sources: `gameserver/src/handler/dungeon_handler.cpp`
  (`onDungeonCandidateTeamInviteReq` interrupts a running match).
- hk4e-sources: `gameserver/src/player/match/player_match_comp.cpp`
  (`onPlayerApplyEnterMpAfterMatchAgreedNotify`, `onHostUnitMatchSucc`).
- hk4e-sources: `multiserver/src/handler/gcg_handler.cpp` (`onServerGCGCreateSingleGameReq`,
  `onServerGCGOperationReq`, `onServerGCGBackToDuelReq`, `sendGameSettle`),
  `multiserver/src/card_game/gcg_game_mgr.cpp` (`createPVEGameMode`, `onTimer`),
  `multiserver/src/card_game/game_mode/gcg_game_mode.cpp` (`init`: the rule's `initTimeOut`,
  `disconnectTimeOut` and think time; `process`, `trySendMsgPack`, `onInitTimeout`,
  `onOpTimeout`), `multiserver/src/service/gcg_service.cpp`.
- hk4e-sources: `hk4e_proto/src/server_only/cmd_mp.server.pb.cc`, `cmd_match.server.pb.cc`,
  `cmd_gcg.server.pb.cc` (`ServerGCGVerify`, `ServerGCGMessagePackNotify`, `SendGCGOfflineOpReq`).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_gcg.proto` (`GCGOperationReq`,
  `GCGMessagePackNotify`, `GCGDuel`, `GCGGameBriefData`), `cmd_match.proto`, `cmd_mp.proto`.
- animegamedata2: `ExcelBinOutput/MatchExcelConfigData.json`, `MatchNewRuleExcelConfigData.json`,
  `GCGMatchExcelConfigData.json`, `GCGGameExcelConfigData.json`, `GCGRuleExcelConfigData.json`,
  `ConstValueExcelConfigData.json`. AstaPS-Resource: `ExcelBinOutput/GCGRuleExcelConfigData.json`
  (the rule's field names).

## Tasks

- [x] Report to the lead: the catalogue lines for 011 in their partitioned form; for 018, the
  `GCGRuleExcelConfigData` think time field and confirmation of the `MatchNewRuleExcelConfigData`
  candidates.
- [x] Confirm the `MatchNewRuleExcelConfigData` candidate fields (`IOIILDAEIBE`, `AGHPDAGFGBD`,
  `LLMLEMBBHAE`) against the 7.2 client before the dungeon pool's rule reads them; locate the
  monster think time in the 7.2 client and make it the default over `gcg.ai_think_ms`. The client
  has neither (Data, Progress 11-24-2026): the candidates are settled from the data, the think
  time is server data.
- [x] `multi.proto`: mp and match messages (none carries a `GamePayload`, so no golden test).
- [x] `multi.proto`: gcg messages; golden tests for the ones carrying `GamePayload`.
- [x] `mp.rs`: directory tests with `todo!()`, implement, then the service loop with node status.
- [x] `matching/unit.rs` and `pool.rs`: host and guest, expiry, team and card game tests first;
  port `DungeonMatchPool::computeBestMatchTeam`'s comparator with golden cases; implement.
- [x] `matching/service.rs`: actor, pushes, member reports, syncs, node status removal.
- [x] `matching/service.rs`: the duel creation for formed card game teams.
- [x] Load `MpPlayMatchExcelConfigData` and the general counts in multi and open the mp play and
  general pools.
- [x] Open the card game pool with the duel creation.
- [x] Load the dungeon sub type and `MatchNewRuleExcelConfigData` in multi once its fields are
  confirmed on the 7.2 client.
- [x] `gcg/wire.rs` against 076's first stage types, with golden tests.
- [x] `gcg/wire.rs`: rerun the golden tests written with the code against `todo!()` stubs and
  watch each fail.
- [x] `gcg/room.rs` with 076's test catalog: lifecycle tests and implementation.
- [x] `gcg/room.rs`: rerun the lifecycle tests written with the code against `todo!()` stubs and
  watch each fail.
- [x] `gcg/snapshot.rs`: replay and golden tests against 076's test catalog, and implementation.
- [x] `gcg/snapshot.rs`: rerun the replay and golden tests written with the code against
  `todo!()` stubs and watch each fail.
- [x] `gcg/service.rs`: shard actors, duel id allocation per partition, coalesced snapshot writes,
  restore at start, settle appends in a `JoinSet`, linger and drop; service tests in its
  `mod tests` on the in-process bus, the fake dbgate and node in `gcg/testing.rs`.
- [x] Add the co-op list and dungeon match in-game items to `src/open-shen-multi/INDEX.md`.
- [x] Add the card game in-game items to `src/open-shen-multi/INDEX.md`.
- [x] Full gate from `rust.md`.
- [x] `mp.rs` and `status.rs`: the per-uid status version and removal tombstones (open question
  1), tests against `todo!()` stubs seen failing first; 033 stamps the game's side.

## Open questions

1. ~~An `UpdateMpStatusNotify` published just before a removal can reach the directory after it,
   relisting a logged-out player until the 180 s expiry. Removals come from two sources on other
   subjects: `RemoveMpStatusNotify` and node's offline `player.status`. Moving the removal onto
   the update subject closes only the first; a per-uid version or login epoch on `MpListingBin`,
   checked against a short-lived tombstone that `directory.remove` writes, covers both but needs
   a counter that survives a move between games.~~ Answered (human, 11-23-2026): "Per-uid
   version". Each game stamps its updates and removes with a per-uid sequence number and the
   directory drops any update older than the last one seen for that uid, also after the logout.
   The counter survives a move between games by leading with node's login epoch; see the
   co-op directory design.
2. ~~What do the client's `GCGOperationDiscoverRefresh` and `GCGOperationChangeCharacterIndex`
   (`new_character_index_list`) do, and in which phases are they allowed? Official 3.4 has
   neither operation, and neither 076 nor this plan defines them, so the wire refuses both as
   unsupported (GCG-30).~~ Answered (human, 11-26-2026): "Recover from the 7.2 client and build".
   See "Discover refresh and character order (7.2)" under the card game hosting design; the
   operations stay refused until the client recovery listed there lands. The recovery
   (11-29-2026) places both in Automatic Artistry, so they wait on that mode (GCG-65).
3. ~~Build PvE intentions anyway? Official 3.4's `PVEIntentionMgr` runs only for a
   `GCGMonsterController`, which its controller factory never creates (it makes player and AI
   controllers only), and it needs the deck's adventure rule and the adventure rule table, which
   the 7.2 client does not carry (GCG-68).~~ Answered (human, 11-26-2026): build them from server
   data and the 7.2 client. The AI seat of a game with `Server/Gcg/PveIntention.json` rows carries
   them into the engine (076 "PvE intentions"); `079#gcg-pve-intentions`.

## Progress

- [11-19-2026] (20:42:42) Built on `feat/multi-match-mp`, everything but the card game: the mp
  and match messages in `multi.proto` with `catalogue::multi::{MP_STATUS_*, MATCH_UNIT_*}` and
  `game::MATCH_RESULT`, `Retcode::{PLAYER_NOT_ONLINE, MP_MATCH_FULL, MP_MATCH_PLAY_NOT_OPEN,
  MATCH_NOT_IN_MATCH}`, `[multi.match]` (`MatchConfig`), `mp.rs` (directory and actor),
  `matching/` (`unit.rs`, `pool.rs` with the host and guest and team pools, `bin.rs`,
  `service.rs`, `mod.rs`) and `status.rs`, wired into `run` on partition 0. Agent picks are
  under the co-op directory and the matching design; the ones that change it: the sixth confirm
  timeout fails a guest (official `> 4`), the candidate sample is 20 hosts, slots carry the
  guest's level, `Identity::Guest` names its host, and the service serves dungeons only (cap 4,
  no new player rule) until multi loads the match tables. The pure tests and the service tests
  were seen failing on `todo!()` first (the service tests against a stubbed actor); the config
  test was written with its section. Not built: the gcg lines (wire, room, snapshot, service,
  the duel creation for a formed card game team), which need 076's `Duel`, `DuelSetup`,
  `Operation` and `CardCatalog`, none built; the match table loading (above); the game side:
  071's intents (`StartMatch`, `CancelMatch`, `ConfirmMatch`, `ReportMatchMember`,
  `SyncMatchUnit`) and 074's are not built, so no `ServerCalls` executor or `match.result`
  subscription exists, and the game's mp status publish is 033's open task (its triggers sit in
  login, co-op and profile code). `MatchNewRuleExcelConfigData`'s candidates stay unconfirmed
  (marked agent under Data) and the monster think time is not located: the 7.2 rule rows carry
  one list, `PAIFIHPOAHB` (1 to 10), not a think time. Three in-game checks added, unrun.
- [11-19-2026] (21:07:51) Review fixes: the mp update and remove topics and `match.unit.member`
  are served in delivery order (`serve_topic_in_order`, test seen failing against the spawning
  `serve_topic`); `AddMatchUnitReq` with a zero or repeated uid is a bad request; a pool with no
  units, teams or wait samples is dropped after each pass; node's `player.status` is a fanout
  subscription; the `rematch_limit` doc and the in-game items name what they wait on. Open: the
  update and remove order across their two subjects (Open questions 1).
- [11-19-2026] (22:30:00) Second match review fixes: the `rematch_limit` doc names the timeout
  that fails, and Open question 1 names both removal sources (the first fix report's "removal
  rides the update subject" was a recommendation, not built).
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#gcg-ai-trees-and-timing`.
- [11-20-2026] (01:03:16) 036's answer batch made multi load `Area::Item` from `[resources]`; the match
  tables named by the human answer (dungeon sub types, `MatchNewRuleExcelConfigData`,
  `MpPlayMatchExcelConfigData`, the general counts) are still not loaded: no 017 table reads
  them and the new rule fields are unconfirmed (Tests above), so the pools keep the dungeon-only
  rules.
- [11-20-2026] (01:52:14) Fix review of 036's answer batch: multi loads `Area::Dungeon` too, and a
  `DUNGEON_CHESS` dungeon's pool takes 2 players (`DungeonPlayers`, official `initMaxPlayers`),
  asserted against the 7.2 pack; the sub type and the other match tables stay unloaded. New tests
  were seen failing first.
- [11-20-2026] (12:27:38) From 033 (`feat/game-coop-player-search`): the game publishes the mp
  status now (`multi/mp.rs` in the game), and `MpListingBin` gained `head_picture_id` (13), the
  card's `ProfilePicture.picture_id`, which `MpListing` keeps; the directory's in-game check no
  longer waits on the publish.
- [11-20-2026] (12:57:10) From 033 review (`feat/game-coop-player-search`): `joinable` no longer
  drops a host whose own blacklist holds the viewer. Official `onGetPlayerMpStatusListRsp`
  filters only the viewer and the viewer's blacklist; the card's `blacklist_uid_list` lets the
  client refuse. The game now sends each world's updates and removes in the order it issued
  them, but multi serves the two topics apart, so the order holds per topic only and an update
  can still overtake a removal (Open questions 1). It removes a listing once a non-transfer leave
  goes ahead (an aborted, re-entered leave sends nothing).
- [11-20-2026] (18:06:07) On `feat/multi-coop-listing-match-tables`: `MatchExcelConfigData`
  (`MatchRow`, the scrambled counts named by value, agent) and `MpPlayMatchExcelConfigData`
  (`MpPlayMatchRow`) load with `Area::Dungeon` (`DungeonTables::{matches, mp_play_matches}`);
  `DungeonPlayers` is now `MatchSizes`, which sizes the mp play and general pools, and both open;
  an id without a row and every card game unit still answer `MP_MATCH_PLAY_NOT_OPEN`. From 033:
  `joinable` drops only the viewer and its blacklist, since the game lists no guest, refusing
  player or full world any more. The new tests were seen failing first. One in-game check added
  for the general match, unrun (waits on 071).
- [11-20-2026] (19:20:16) Review fixes on `feat/multi-coop-listing-match-tables`: a general team
  confirms once its row's min player count is gathered, as official `updateMatchTeam`
  (`PoolRules::min_players`); an mp play id without a row matches at 4 and a general row's
  `confirmTime` is taken as it stands, both as official; `MatchRow` reads the 3.4 count names
  with the 7.2 keys as aliases, and AstaPS-Resource's opposite naming is recorded in Data and
  018. A guest's uid answers `PLAYER_NOT_ONLINE` from `mp.status.get` (text corrected). The new
  tests were seen failing first.
- [11-20-2026] (19:42:52) Second review fixes on `feat/multi-coop-listing-match-tables`: the mp
  play and team pool text now matches the code (4 without a row, general teams from the row's min
  to its max, `confirmTime` as it stands, a missing dungeon row keeping `MatchUnitBase`'s 4), and
  `src/open-shen-multi/INDEX.md` carries a general match 103801 check for a min below the max.
- [11-21-2026] (06:51:43) 076's review fixes change this plan's contract: `PhaseTimers` is the
  official `turn_ms` plus the start, roll and round bonus pools (the config keys above), the
  init timeout is `RuleConfig::init_timeout_ms`, and a table deck seat is `SeatKind::Fixed`.
- [11-21-2026] (07:57:04) Card game hosting built on `feat/feature-gcg`: the gcg messages in
  `multi.proto` and `GcgSettle` in `offline_op.proto` (golden tests), `catalogue::multi::GCG_DUEL_*`
  and `game::PUSH_GCG`, `[multi.gcg]` (`GcgConfig`), `gcg/` (`wire.rs`, `room.rs`, `create.rs`,
  `snapshot.rs`, `service.rs`, `mod.rs`) with `RoomBin` in `store.proto`, and the card game pool
  opened with a formed team's `Match` duel. 076 gained `Duel::end` and a public
  `default_operation`. Agent picks:
  - The 7.2 client has no command id for `GCGOperationRsp`, `GCGBackToDuelRsp` or
    `GCGInitFinishRsp`, so `GcgPushNotify` carries `GcgOperationAnswer { op_seq, retcode }` after
    its packets, `GcgBackToDuelRsp` is a retcode only, and `GcgAskDuelRsp.duel` is a
    `GCGAskDuelRsp` payload. 074 builds the responses once the ids are mapped.
  - `GCG_DUEL_NOT_FOUND` is not a client retcode: a missing room or a stale verify code answers
    `GCG_BACK_DUEL_NO_GAME` (12130). Refused operations answer the official `GCG_*` retcodes by
    `OpError`; a create answers `GCG_GAME_ID_INVALID` for an unknown game, rule or table deck,
    `GCG_CUR_DECK_INVALID` for a player deck the engine refuses, `GCG_ALREADY_IN_DUEL` for a
    seated uid (checked within the process).
  - `GcgPlayerData.game` names each player's game (0: the request's sender), `CreateGcgDuelReq`
    game 0 is `CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID` and `ai_deck` replaces the enemy deck for a
    lone player, whose `ai_match_id` (a match AI fallback's match) plays the match row's
    `aiGameId` instead of `game_id` when the row has one (official `getAIGameIdByMatchId`),
    and `ai_seat` (a pick draft's AI picks, 074 "Pick duels") replaces both as a fixed deck,
    whose characters start `ai_hp_bonus` (074's PvE skill affixes) above their cards' HP;
    `GcgMatchDeck.deck` is an encoded `GcgPlayerData`, and its `game_id` (074's festival game,
    else 0) is the formed team's `CreateGcgDuelReq.game_id`; `MatchTeamFormed.duel`
    is the create reply. A unit whose `GcgMatchDeck.pick` is set (a pick game) asks the create
    for its team's draft instead (`pick_match_id`, the match id): one player gets `GcgPickStart`
    (match id, game, the pick groups the engine runs, `playable_pick_groups`) and no room; two
    players draft here (`draft.rs`, `DraftRoom` over resources' `PickDraft`, 074 "Pick duels"):
    the create keeps the duel id it allocated as the draft id, claims both seats in
    `Shared.seated` (a seat already in a draft or a duel refuses it with `GCG_ALREADY_IN_DUEL`,
    agent), sends nothing yet and answers each seat `GcgPickStart` with that `draft_id`, whose
    game links the seat and then asks for the detail; each seat's select, confirm, detail and
    give up arrive on `gcg.pick.call` (`GcgPickCallReq`, routed by the draft id as a duel's),
    the round updates, the other seat's select notify and the finish go out as `GcgPushNotify`
    packets, and a round's expiry is checked on the shard tick. At the finish the duel of both
    seats' picks (fixed decks, `MATCH`, the draft's game) is built under the same id and pushed
    to both games as `GcgPushNotify.duel` with `pick_ended`; a duel that cannot start pushes
    both seats the force stop and `pick_ended` alone (logged at warn, agent); a give up pushes
    `pick_ended` alone and frees the id. `Shard::offline` drops a draft once both seats are
    offline (agent, 074 open question 6). Drafts are runtime only: a restart drops them, and a
    call for an unknown draft answers `GCG_PICK_BACK_NO_GAME` (agent). Any game row becomes the
    setup's `DuelMode` (`duel_mode`): its Heated Battle Mode's cards (Omnipotent Guide's 510101,
    Practice's 510201 and 510202 on every character, Reinforcements' 510301, Sprinting Stratagems'
    510401, none for Tactical Formation) and its `isIgnoreDicePhase` as no reroll; a mode with no
    rules answers `GCG_GAME_ID_INVALID` (074 "Heated Battle Mode").
  - The AI seat is a stand-in until 076's stage 4: after `gcg.ai_think_ms` it plays the engine's
    timeout default for its wait (keep the hand, first living character, keep the dice, pass).
  - A give-up, a disconnect and the init timeout end the duel through `Duel::end`, which is not
    in the operation log; a crash after it but before the settle replays a running duel whose
    players are then away. A finished room writes no further snapshot.
  - Packs to a seat that is away are not pushed, but its `server_seq` still advances, so a
    reconnecting client's `ask` carries the current sequence. One `GCGMessagePackNotify` per
    action call and viewer. `allow_controller_map` holds the allowed controllers with value 1.
  - `GCGMsgSkillResult.effect_element` is the `GCGElement` value read as the dice side order
    (the 3.4 enum lists them in that order), physical and piercing 0; an in-game check confirms
    it. `GCGCard.skill_id_list` is filled only in the ask snapshot.
  - Rooms tick every 100 ms; the uid seated check, the id counter and the live id set are per
    process and per partition.
  The tests were written after their code in this sitting, none seen failing against a stub
  first. Not built: `gcg.duel.preview` (076 stage 5),
  the game executors (074), and the GCG match pool's `MatchNewRuleExcelConfigData` rules.
- [11-21-2026] (09:19:05) Review fixes on `feat/feature-gcg`: a settled room's snapshot is
  deleted once its settles are queued (a write in flight deletes on landing), so a restart no
  longer replays it into a second settle; each settle's request id is its duel id and verify code;
  a failed snapshot write retries after a backoff (1 s doubling to 60 s) and a version conflict
  stops the room's writes; a write follows a `server_seq` change too; an init or operation from a
  seat away since a restore marks it `Ready` (`GcgInitFinishNotify.game` and
  `GcgOperateNotify.game` re-bind it, 0 keeps the seat's game); the seated check and seating share
  one lock and a refused room frees its seats. The service tests named under Tests now exist in
  `gcg/tests.rs` (a fake dbgate and node, time paused), with
  `operation_with_a_wrong_verify_code_is_ignored`, a restart test for a settled duel, the write
  backoff and the stale stop; they were seen failing against the code before these fixes, except
  the ordering, coalescing, restore and verify code tests, which held there too. The room, wire
  and snapshot tests of the first build were written with their code, so those tasks are split.
- [11-21-2026] (10:21:39) Second review fixes on `feat/feature-gcg`: a settled room's snapshot
  is deleted only once every seat's settle append answered queued; a failed append keeps the
  snapshot and the duel id for the next start
  (`a_settle_that_is_not_queued_keeps_the_snapshot_for_the_next_start`, seen failing first). The
  service tests moved from `gcg/tests.rs` into `service.rs`, their harness into `gcg/testing.rs`.
- [11-21-2026] (13:07:53) Correction to the 07:57:04 entry, which stays as written: the 7.2 ids of
  `GCGOperationRsp` (27313), `GCGBackToDuelRsp` (25883) and `GCGInitFinishRsp` (6879) are now
  mapped (009). 074 answers `GCGInitFinishReq` itself, and a back with no duel or declined; it
  still sends no `GCGOperationRsp` and no `GCGBackToDuelRsp` after a forwarded back.
- [11-21-2026] (13:30:42) Correction to the 13:07:53 entry: 074 no longer answers a declined back
  itself; 7.2's `is_back` number is unmapped (009), so every back with a duel is forwarded, and
  on 7.2 `GCGBackToDuelRsp` and `GCGInitFinishRsp` carry no retcode.
- [11-21-2026] (14:58:12) Pending settles persisted (human ruling 2026-11-21): a finished room's
  snapshot is rewritten as `RoomBin { duel_id, pending_settles }` when its settles start, each
  seat dropped from it once its append answered queued, and a start appends exactly the stored
  settles without replaying (`snapshot::Restored::Settles`, checked before the fingerprint). A
  replay that fails or runs under other rules stores its disconnect settles the same way. A
  roomless snapshot (restored settles, or a room past its linger) retries its write from the
  shard tick. `pending_settles_survive_a_snapshot_round_trip`,
  `a_snapshot_with_pending_settles_restores_them_instead_of_replaying`,
  `settle_bin_encoding_matches_the_golden_bytes` and
  `a_seat_whose_settle_is_not_queued_gets_its_own_result_after_a_restart` were seen failing
  against `todo!()` stubs first. Left as before: the appends do not wait for the pending write,
  so a multi crash before it lands still restores the pre-finish room.
- [11-21-2026] (15:04:05) Review fixes on `fix/gcg-persist-pending-settles`, correcting the
  14:58:12 entry, which stays as written: a room's settle appends now start only once the write of
  its pending settles landed (at once if the room's writes stopped), so a crash before it lands
  queues no seat; the snapshot keeps the unqueued settles once the room's appends have finished,
  not per seat; a stored settle that does not decode is dropped alone instead of failing the
  restore. `a_settle_is_appended_only_once_its_pending_write_landed` and
  `an_undecodable_pending_settle_drops_only_itself` were seen failing first;
  `a_settle_that_is_not_queued_keeps_the_snapshot_for_the_next_start` now also fails three writes
  and checks both stored results.
- [11-21-2026] (15:16:23) Second review fixes on `fix/gcg-persist-pending-settles`: a room's
  settle appends also go out once its pending write failed `SETTLE_TRIES` times in a row, so a
  dbgate refusing every save no longer holds the settles and the duel id forever.
  `a_settle_is_appended_once_its_pending_write_failed_every_try` was seen failing first;
  `a_halted_room_appends_its_settles_at_once` covers the stopped-writes case and fails without
  it.
- [11-22-2026] (19:38:22) On `docs/m8-plan-tidy`, docs only: the report to the lead is ticked.
  011's catalogue carries all 18 `R.multi.{part}` subjects of this plan, and 018 lists the
  `GCGRuleExcelConfigData` think time (not found by value) and the
  `MatchNewRuleExcelConfigData` candidates to confirm; their recovery stays on the next box.
- [11-23-2026] (02:48:00) On `fix/multi-mp-listing-version`, human answer to open question 1
  ("Per-uid version", 11-23-2026): `UpdateMpStatusNotify` and `RemoveMpStatusNotify` carry
  `MpStatusVersion { login_epoch, sequence }` (transport, lock file blessed). `MpDirectory` keeps
  each listing's `ListingVersion` and a tombstone per removal for the 180 s TTL, drops an update
  older than either and a removal older than the listing; node's offline (`status.rs` now passes
  `Offline { uid, login_epoch }` to every sink) removes at `(login_epoch, u64::MAX)`. Agent picks:
  the epoch leads the version (a transfer is a new login at a higher epoch), the tombstone lives for
  the listing TTL, a missing version reads as `(0, 0)` and an equal version is not older. The six
  new tests were seen failing against `todo!()` first. One in-game check added on
  `src/open-shen-multi/INDEX.md`, not run.
- [11-23-2026] (03:20:00) Fix review on `fix/multi-mp-listing-version`: a status without a version
  is no longer read as `(0, 0)`. `MpListing.version` and `remove`'s version are `Option`; an
  unversioned update is applied and an unversioned remove unlists whatever the listing's version,
  without a tombstone, as before the version. Tests
  `an_unversioned_update_from_an_older_game_is_accepted` and
  `an_unversioned_remove_unlists_whatever_the_listing_version` seen failing first.
- [11-23-2026] (03:55:00) Fix review: node's `Offline.login_epoch` is not applied to the match
  pools or the card game seats, since neither a match unit nor a duel seat stores the login that
  made it; a late offline for an older login can still drop a newer login's unit or seat. Doing
  it needs the epoch on `SyncMatchUnitReq` and the duel requests, so it is left as is.
- [11-23-2026] (06:53:26) Test-first rerun on `chore/gcg-test-first-reruns`: with every fn above
  each file's tests stubbed to `todo!()`, all 7 `gcg/wire.rs` and 13 `gcg/room.rs` tests failed,
  and 7 of 8 `gcg/snapshot.rs` tests. The one that passed pins `RoomBin`'s encoding and calls no
  `snapshot.rs` fn, so it moved to `proto.rs` next to the other save message goldens.
- [11-24-2026] (12:00:00) On `feat/m8-recovery-r4`, client recovery batch R4:
  - `MatchNewRuleExcelConfigData`: the 7.2 client's metadata has no field named by any of the
    table's keys, so no client code reads it. The reading under Data stands on the values and
    on AstaPS-Resource's column order. Built: 017's `MatchNewRuleRow` (the 3.4 names, the 7.2
    keys as aliases) in `DungeonTables::match_new_rules`, and multi's `MatchSizes::new_player`,
    official `rewriteMatchNewRuleConfig`: a dungeon whose sub type is not `DUNGEON_SUB_NONE`, whose
    sub type row is enabled and whose `limitLevel` reaches the row's `minLevel` gets the rule;
    `MatchService` hands it to that dungeon's pool, whose comparator already ran it. The 7.2 boss
    domains (limit level 50 and up) match by it at adventure rank 55 and a 5 s wait. Tests
    `an_enabled_sub_type_rule_applies_from_its_min_level_as_official` and
    `a_disabled_missing_or_none_sub_type_rule_leaves_the_dungeon_on_world_level` seen failing on
    a `todo!()` stub first; the row parse test was written with the row; the real-pack test
    checks a boss domain's rule.
  - Think time: the 7.2 rule class (`GCGRuleExcelConfigData`'s client class) has two lists and
    seventeen scalars, matched by value and by the client's own getters (it reads `id`,
    `roundTime`, `clientProgressBarBufferTime`, `clientShowCountDownTimes`, the tail scale
    factor, both 25 s columns, the 10 on `HGNEJIPHMPA` and the 500 on rule 3's `BOOJFFMELBG`); none
    is a think time. Recorded on
    `079#gcg-ai-trees-and-timing`; `gcg.ai_think_ms` stays.
  - In-game check on `src/open-shen-multi/INDEX.md` (`src/limits.rs`), not run.
- [11-25-2026] (15:23:12) On `feat/gcg-engine-client-operations`: `GCGOperationVehicle` is the
  engine's attack, and a seat past its init gets the official history on its snapshot (step 4,
  the wire paragraph). Tests `operations_map_onto_the_engines_and_a_technique_is_an_attack` and
  `an_ask_after_a_reconnect_carries_every_pack_and_the_cards_shown_at_the_start`, seen failing
  first; `the_ask_that_starts_the_duel_carries_no_history` passed before the change and pins the
  loading seat's rule against filling history for every ask. In-game checks on GCG-30
  and GCG-68 in the catalogue, not run; GCG-26's go-back check is unticked, since the snapshot
  it loads now carries the history.
- [11-25-2026] (21:14:30) On `feat/proto-v72-preview-and-session-recoveries`: `skill_preview_notify` fills `skill_target_preview_list` with each
  skill preview at target 0 (076's GCG-68 entry). Test seen failing first.
- [11-25-2026] (21:31:13) Card scripts on `feat/gcg-engine-random-pool-cards` (GCG-80, 076): 80
  of the 88 random-pool cards behind Mamere's pool are scripted; no further weekly guest becomes
  playable, so rooms keep refusing 246, 248, 256, 260, 261, 264, 268, 269, 296 and the later
  ones not yet scripted. `RULES_REVISION` is 17, so rooms of an older revision settle on start.
- [11-25-2026] (22:27:25) Card scripts on `feat/gcg-engine-last-pool-cards` (GCG-80, 076): the
  last 8 random-pool cards are scripted, so rooms now start weekly guests 246, 248, 264 and 269;
  256, 260, 261, 268, 296 and the later ones not yet scripted stay refused. `RULES_REVISION` is
  18, so rooms of an older revision settle on start.
- [11-25-2026] (23:24:12) Card scripts on `feat/gcg-engine-talent-cards` (GCG-80, 076): the
  eight talents of scripted characters are scripted, so decks a player builds with them duel, as
  do Candace's character invitation games 120701 to 120704; no weekly guest deck holds one, so
  no further weekly guest becomes playable. `RULES_REVISION` stays 18; the catalog fingerprint
  changes with the new scripts, so rooms stored before them settle.
- [11-26-2026] (00:19:10) Card scripts on `feat/gcg-engine-guest-characters` (GCG-80, 076):
  Wriothesley, Chevreuse, Navia, Clorinde, Zhongli and their talents are scripted, so rooms now
  start weekly guests 256, 260 and 261 and the character invitation games of Wriothesley,
  Chevreuse, Zhongli and Navia; 268 waits on Furina, and 296 and the later guests stay refused.
  `RULES_REVISION` is 19, so rooms of an older revision settle on start.
- [11-26-2026] (01:27:39) Card scripts on `feat/gcg-engine-character-change-and-natlan` (GCG-80,
  076): Furina and her talent are scripted, her Arkhe switch sent as `GCGMsgCardHenshin` (wire
  paragraph above), so rooms now start weekly guest 268 and Clorinde's character invitation games;
  296 and the later guests stay refused. `RULES_REVISION` stays 19; the catalog fingerprint
  changes with the new scripts, so rooms stored before them settle.
- [11-26-2026] (02:54:17) Card scripts on `feat/gcg-engine-nightsoul-characters` (GCG-80, 076):
  Xilonen, Citlali, Kachina and their talents are scripted, so rooms now start weekly guests 271,
  274 and 277 and the character invitation games of Kachina, Xilonen and Citlali; 296 and the
  other later guests stay refused. `RULES_REVISION` stays 19; the catalog fingerprint changes with
  the new scripts, so rooms stored before them settle.
- [11-26-2026] (04:53:00) L15-3 fix on `fix/gcg-engine-draw-action-packs` (GCG-29, 076): a live
  `GCGMsgNewCard` or `GCGMsgCardUpdate` now lists the card's skills as the ask snapshot does
  (official `GCGCardDetailInfo::toClient` fills `skill_id_list` on every shown card), so a
  Technique on an attached card shows its button without a relog; `pack_notify` and
  `message_pack` take the catalog for it.
- [11-26-2026] (06:13:21) Fix on `fix/multi-gcg-card-tags-and-skill-limits` (GCG-96 to GCG-98,
  076): every shown `GCGCard` (new, updated, henshin, the ask snapshot and its history cards)
  lists its tags in client `GCGTagType` values, ascending and once each, as official
  `GCGCardDetailInfo::toClient` (`card_with_skills` is now `shown_card`); `GCGMsgCharDie` carries
  the controller and `GCGMsgSelectOnStageByEffect` the switching skill. `skill_limits_list` stays
  empty: 7.2's `GCGLimitsInfo` has no mapped field (009, PRO-143), so entries would read as zero
  uses left.
- [11-26-2026] (06:51:03) Fix on `fix/gcg-engine-damage-revise-order` (GCG-100, GCG-101, 076):
  `GCGMsgSkillResult.detail_list` names the skills that changed the hit (the reaction skill on
  card 0), as official `doDamage` fills `skill_detail_vec`. The engine's damage order now follows
  official, so `RULES_REVISION` is 20 and rooms of an older revision settle on start.
- [11-26-2026] (18:55:13) Fix on `fix/game-general-match-confirm-notify` (PRO-261, 071): a domain
  match sends no `PlayerGeneralMatchConfirmNotify` in official 3.4 (only the general and card game
  pools' `confirmGuestUnit` do); a team `Dismissed` with `Refused` now reaches each member as a
  confirm notify with `is_agree: false` before the dismiss, which reads `PLAYER_CANCEL`.
- [11-26-2026] (18:40:45) On `feat/feature-gcg-arena-pve-pick-design`: open questions 2 and 3
  answered (human). PvE intentions built (GCG-68): `plan` fills the AI seat from
  `GcgTables::pve_intentions`, `wire.rs` maps the info, the `RM` change and the snapshot's
  `intention_list`; tests watched failing first. Discover refresh and character order designed
  from the 7.2 client (four `GCGMessage` cases 3.4 lacks); still refused until the client recovery
  listed under "Discover refresh and character order (7.2)" lands (GCG-30).
- [11-26-2026] (20:04:19) Fix on `fix/feature-match-cancel-during-confirm` (071): the match
  timeout and sync check skip a confirming team's members, as official `updateMatchTeam` checks
  them only while `isInMatch`; the confirm deadline ends such a team. Test seen failing first.
- [11-26-2026] (21:02:26) Client recovery pass for GCG-30 on
  `fix/proto-v72-ida-queue-gcg-and-fields`: op 13's sender (the discover page's refresh button,
  empty body), op 3's sender (a move left or right; the body is the character zone's card guids
  in their new order) and its controller permission gate, and the one switch that turns
  `GCGMessage` cases 248, 1137, 1539 and 230 into client actions; recorded under "Discover refresh
  and character order (7.2)". Still open: the refresh button's condition, the `Discover` detail's
  five extra fields, what grants a refresh count and which phases allow op 3, so both operations
  stay refused.
- [11-27-2026] (00:00:22) In-game fail L19-7 on `fix/multi-match-join-waiting-host` (MP-37): a
  world level 5 player matching a domain after a world level 8 host opened its own unit, and
  joined the reverse way. That is official 3.4: `selectSuitableMatchTeam` drops a team whose host
  world level is above the newcomer's, a single that fits no host creates its own team, and a
  hosting unit is never offered to another. No behaviour change; the test
  `a_lower_world_level_single_hosts_apart_but_a_higher_one_joins_the_waiting_host` pins both
  orders (seen failing with the world level check removed).
- [11-28-2026] (09:12:59) Coverage sweep of the 10 open items against main
  (`docs/plan-sweep-031-025-038-067-060-071-037`). No GAP, so no code changed.
  - STALE, the 10 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under MP-5, MP-37, MP-42, FEA-212 and GCG-31 to GCG-89, where their state lives (the NPC
    duel ones are ticked there, the rest open; none was run in this task). The list now names the
    catalogue features.
- [11-28-2026] (15:58:49) Client recovery for GCG-30 and PRO-143 on
  `feat/gcg-engine-pick-and-pve-recovery`: the `Discover` detail's five extra fields placed
  (kind 5, effect 10, `is_can_refresh` 2, an unnamed bool 6, `extra_info` 1), recorded under
  "Discover refresh and character order (7.2)"; v72 maps `is_can_refresh`, so a detail that sets
  it reaches the client. `GCGMsgSkillResult`'s `before_hp` (5), `last_hp` (10) and `flag` (9) and
  `GCGLimitsInfo` (`limit_type` 4, `limit_value` 13) are mapped in v72, so the hp multi already
  fills now reaches the client; multi never sets `flag`, so it stays 0. `skill_limits_list`
  stays empty: the engine tracks no skill limits (076 stage 5). Refresh and op 3 stay refused.
- [11-28-2026] (16:34:25) Review fixes on `feat/gcg-engine-pick-and-pve-recovery`: the entry
  above no longer claims `flag` reaches the client; "what shows the refresh button" and "what
  Discover bool 6 means" are back in the GCG-30 blocker and "Still to recover" (naming 2
  `is_can_refresh` does not locate the button's reader); the name-based proof for
  `is_can_refresh` is added under "Discover refresh and character order (7.2)".
- [11-29-2026] `feat/feature-gcg-pick-draft` (074 "Pick duels"): `CreateGcgDuelReq.ai_seat` seats
  a pick draft's AI picks as the fixed AI deck; `GcgMatchDeck.pick` and
  `CreateGcgDuelReq.pick_match_id` make a formed pick team's create answer `GcgPickStart` (the
  pick groups the engine runs) instead of a room; `duel_mode` plays `PICK` and `RUSH_PICK`.
  Tests seen failing first. In-game: 074's GCG-104, GCG-110 and GCG-111 checks, not run.
- [11-29-2026] (15:48:04) GCG-30 client recovery on `feat/gcg-engine-discover-refresh`, under
  "Discover refresh and character order (7.2)": the refresh button shows from `is_can_refresh`
  (2) alone, 6 only holds back the phase-entry turn tips, the readers of cases 248, 1137 and
  1539 and their message fields are located, and op 3 is sent only by the Automatic Artistry
  lineup buttons. Both operations belong to that mode (GCG-65's prerequisite), so neither is
  built and the wire keeps refusing them; nothing in the engine or multi changed.
- [11-29-2026] L30-5 on `fix/multi-match-begin-time`: the Heated Battle Mode 'Matching...'
  counter showed the wall clock's minutes and seconds. The server's 29576 was right (begin time
  in Unix seconds, the 30 minute estimate); v72 carried neither field, so the 7.2 client read a
  begin time of 0. Three 7.2 matching timers and the card game page's own timer (0x151FFEEF0
  calling 0x153F2BC10) read the one stored `match_begin_time` as Unix seconds (a fourth only
  stores a float from it), so the v72 mapping (009, 11-29 L30-5 entry) is the whole fix and
  multi's matching is unchanged. In-game: GCG-106's match check, not run.
- [11-29-2026] `feat/feature-gcg-pick-replies` (074 "Pick duels", GCG-112): a lone player's
  create names its match (`CreateGcgDuelReq.ai_match_id`, from `MatchService::duel_request`),
  and the create plays the match row's `aiGameId` when it has one, as official
  `onServerGCGCreateMatchAIGameNotify` does, else the request's game. No 7.2 match row carries
  `aiGameId` (079 "GCG Heated Battle Mode rules"). Tests seen failing first. In-game: none new.
- [11-29-2026] L33-2 on `fix/multi-gcg-ai-think-time` (GCG-67 rule 2 timing): no think was
  doubled. Each slow "first action" was two NPC moves, an elemental tuning (a `REBOOT` pack, its
  first-action think) then the attack (a later-action think), and the 8 s pass after an attack
  spanned the player's own forced character choice, 2 s before the pass. What was off: the think
  was drawn on the first room pass after the wait opened, so every wait ran up to 0.2 s past
  its range (4.2 s, 5.2 s). `Room::arm_ai` now draws it when the operation, the AI's own move or
  the start opens the wait. Tests seen failing first. In-game: GCG-67's timing check, not run.
- [11-29-2026] (21:55:00) L33-1 on `fix/multi-gcg-match-accept`: a back to a duel that has not
  started yet leaves the seat `Loading`, as its client loads the table again. Both 7.2 clients
  went back to an unstarted match duel; `back` marked both seats `Ready`, so the first ask
  started the duel and also pushed the start packs to the asker after its own snapshot already
  held them, and its client stopped on the VS screen with "Network error". A back to a running
  duel still marks the seat `Ready`. Test
  `a_back_before_the_start_leaves_the_seat_loading_so_the_first_ask_pushes_nothing`, seen failing
  first. The cause of the bounce itself is 071's (same date). In-game: GCG-45 and a new GCG-26
  check, not run.
- [11-29-2026] (22:13:28) `feat/gcg-engine-sprinting-stratagems` (074 "Pick duels", GCG-104,
  GCG-110): a formed pick team of two drafts in multi (`gcg/draft.rs`, beside the duel rooms
  under the duel id its duel later takes) instead of answering `FEATURE_CLOSED`, with
  `gcg.pick.call` (`GcgPickCallReq`, `GcgPickCallRsp`), `GcgPickStart.draft_id` and
  `GcgPushNotify.pick_ended` and `duel`; the pick state machine moved to resources'
  `gcg_pick` so multi and feature-gcg share it. Sprinting Stratagems' 510401 now runs, so
  `duel_mode`'s game 25 starts. Tests seen failing first. In-game: GCG-104, GCG-110 and GCG-111
  two-client checks, not run.
- [11-29-2026] (22:25:21) rv854 fixes on `fix/multi-gcg-match-accept`: the ask that starts a duel
  no longer pushes the start to the asker, whose snapshot holds it, so a seat that turned `Ready`
  before any ask (an init finish, or a rejoin through an operation) cannot get the duplicate
  pack either; design step 4 now states this and the back rule. Test
  `an_ask_that_starts_the_duel_pushes_nothing_to_a_ready_asker`, seen failing first. GCG-26's
  loading screen check is reworded to reach the unstarted room: relog before the VS page shows,
  with no `GCGAskDuelReq` from that uid before the relog in the gate trace. In-game: not run.
- [11-29-2026] (23:43:08) rv857 review fixes on `feat/gcg-engine-sprinting-stratagems` (074 "Pick
  duels", GCG-104): a draft sends nothing at open, each seat's game asks for the detail once
  linked; `open_draft` claims both seats in `Shared.seated`, so a seat in a draft or a duel
  refuses another with `GCG_ALREADY_IN_DUEL`; `Shard::offline` drops a draft once both seats
  are offline; a finished draft whose duel is refused force stops both seats (logged at warn).
  Tests seen failing first; expiry on the tick and the wiki draft's order gained tests.
  In-game: GCG-104's two-client checks, not run.
- [11-30-2026] GCG-30 on `feat/gcg-engine-gaps` (build-first sprint): still not built. Both
  operations wait on Automatic Artistry, which has no design yet, and the three message cases the
  recovery located (248, 1137, 1539) are in neither the base nor the 7.2 protocol, so even a
  mode-gated engine operation could not answer the client. The protocol cases are the first step
  once the mode is designed.
- [11-30-2026] `feat/gcg-modes-tavern` (074 GCG-104, GCG-110, GCG-111): a pick match's lone
  player meets the AI seat after `[multi.match] gcg_pick_ai_ms` (default 120 s, official 3.4's
  longest card game rank AI wait, as the festival rows' own are server data; 0 never), and the
  pool seats the AI for a pick unit without an AI deck, as the AI drafts its own; a two-seat
  draft's decks get the wiki's six random action cards per character from each seat's own
  groups (`gcg_pick::add_random_cards`). Tests seen failing first. In-game: GCG-111's AI check.
- [11-30-2026] `feat/gcg-modes-tavern` (074 GCG-102): `GcgMatchDeck.business_type` names the
  formed team's duel business (0 `MATCH`); the game sends `ARENA` for the arena's match 201.
  Test seen failing first.
- [11-30-2026] `feat/proto-v72-gaps` (GCG-30, mapping only): base `GCGMessage` gains
  `change_character_index`, `discover_refresh_count` and `discover_refresh` (7.2 248, 1137 and
  1539, named by the dump), their count as `refresh_count`; nothing sends them until Automatic
  Artistry (GCG-65) lands.
- [11-30-2026] GCG-103 on `feat/gcg-engine-reactions-pve`: a seat's challenges
  (`GcgPlayerData.challenges`, kept in `SeatBin` 8) show in its `GCGDuel.challenge_list`, and as
  a round begins each round challenge gets `GCGChallengeUpdateNotify` (official
  `GCGChallengeRoundNum`) after that broadcast's packs, on the seat's next server sequence; a
  replayed room starts at its current round, so a restart resends none (074 "In-duel
  challenges"). Tests seen failing first. In-game check under GCG-103, not run.
- [11-30-2026] GCG-30 on `feat/gcg-engine-reactions-pve`: discover refresh is built ("Discover
  refresh and character order (7.2)": op 13 in a discover wait while the side has a refresh,
  `discover_refresh` then `discover_refresh_count`, `is_can_refresh` from the count, a refusal
  as `GCG_OP_NOT_ALLOW`), op 3 is parsed, stored and refused in every phase, and a place swap
  goes out as `change_character_index`. Tests seen failing first. In-game checks under GCG-30,
  not run.
- [11-30-2026] Review fixes on `feat/gcg-engine-reactions-pve`: a room's first round challenge
  update waits for the first round change, as official `onRoundChange`, instead of riding the
  start broadcast (074 "In-duel challenges"). Test seen failing first.
- [12-02-2026] (04:12:11) On `feat/feature-match-general-match-start` (071, FEA-382): general
  teams keep their units' shared params and draw one at the confirm, as official
  `GeneralMatchTeam::addMatchUnit` and `onMatchSucc`; `AddMatchUnitReq.params`,
  `MatchTeamConfirm.param` and `MatchPlayerInfo.hide_and_seek_hider_count` added. Tests seen
  failing on a stub first.
- [12-02-2026] (05:00:00) Review fix on `feat/feature-match-general-match-start` (FEA-382): a
  general pass forms several teams, each unit joining the first it fits or starting its own, as
  official `GeneralMatchPool::processSingleMatchUnit`. Test seen failing first.
- [12-06-2026] (17:18:24) GCG-30 on `feat/gcg-partials`: `duel_snapshot` fills
  `GCGPlayerField.refresh_count` from the side's discover refreshes (`FieldView`'s
  `discover_refreshes`), now that the base schema holds the field. Test
  `the_snapshot_carries_each_side_s_discover_refreshes_as_its_refresh_count` seen failing first.
  In-game check under GCG-30, not run.
