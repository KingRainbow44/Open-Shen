# Human - Game Co-op and Transfer

"Official transfer"

"In the host's world task"

"One task per world"

"Ticket + first-packet fallback, mixed worlds allowed"

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"New `node` binary, registry only"

"World dissolves, guests go home"

- Co-op apply relay: "Through multi I think is the official behavior. If so, do through multi.
  Otherwise, do game-to-game."

---

# Agent - Game Co-op and Transfer

## Scope

Builds `src/open-shen-game/src/coop/`:

- the co-op apply and accept flow between the guest's and the host's game servers;
- the transfer of a player between world tasks, on one server or across servers, as the official
  server does it: save the player, re-point the gate session, load the player into the target
  world (the save and load halves are 031's; this plan decides targets and admission);
- what happens to the guest's own world while away, and the return;
- leaving, kicking, and the dissolve of a world when its host leaves;
- home visits: home world tasks, node home claims, the enter checks, home leave and kick;
- failure and rollback at each step, and what mixed client versions change (nothing here).

Human decisions this plan follows, in the ledger's words: the guest is saved, the gate re-points
the session to the host's game server and the guest's player entities load into the host's world
task, the same mechanism in-process and cross-server, homes the same; dungeons, domains and tower
run in the host's world task, homes get their own world task; each world is one tokio task owning
one ECS `World`; the client version travels in the gate ticket and players on different versions
may share a world; multi emulates the official multiserver and a new node binary is a registry
only; when the host logs out the world dissolves and guests go home, with no host migration.

Left to other plans: save, load and `leave_world` (`031_GAME_LOGIN_SAVE`); the gate's handling of
`SessionTransfer` and its retries (`027_GATE_ROUTING`); node's transfer rules (`028_NODE`); scene
entry, peer ids, the world's single and multi mode notifies, every notify of the
enter and leave sequences (`041_WORLD_SCENE_ENTER`); entity ids (`039_WORLD_SCENE_CORE`); home
scenes and home state (`052_WORLD_HOME`, `075_FEATURE_HOME`); the co-op directory and matching in
multi (`037_MULTI_MATCH_MP`); friend and blacklist facts (`066_FEATURE_SOCIAL`); dungeons with
guests (`050_WORLD_DUNGEON`).

## Depends on

- `031_GAME_LOGIN_SAVE`: `leave_world`, `LeaveReason`, `LoginService`, `PlayerLocator`,
  `OnlineEntry`, `LoginInput.role`, `SaveQueue`, `AggregateKey::Home`, the login driver's call to
  `coop::admit` and to `coop::dissolve`.
- `030_GAME_RUNTIME`: `WorldDirectory::{get, get_or_start}`, `WorldHandle::run`, `WorldKey`,
  `WorldCx`, and 031's requested `runtime::defer` and `WorldCx::env`.
- `013_TRANSPORT_TUNNEL`: `TransferTarget { player_uid | home_owner_uid }`,
  `TunnelSessionTransfer`, ordering rule O6.
- `028_NODE`: `LoginIntent::{TransferToPlayer, TransferToHome}`, `LocatePlayersReq` (a login
  not yet committed comes back as `PLAYER_PRESENCE_PENDING`), `ClaimHomeReq`,
  `ReleaseHomeNotify`, `LocateHomeReq`, `HomeEpoch`, `DropHomeNotify` on `R.game.{id}.home.drop`
  and `ReannounceRsp.conflicting_homes`.
- `027_GATE_ROUTING`: on `SessionTransfer` the gate calls `node.login.begin` for the target,
  retries `STILL_ONLINE_ELSEWHERE` from 250 ms doubling to 2 s until a 30 s deadline, closes with
  `CloseReason::TransferFailed` on refusal, else opens the session on the chosen game with
  `transfer` set and replays the cached `PlayerLoginReq` with `ClientSeq::NONE` and `is_transfer`
  set; a `player_uid` target equal to the session's own uid is a `Fresh` login, since node answers
  `TARGET_OFFLINE` for a transfer to oneself. The target's `PlayerLoginRsp` reaches the client.
- `010_INTERNAL_MESSAGES`: `GamePayload`. `011_TRANSPORT_BROKER` catalogue rows
  `R.game.{id}.mp.apply`, `R.game.{id}.mp.apply_result`, `R.game.{id}.mp.match_join`,
  `R.game.{id}.home.enter`; the last one's
  message is renamed `HomeEnterReq` here so it cannot be confused with the client's
  `TryEnterHomeReq` (reconcile in 011).
- `039_WORLD_SCENE_CORE`: `set_mode(world, WorldMode::{Single, Multi})`, called here at the
  first guest's world enter (`SceneInitFinishReq`) and after the last one leaves.
- `041_WORLD_SCENE_ENTER`: `jump_in_place(world, host) -> Result<Option<EnterToken>, Retcode>`,
  the official `jumpInplace`: the player re-enters its current scene at its current position and
  rotation with reason `HostFromSingleToMp`; `Ok(None)` means it was skipped because the player
  is mid-entry, as official.
- `054_PLAYER_BASIC`: `basic::prop(world, player, PlayerProp::MpSettingType)` (the client's
  `MpSettingType` value), `OpenStates::is_open`, `PlayerCard(OnlinePlayerInfo)`.
- `052_WORLD_HOME`: `restore_home(world, registry, envelope)`, `HomeRoot`, `admission(world, uid,
  allowed: &BTreeSet<Uid>) -> Result<(), Retcode>`, called with the uids in this home's
  `AllowedGuests` (capacity, edit mode, gallery; capacity as the official
  `HomeWorld::canTryEnter` and `getPlayerCountAllState`: the owner and uids in `allowed` always
  pass, anyone else needs fewer than 4 distinct allowed, entering (041 `Entering`) and present
  players when the owner is present, entering or allowed, else fewer than 3),
  events `HomeVisitorKicked { owner, uid }`
  and `HomeVisitorEntered`; 052 handles `HomeKickPlayerReq` and asks this plan to move the
  kicked visitor out. 052 lists `TryEnterHomeReq` as 033's, but 075 handles it; this plan follows
  075 (reconcile in 052).
- `075_FEATURE_HOME`: intent `EnterHome { uid, owner, target: EnterTarget }` executed here, which
  sends every `TryEnterHomeRsp` once the intent is pushed; a transfer that fails lands in the
  own world, whose login sends `JoinHomeWorldFailNotify`. The home's friend option is in the
  home aggregate's copy (075).
- `071_FEATURE_MATCH` and `037_MULTI_MATCH_MP`: 071 (a leaf, which cannot name a game type)
  defines the intents `SetWorldMpMode { host }`, `PreApproveGuests { host, guests, until }` (one
  with every other member from a formed general team's first member, as official
  `onGeneralMatchFinishNotify`'s `setEnterAllowPlayerUid`; `until = now + 360 s`) and
  `JoinHostWorld { uid, host, match_type }`; this plan executes them (mechanism 2) with
  `coop::set_world_mp_mode`,
  `coop::pre_approve(&mut World, host: Uid, guests: &[Uid], until: UnixMillis)` and
  `CoopReason::MatchJoin`. The world events `PlayerJoinedWorld
  { host, uid }` and `PlayerLeftWorld { host, uid }` are defined here; their game-side subscriber
  calls 071's `match_state::on_member_joined(world, host, uid)` and `on_member_left`.
- `041_WORLD_SCENE_ENTER`: `is_entering(world, player) -> bool`, `in_own_main_world(world,
  player) -> bool`, `in_dungeon(world, player) -> bool`, `ScenePresence`, `Entering`, event
  `CrossWorldTransfer { uid, dest: CrossWorldDest { kind, owner, dest }, reason }`, `Arrival
  { dest, reason }`, `TransferReason`, `set_return_location`. 031 calls `begin_arrival` with the
  `Arrival` that `admit` returns.
- Names assumed in unwritten plans: 066 `social::is_blocked(world, player, other: Uid) -> bool`,
  `social::is_friend(world, player, other: Uid) -> bool`; 071 `MatchState` read as "not idle" for
  the in-match check; 075 `home::enter_option(world) -> FriendEnterHomeOption` on the home world.
- `003_TYPES`: `Guid` values are unique across players (the official guid carries the uid in its
  high 32 bits), so a guest's objects never collide with the host's in one `GuidIndex`; `EntityId`
  is version-neutral and the gate shifts it per receiver version. This plan adds the `MP_*` and
  `HOME_*` retcodes it names to 003's `Retcode` list.

## Design

### Module layout

```
src/open-shen-game/src/coop/
  mod.rs      PLUGIN (client handlers), CoopService (broker subscriptions and serves)
  judge.rs    pure checks: guest_can_apply, host_judges, can_kick, can_back -> Result<_, Refusal>
  availability.rs  prop 10018: the login send and the refresh on a flip
  apply.rs    ApplyBook (host side), Applying (guest side), apply and result handling
  admit.rs    admit(): world and role for a login with a transfer target
  leave.rs    BackMyWorldReq, SceneKickPlayerReq, dissolve
  home.rs     EnterHome executor, HomeEnterReq serve, home world start and stop, kicked visitors
  matchjoin.rs  set_world_mp_mode, pre_approve; SetWorldMpMode, PreApproveGuests, JoinHostWorld
  search.rs   GetWorldMpInfoReq; GetOnlinePlayerInfoReq, GetOnlinePlayerListReq: cards from multi
  world_chat.rs  PlayerChatReq: typed lines and icons on the world chat channel
proto: game.proto in open-shen-transport (messages below)
```

### The transfer model

Every move of a player between worlds is the same five steps, whether host and guest share a
server or not (human decision; 021 "no in-memory shortcut"):

```
source world    leave_world(Transfer(target))      extract, encode, save-wait, save jobs (031)
source server   all saves acknowledged             PlayerStatus Offline, then SessionTransfer
gate            node.login.begin(intent)           game for the target (027, 028)
target server   SessionOpen + replayed login req   031's login driver, coop::admit picks world
target world    enter_world with the role          restore_player, burst, begin_arrival (031, 041)
```

`TransferTarget` meanings:

| Target | Meaning | Gate intent | Admitted into |
|---|---|---|---|
| `player_uid = own uid` | back to own world | `Fresh` | `WorldKey { Big, own }`, role `Owner` |
| `player_uid = host` | join a co-op world | `TransferToPlayer(host)` | `WorldKey { Big, host }`, `Guest` |
| `home_owner_uid = owner` | enter a home | `TransferToHome(owner)` | `WorldKey { Home, owner }`, `Guest` |

A player in a home world is always `Guest`, the owner included (agent): `WorldOwner` parts are the
big world's own state (scene map, level tags) and stay dormant in the save while the player is in
any world that is not their own big world (021). The home's state is the home aggregate, owned by
the home world task, not by the player.

```rust
pub enum Admission {
    /// `arrival` is what 031 hands to 041's `begin_arrival`.
    Join { world: WorldHandle, role: WorldRole, arrival: Arrival },
    /// Own big world here; 031 sends JoinPlayerFailNotify, or JoinHomeWorldFailNotify for a home.
    Fallback { world: WorldHandle, retcode: Retcode },
}

/// Called by 031's driver after commit and load, for logins with a transfer target.
pub async fn admit(env: &RuntimeEnv, uid: Uid, target: TransferTarget) -> Admission;
```

`admit` for a host target runs `host_admits` on the host's world task, which consumes the guest's
entry in `AllowedGuests` and reserves the slot in one step, so two guests accepted at once cannot
both take the fourth slot. For a home target it starts the home world when absent (below). The
fallback is the official behaviour: `initAndBeginEnterScene` sends `JoinPlayerFailNotify` when
`joinPlayerScene` fails and enters the player's own world instead.

The `Arrival` per target (agent): a host's world gets `Pos` at the host's current position and
rotation in the host's scene with reason `TeamJoin`; the own big world gets `Resume` with
`TeamBack`, or for a `Target::Own` return (below) the reason that move started with; a home gets
the point stored on its allowance (below), else the home's born point, with `EnterHome`. Official
3.4 never sends `ExitHome` (65): `backMyWorld` uses `TEAM_BACK` and a waypoint out of a home keeps
`onSceneTransToPointReq`'s `TRANS_POINT`. `coop_reason` maps this plan's reasons onto 041's:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoopReason { Apply, MatchJoin, Back, Kicked, HostLeft, EnterHome, CrossWorld }

/// EnterHome: EnterHome (64). Apply, MatchJoin: TeamJoin; Kicked: TeamKick; Back, HostLeft:
/// TeamBack; CrossWorld: the reason the move started with, else TransPoint.
pub(crate) fn coop_reason(reason: CoopReason, started: Option<TransferReason>) -> TransferReason;
```

A move back to the own big world that leaves a home, or a kick (`TeamKick`), goes as
`Target::Own(Return { uid, reason, from })`, on the wire the own `player_uid` plus
`TransferTarget.enter_reason` (the reason's code) and `from_own_home`; a plain `Target::Player(own uid)` stays the co-op return. `from` is 041's
`ArrivalFrom`: official `jumpToScene` enters the own big world as `ENTER_JUMP` while
`cur_world_owner_uid_` is the player (its own home) and `ENTER_BACK` otherwise. Unit tests:
`Target` round trips through the proto, `own_return` picks `OwnHome` only for the player's own
home, `admit` turns `Target::Own` into `Resume` with its reason and departure. The client's
reaction is an in-game check.

### Cross-world moves from inside a world

041's `begin_transfer` resolves a destination in another world (a waypoint in one's own home, a
big-world point from inside the home) to `OtherWorld` and emits `CrossWorldTransfer { uid, dest:
CrossWorldDest { kind, owner, dest }, reason }`. This plan subscribes (a game-side subscriber, the
same path as `TransferTarget`):

- `kind = Home`: the home path below with `owner`, the allowance carrying `dest` and `reason`.
- `kind = Big`, `owner` = the player: `set_return_location` with `dest`'s position (a `Point` is
  looked up in 017's scene point table), then `leave_world(cx, player, Transfer(Own(Return {
  reason, from })))` with the event's `reason`; arrival is `Resume`. `BackMyWorldReq` in a home
  takes the same return with `TeamBack`, as official `backMyWorld`.
- Any other owner is refused at `warn!`; 041 never resolves into a stranger's world.

### The guest's own world while away

The guest's big world task has the guest as its only player (a player with guests cannot apply,
see judge). `leave_world` saves the guest with its dirty blocks; the world is then empty, 031 sends
`Shutdown`, and the task exits. Nothing of it runs while the guest is away: its `WorldOwner` parts
ride dormant in the guest's player save, its blocks sit in dbgate. Returning is a transfer to the
own uid, which builds the world again from the save on whichever server node chose. Destination on
return is the previous own-world position, which 041 keeps in the saved scene presence (the
official `getMyPrevSceneInfo`).

### Peer ids and entity ids for guests

Owned by world-scene (039); the rules this plan relies on:

- Peer ids are per world and stable across its scenes: the owner always gets peer 1, guests the
  lowest free of 2 to 4, assigned at `PlayerPhase::Spawned` and released at `Leaving`.
- Server entity ids come from one counter per world task, so a guest's avatars get ids unique
  among every peer. They are version-neutral (003); each receiver's gate encoder shifts them to
  its client version's layout, so guests on different versions see the same entities.
- Identity across the move is `ObjectGuid` and `PlayerUid` (020); runtime entity ids never move.
- A world holds at most `MAX_WORLD_PLAYERS = 4` players (official `getMaxPlayerCount`).

### Applying and accepting

The apply travels game to game through node, as the official server relays it:
`PlayerMpComp::applyEnterMp` sends `PlayerApplyEnterMpNotify`, carrying the guest game's
`src_app_id`, addressed by the host's uid; nodeserver's
`NodeserverService::defaultProcessPacketFunc` looks the host's game up with `PlayerMgr::findPlayerGameserverId` and forwards it, dropping it when
the host is offline; `MpHandler::onPlayerApplyEnterMpNotify` judges it and answers back to
`src_app_id`. Multi is not involved. Here node only locates the host (`R.node.player.locate`),
the broker carries `R.game.{id}.mp.apply`, and `reply_game_id` plays the part of `src_app_id`.
Where the official node drops an apply for an offline host, the guest's game answers the guest
with a refusal at once (step 3).

Guest side, on the guest's game (A), `PlayerApplyEnterMpReq { target_uid }` (`on_request`):

1. `judge::guest_can_apply(world, guest, host) -> Result<(), Retcode>`: multiplayer open state
   is open (`RET_MP_OPEN_STATE_FAIL`); host is not self (`RET_FAIL`); the guest does not block the
   host (`RET_MP_PLAYER_IN_BLACKLIST`, official's place: after the self check and the 1226 mp
   block, which answers its end in `param`, before `checkMpModeAvailability`); co-op is available
   (`checkMpModeAvailability`); the guest is in its own big world's main scene, not a dungeon or home (`RET_MP_NOT_IN_MY_WORLD`,
   `RET_MP_PLAYER_IN_DUNGEON`); the own world is not in multiplayer mode, so it has no other
   player and its flag is off (official `isInMpMode` reads the flag, which outlives the last
   guest; `RET_MP_IN_MP_MODE`); no apply in flight (`RET_MP_OTHER_ENTERING`); not entering a
   scene (`RET_MP_TARGET_ENTERING_OTHER`). The notify sent on carries the guest's `PlayerCard`
   with its own blacklist as `blacklist_uid_list`, as official's card does. The agreed-result
   and match-join rechecks run `judge::guest_can_still_join`, the same checks without the
   blacklist and the apply in flight, as official's rechecks read neither. A block is not seen
   while the player's social cache is still loading (066: the cache refuses only once `Ready`),
   so an apply sent in the first moments after login or a co-op transfer passes a blacklist.
2. Insert `Applying { host, since }` on the guest; `runtime::defer` the async apply; respond
   `PlayerApplyEnterMpRsp { retcode: 0, target_uid }`. `Applying` blocks another apply for
   `applying_window` (10 s, the official `mp_apply_timer_` started in `onApplyEnterMpBegin`) and
   is removed by a world timer after it, as `onApplyEnterMpEnd` clears the flag.
3. Async: `R.node.player.locate([host])`. Absent: result `REASON_PLAYER_CANNOT_ENTER_MP`. A
   `PLAYER_PRESENCE_PENDING` host, whose login node granted but its game has not committed, is
   treated as absent: it has no world to judge an apply yet, and `locate` left such entries out
   before node reported them (028).
   Present on game B: request `R.game.{B}.mp.apply` (`MpApplyReq`, 5 s). `QUEUED` waits for the
   result topic; `ACCEPTED` and `REFUSED` are handled as a result at once; a broker error is a
   refusal with `REASON_SYSTEM_JUDGE`.

Host side, on B, serving `R.game.{id}.mp.apply`: directory lookup of the host, then on its world:

1. `judge::host_judges(world, host, applicant, applicant_blacklist, now) -> Judgement`, in
   official `onPlayerApplyEnterMpNotify` order: host present (`REASON_PLAYER_NOT_IN_PLAYER_WORLD`);
   no player in the host's world, the host included, blocks the applicant, and the applicant
   card's `blacklist_uid_list` holds none of them (`REASON_PLAYER_IN_BLACKLIST`); host in its own
   big world's main scene (`REASON_SCENE_CANNOT_ENTER`); host's world level not above the
   card's `world_level` (`REASON_WORLD_LEVEL_LOWER_THAN_HOST`); host not in a match, its
   `MatchState` idle as the home apply reads it (`REASON_HOST_IN_MATCH`, official
   `PlayerMatchComp::isInMatch`). A refusal
   never reaches the host: the applicant gets its `PlayerApplyEnterMpRsp` 0, then the result
   notify with `is_agreed` false and the reason.
2. By the host's `MpSettingType`: `ENTER_FREELY` refuses with `REASON_ALLOW_ENTER_PLAYER_FULL`
   when players plus reserved slots reach 4 (official `isAllowEnterPlayerFull`; official's
   `REASON_MAX_PLAYER` is a server-wide online count, not built), else accepts (`AllowedGuests`
   entry, reply `ACCEPTED`); every other setting, `NO_ENTER` included, records the apply in
   `ApplyBook` and sends the payload's `PlayerApplyEnterMpNotify` to the host (reply `QUEUED`), as
   official `onPlayerApplyEnterMpNotify` hands anything but `ENTER_FREELY` to `onBeApplied`. No
   setting refuses on the host: official sends `REASON_PLAYER_CANNOT_ENTER_MP` only from the
   applicant's `onPlayerApplyEnterMpResultNotify`. A repeat apply from the same guest while one
   is pending, which the guest's own applying window allows only after 10 s, replaces the pending
   one and sends the host the notify again, as official, which keeps no pending apply and so asks
   the host on every apply.

```rust
#[derive(Resource, Default)]
pub struct ApplyBook(BTreeMap<Uid, PendingApply>);     // applicant -> pending
pub struct PendingApply { pub kind: ApplyKind, pub reply_game: ServerId, pub until: UnixMillis }

#[derive(Resource, Default)]
pub struct AllowedGuests(BTreeMap<Uid, UnixMillis>);   // official setEnterAllowPlayerUid

#[derive(Component, Clone, Copy, Debug)]
pub struct Applying { pub host: Uid, pub since: UnixMillis }
```

`PlayerApplyEnterMpResultReq { apply_uid, is_agreed }` from the host (`on_request`): a player
whose `mp_mode_available` refuses is answered `RET_SUCC` and nothing is judged, agree or decline,
so the apply runs out (official `onPlayerApplyEnterMpResultReq` logs the refusal and returns the
response's 0); only the world's owner answers (`RET_MP_PLAYER_NOT_ENTERABLE` otherwise, as official
`checkMpSceneEnterable` refuses a player outside its own world); the pending apply must exist; on
agree the host's own checks run (`judge::host_takes_guests`, official `checkMyWorldEnterable`:
co-op mode unavailable, `RET_MP_MODE_NOT_AVAILABLE` (1204), then leaving the world, or in a
dungeon of a single-player world), any failure answered
`RET_MP_PLAYER_NOT_ENTERABLE` as official does whatever the inner code (those inner codes,
`RET_MP_TARGET_ENTERING_OTHER` and `RET_MP_PLAYER_IN_DUNGEON`, go out only at the arrival's
`JoinPlayerFailNotify`), then the slot check again (`RET_MP_WORLD_IS_FULL`, `RET_MP_ALLOW_ENTER_PLAYER_FULL`) and an `AllowedGuests` entry is written for `enter_ttl`; the
pending entry is removed; `runtime::defer` publishes `MpApplyResultNotify` to
`R.game.{reply_game}.mp.apply_result`; the response is `PlayerApplyEnterMpResultRsp { retcode,
apply_uid, is_agreed }`. The official server keeps no pending apply and leaves its timeout to the
host's client; here a timer on the world root (so the host leaving cannot strand it) drops a
pending apply after `apply_ttl`, a margin past the 7.2 client's own 10 s apply prompt so the
host client's decline lands first, and publishes a refusal with `REASON_SYSTEM_JUDGE`, so the guest learns
the outcome when the host's prompt runs out.

Back on A, `R.game.{id}.mp.apply_result`: on the guest's world, end the apply (remove `Applying`
if still there), as `onPlayerApplyEnterMpResultNotify` handles a result whether or not the
apply window is still open; on every result, agreed or refused, turn the notify into a refusal
with `REASON_PLAYER_CANNOT_ENTER_MP` when the guest is mid-transfer (`is_entering`, official
`getDestScene`), its co-op is unavailable (`mp_mode_available`) or it is already in co-op
(`in_mp_mode`), as `onPlayerApplyEnterMpResultNotify` does, and check nothing else, so an agreed
guest in an ordinary domain keeps its result; send `PlayerApplyEnterMpResultNotify { target_uid,
target_nickname, is_agreed, reason }`. As official, the result only notifies: the
`JoinPlayerSceneReq { target_uid }` the guest's client sends after an agreed notify
(`onJoinPlayerSceneReq`) moves it.

The 7.2 client checks one more thing before it sends that request, recovered from its result
handler (R-1, 12-04): its function ban `BAN_GOTO_MULTIPLAYER` must be clear, or it shows a toast and
sends nothing, so the agreed guest never moves. The client sets that ban for every quest step it
was told is `Unfinished` whose row has a `banType` (all four groups, `BAN_GROUP_COMMON`,
`_TRANSPORT_ONLY`, `_TRANSPORT_MAP` and `_TRANSPOR_GOTO_SCENE`, include it), and lifts it when the
step finishes or fails; 203 steps of the 7.2 binout carry one, among them Prologue Act I's 35302 to
35312. Official 3.4 never reads `banType`, so the apply is asked and agreed as usual and the guest's
client drops it. Beyond official, `[game.coop] refuse_quest_banned_apply` (off by default) refuses
such an apply in `guest_is_free`, right after the co-op availability check, with
`RET_MP_QUEST_BLOCK_MP` (1206) as for an `isMpBlock` step, and so the matched recheck too.
`SubQuestRow.ban_type` reads the column; `SubQuest.client_mp_ban` carries it, set where
`mp_block` is (`Quest::onStart` and the load), so the check walks the book without a table lookup.
Unit-tested: the row reads `banType`, an accepted and a loaded step carry it, and the apply is
refused only with the option on and only while such a step is `Unfinished`. In-game: MP-10.

Times, in `[game.coop]`:

| Key | Value | Source |
|---|---|---|
| `applying_window_ms` | 10000 | official `mp_apply_timer_` (`startS(10)`) |
| `apply_ttl_ms` | 15000 | 5 s past the 7.2 client's apply prompt timeout, recovered at runtime: with two 7.2 clients the host's prompt auto-rejects after 10 s (the run-out check in `coop/INDEX.md`, 11-20); the margin lets that decline land before the expiry instead of being answered `FAIL` (margin size: agent pick) |
| `enter_ttl_ms` | 60000 | official `getValidAllowEnterPlayerNum`: an allowance is valid while `timestamp + 60 > now` |
| `refuse_home_apply_run_out` | true | beyond official: a home visitor whose owner never answered gets a refusal when its 10 s wait runs out (human, on by default) |
| `refuse_quest_banned_apply` | false | beyond official: an apply from a player with an `Unfinished` `banType` quest step is refused with 1206 instead of being agreed and then dropped by the 7.2 client (above; stricter than official, so off) |

`enter_ttl` runs from accept to arrival and covers the save and the gate's retries.

Messages in `game.proto`:

```proto
enum ApplyKind { APPLY_KIND_NONE = 0; APPLY_KIND_WORLD = 1; APPLY_KIND_HOME = 2; }
message MpApplyReq {
  ApplyKind kind = 1;
  uint32 applicant_uid = 2;
  uint32 target_uid = 3;                 // host, or home owner
  uint32 reply_game_id = 4;              // where MpApplyResultNotify goes
  GamePayload notify = 5;                // PlayerApplyEnterMpNotify or PlayerApplyEnterHomeNotify
  repeated uint32 applicant_blacklist = 6;
}
enum ApplyOutcome {
  APPLY_OUTCOME_NONE = 0; APPLY_OUTCOME_QUEUED = 1; APPLY_OUTCOME_ACCEPTED = 2;
  APPLY_OUTCOME_REFUSED = 3;
}
message MpApplyRsp {
  int32 retcode = 1; ApplyOutcome outcome = 2; uint32 reason = 3; string target_nickname = 4;
}
message MpApplyResultNotify {
  ApplyKind kind = 1; uint32 applicant_uid = 2; uint32 target_uid = 3; bool agreed = 4;
  uint32 reason = 5;                     // the client's result Reason value
  string target_nickname = 6;
}
enum HomeEnterOutcome {
  HOME_ENTER_OUTCOME_NONE = 0; HOME_ENTER_OUTCOME_ALLOWED = 1; HOME_ENTER_OUTCOME_QUEUED = 2;
  HOME_ENTER_OUTCOME_REFUSED = 3;
}
enum HomeEnterTarget {
  HOME_ENTER_TARGET_DEFAULT = 0; HOME_ENTER_TARGET_MAIN_HOUSE = 1;
  HOME_ENTER_TARGET_SAFE_POINT = 2; HOME_ENTER_TARGET_POINT = 3;
}
message HomeOwnerFacts {                 // seam::home_world::OwnerFacts, 0 for an unset realm or rank
  uint32 module_id = 1; uint32 level = 2; uint64 exp = 3; repeated uint32 modules = 4;
  repeated uint32 suites = 5; repeated uint32 bgms = 6; string nickname = 7;
  uint32 enter_option = 8;
}
message HomeEnterReq {
  uint32 visitor_uid = 1; uint32 owner_uid = 2; uint32 visitor_game_id = 3;
  GamePayload apply_notify = 4;          // PlayerApplyEnterHomeNotify, used when confirm is needed
  HomeEnterTarget target = 5; uint32 target_point = 6;
  HomeOwnerFacts owner_facts = 7;        // only while the owner is online, on any game
}
message HomeEnterRsp {
  int32 retcode = 1; HomeEnterOutcome outcome = 2;
  int32 enter_retcode = 3;               // TryEnterHomeRsp.retcode on a refusal
}
message HomeOwnerFactsReq { uint32 owner_uid = 1; }
message HomeOwnerFactsRsp {
  HomeOwnerFacts facts = 1;              // unset unless the owner is online on the answering game
}
```

The guest's `OnlinePlayerInfo` travels inside `GamePayload`, built by the guest's game from 054,
so the host's game only decodes and forwards it. Command ids are stable across builds (008), so
the payload stays valid between game servers built from different protocol revisions.

### Joining: what each side sees

After the transfer the guest's client receives, from B, the 031 login batch for a transfer:
burst, then `begin_arrival(world, player, arrival)` sends `PlayerEnterSceneNotify` (041: type
other, reason `TeamJoin`, `target_uid = host`), then `PlayerLoginRsp { is_transfer: true,
target_uid: host }`. The official gate forwards the target server's `PlayerLoginRsp` to the client
during a transfer, so this plan keeps it and 027 forwards it; the join in-game check confirms the
7.2 client accepts it. The arrival reruns the host's checks first, as official `joinPlayerScene`
does: `host_takes_guests` fails the join (`JoinPlayerFailNotify`) when the host's co-op mode is
unavailable (1204), the host is leaving the world or in a dungeon of a single-player world, and a host in a dungeon of a multiplayer world is
joined in the big-world scene it left, at `SavedPresence.prev_*` (official `getMainWorldScene`).
A guest counts as arrived (`coop::arrived`) before its session attaches, so a session that closed
during the transfer login is held as a pre-entered guest, and the world stays single until it
enters. Everything after (`GuestBeginEnterSceneNotify` to the
host, `EnterScenePeerNotify`, `WorldPlayerInfoNotify`,
`ScenePlayerInfoNotify`, `SceneTeamUpdateNotify`) is 041's enter sequence.

On the host's world, the guest is announced in official's two steps. At its arrival (official
`Player::preEnterScene` -> `PlayerWorld::playerPreEnter`, which official runs at the guest's
`EnterSceneReadyReq`), `coop::arrived` fills its slot, records it as pre-entered (official
`slot_info_map_`) and sends the others `PlayerPreEnterMpNotify { uid, nickname, STATE_START }`.
At its `SceneInitFinishReq` (official `Player::sceneInitFinish` -> `PlayerWorld::playerEnter`,
before the scene join), the world-scene `InfoHooks::joined` hook `admit::entered` takes the
pre-entered mark and does what official `playerEnter` does, in its order, to every world player:
`WorldPlayerInfoNotify` (official `World::notifyAllPlayerInfo`) and the world chat's enter line,
`PlayerChatNotify { channel_id: 0, chat_info: { uid, time (seconds), system_hint: { type: 1 } } }`
(official `World::notifyEnterWorldChatChannel`, `CHAT_ENTER_WORLD` on `CHANNEL_TEAM`). The enter
line deviates from official in time: only the guest's own copy goes out here. Each other player's
copy is owed (`OwedLines`, one per guest and recipient) and sent on world-scene's `SceneEnterDone`
or `TransferFinished` once the guest's entry is `Done` and the recipient has no `Entering` left:
at the guest's `EnterSceneDoneReq`, where its avatar enters their view, and for a recipient still
entering then (the host jumping in place on the first guest) at that recipient's own
`PostEnterSceneReq`. Two 7.2 clients showed the host's in-place reload swallowing the "has
joined" toast the line raises when it came with official's timing, and again when it came at the
host's `EnterSceneDoneReq`, while its loading screen was still up; the human asked for the toast
at the guest's avatar spawn. An owed line whose guest or recipient left the world is dropped. Then, when
the world is not yet in multiplayer mode, 039's `set_mode(world, WorldMode::Multi)`,
`WorldDataNotify` with prop 2 (`IS_IN_MP_MODE`) alone (official `PlayerWorld::setIsInMpMode` ->
`World::notifyWorldPropData`), and 041's `jump_in_place(world, host)`, which re-enters the host
into its current scene in place with reason `HostFromSingleToMp` unless the host is mid-entry
(`jumpInplace` runs only in enter state none or post). `Ok(None)` is that skip and needs nothing
more; an `Err` (the host has no scene) is logged at `warn!` and the join goes on. Last,
`PlayerJoinedWorld { host, uid }` is raised (official `WorldPlayerChangeEvent`). A guest without
the mark (a relogin's re-entry, a later scene change) announces nothing.

The host's jump is a same-scene entry, whose burst carries no world rows (041), as official: its
`Scene::playerEnter` skips `notifySceneAndHostData` and `PlayerEnterSceneInfoNotify` for an
in-place jump. So without the notifies above the 7.2 host's client never leaves single-player;
nothing is resent in that burst, since official resends nothing there either.

The start goes to every world player but the arriving guest (`Recipient::World { except }`): it
would reach the guest ahead of its `PlayerLoginRsp`. Everything sent at the world enter reaches
the guest too, as official, since its session is attached by then; its login burst was built
while the world was still single, and the enter's `WorldDataNotify` corrects it, as official's
`notifyWorldAndOwnerData` then `setIsInMpMode` do. `SetWorldMpMode` sends its flag to everyone.
A guest that leaves before its world enter (its hold ran out, or it was sent home) takes its
mark: no `PlayerLeftWorld` and no leave line, since official `playerLeave` follows only a
`playerEnter`. Its arrival opened a slot (`PreEntered`, official `slot_info_map_`) with a timer on
the world root: 300 s after the arrival, as official `PlayerWorld::onTimer` erases a slot whose
player is not in the world, the others get `PlayerPreEnterMpNotify { uid, nickname,
STATE_TIMEOUT }` with the nickname kept from the arrival, and the slot ends. A guest still here
then (connected, never entered) is also sent to its own world, since its slot is a `PlayerIndex`
entry here; its world enter no longer counts and its leave raises no `PlayerLeftWorld`. A second
arrival replaces the slot and its 300 s. The guest counted in `PlayerIndex` while on its way in,
so the leave still refreshes the seam's facts and rescales monsters (what `PlayerLeftWorld`'s
consumers do) and grows the fields back as below. The arrival also marks the guest world-scene's
`Unentered` (open question 4, human answer "Leave guest out"), which 041's field count leaves out
until the guest's scene join, as official's scene team counts only entered players: no field is cut
for a guest on its way in, so one that never enters leaves nothing to grow back, even for a host
whose world is still single (`grow_field` skips it). Official also counts a slot whose guest left
toward the world's players (`playerPreEnter`) and refuses single mode while one is open
(`isHasOtherPlayerPreEnter`); here neither the full world checks nor `quit_mp` read `PreEntered`.
Official also creates the world chat's history queue, which nothing in it ever reads, and sends
`ChatChannelDataNotify` only for the extra channels (hide-and-seek, boat) that are not built;
neither is kept.

A guest leaving gets 041's `WorldPlayerInfoNotify` and then `SceneTeamUpdateNotify` without the
leaver to the rest from world-scene's `leave_world` (official `PlayerWorld::playerLeave`: the
player list, then `SceneTeam::onPlayerLeave`), raises `PlayerLeftWorld { host, uid }`, and sends
the rest the chat's leave line (`system_hint.type` 2, `CHAT_LEAVE_WORLD`; kick and return alike).
The world stays in multiplayer mode with the host alone, as official: only the host's own request
ends it (Leaving and kicking), and a host alone in it cannot apply elsewhere. The host leaving the
world for good (extracted: logout, grace expiry, a transfer) turns it single with nothing sent and
drops a pending quit, since the idle world is reused by the host's next login and official's
`PlayerWorld` does not outlive its owner; a held host keeps the mode.
`SceneTeamUpdateNotify.is_in_mp` follows the players, not the mode
(official `SceneTeam::isInMpMode`: a guest present or the host away), so it is false once the host
is alone. After the chat leave line every remaining player's field grows back (official
`PlayerAvatarComp::onWorldPlayerChangeEvent`, fired after `notifyLeaveWorldChatChannel`;
world-scene `team::grow_field`, called by `coop::left` in uid order): a player in multiplayer
mode (a guest, or the host while the flag is on), not mid-entry, outside a dungeon and with its
current avatar on the field keeps its field in order and tops it up from its selected preset's
own avatars, trials skipped (player-core `selected_avatars`), to the new `allowed_avatars`
(official's own bound of 4 included), then `SceneTeamUpdateNotify` goes to the world. It never
shrinks a field. The grown field becomes the player's co-op share (player-core
`share_grown_field`, official `setSceneTeamAndAddToScene`), so later entries and switches keep
it. A player in a dungeon or mid-transfer when the guest leaves is skipped, as official does, so
it comes back to the world on its cut field until it returns to single-player; that is official
behaviour, not L29-1. The cut on an arrival does not
depend on the host's jump in place: each guest's scene entry cuts every field already in that
scene to the new count (041's `resize_fields`, official `SceneTeam::resizeAvatarTeam`), so a guest
joining a world that stayed multiplayer, or a third or fourth player, still shrinks the fields
already there; a player in another scene, such as a dungeon, keeps its field through switches
until its own next entry fits it.

Typed lines and icons on the world chat channel are `coop/world_chat.rs`, official 3.4
`SceneHandler::onPlayerChatReq` in its order. `PlayerChatReq { chat_info, channel_id }` is
answered `PlayerChatRsp` with: -1 when the sender has no scene; 1211 (`MP_NOT_IN_MP_MODE`) when
the world is not in multiplayer mode (official `isInMpMode`: a home world always counts); -1 when
the content is neither `text` nor `icon`; 800 (`CHAT_FREQUENTLY`) within `MpChatInterval` of the
sender's last line; 799 (`CHAT_CD`) within `MpChatCheckCD` of a cooldown's start; for text, -1
when it trims to nothing, else official `checkStrUtf8Len` against `MpChatTextMaxLen` with its raw
codes, 130 (`NICKNAME_UTF8_ERROR`, a control character or a 4-byte character) and 131
(`NICKNAME_TOO_LONG`, past 80 characters). An icon (the chat panel's sticker, the only emoji that
passes) is not checked. A passing line is the request's `chat_info` with `uid` and `time`
(seconds) stamped and the text replaced by its trimmed form, sent as `PlayerChatNotify` with the
request's `channel_id`, then the response 0. Channel 0 (`CHANNEL_TEAM`) goes to every world
player, sender included (official `World::addChatInfo` -> `notifyAllPlayer`); another channel goes
to its members (official `chat_channel_uid_map_`), and as no extra channel is built that is
nobody, still answered 0. Each line passed counts toward the flood check, kept per player in the
`WorldChatPace` component, which wraps common's `ChatPace` (runtime only, as official keeps it on
the per-player handler): the last line's time, and a count within an `MpChatCheckInterval` window;
the line that takes the count past `MpChatCheckNum` starts the cooldown and sends the sender
`PlayerChatCDNotify { over_time: now + MpChatCheckCD }` before the response. A backward `time
shift` moves the pace's stamps back with the wall clock. The limits are the 7.2
`CONST_VALUE_MP_CHAT_PARAM` row, slots cached count 100, `MpChatTextMaxLen` 80, `MpChatInterval` 1
s, `MpChatCheckInterval` 8 s, `MpChatCheckNum` 8, `MpChatCheckCD` 60 s, kept as constants in
common and pinned to the pack by a test.
The chat ban (MP-75): after the multiplayer check and before the content check, a player whose
`ChatBlock` end time (player-core, official `PlayerSceneComp::chat_block_end_time_`, Unix seconds)
is still ahead gets 798 (`CHAT_FORBIDDEN`) with `chat_forbidden_endtime` set to it, and nothing
is sent; private chat (066) checks the same ban first of all, as official `onPrivateChatReq`.
Official sets the end time only from the operator (`ServerBlockPlayerChatNotify`, `is_unlock`
clearing it, or a login `FeatureBlockInfo` of type 1); here the operator is the console's
`chatban <seconds> | chatban off` (034), and the end time is saved in `BasicCompBin` (field 21)
so a relogin keeps it, where official gets it again from the operator at each login. A banned
player holding the `command.chatban` node can lift its own ban; no default set grants it (034).

```rust
// player-core basic/mod.rs
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatBlock { pub end_secs: u32 }
impl ChatBlock { pub fn until(self, now_secs: u32) -> Option<u32>; } // the end while ahead
```

The word filter is official 3.4's local mode: every line passes. Official loads
`SensitiveWordExcelConfig` into a local filter that no chat handler consults (the 7.2 pack's
`SensitiveWordConfigData` is empty anyway); its remote mode is an operator HTTP service, with
self-only and intercept verdicts, and is not built. Not built either: the `chat_info_que_`
history (no reader in 3.4; `PullRecentChatReq` is private chat's), and the dungeon-without-a-world
branch (1116 when alone), since every scene here runs in a world.

```rust
// coop/mod.rs; world events, pushed on the host's world (mechanism 1)
#[derive(Clone, Copy, Debug)]
pub struct PlayerJoinedWorld { pub host: Uid, pub uid: Uid }
#[derive(Clone, Copy, Debug)]
pub struct PlayerLeftWorld { pub host: Uid, pub uid: Uid }
```

### Match joins (`matchjoin.rs`)

Matchmaking (071, 037) skips the apply: the host's world is told who may come, then each guest
moves.

```rust
/// Writes an AllowedGuests entry per guest until `until`; refused when the world cannot fit them.
pub fn pre_approve(world: &mut World, host: Uid, guests: &[Uid], until: UnixMillis)
    -> Result<(), Retcode>;
```

`PreApproveGuests` and `JoinHostWorld` are 071's types.

- `SetWorldMpMode { host }` is executed on the host's world as the official
  `PlayerMatchComp::onHostUnitMatchSucc` does for a dungeon match: the host must be in its own
  big world (else `warn!` and nothing, the official "not in my player world" log); when the world
  is single, 039's `set_mode(world, WorldMode::Multi)` then 041's `jump_in_place(world, host)`
  (`PlayerWorld::setIsInMpMode`, `PlayerSceneComp::jumpInplace`), its result handled as on a
  first guest's world enter (Joining), then the seam's `facts::refresh` so `WorldFacts.world_mp`
  follows the new mode (no event carries it); a world already in multiplayer is left as it is.
  The first matched guest's world enter (`SceneInitFinishReq`) then finds the world in
  multiplayer and does not jump the host again.
  The matched host is not sent anywhere: the domain is entered through 050's candidate team, as
  for any co-op world.
- `PreApproveGuests` comes once with every other member from a formed general team's first
  member (`until = now + 360 s`), where multi holds no slot; it is executed on the host's world by
  `pre_approve`, which writes the `AllowedGuests` entry until `until` instead of `enter_ttl`; a
  refusal is logged at `warn!` and the guest's admission then falls back
  (`RET_MP_PLAYER_NOT_ALLOW_ENTER`). A dungeon or mp play host's agreed guest gets none: as
  official, the host's own answer below lets it in, so no join can arrive before its allowance.
- `JoinHostWorld` is executed on the guest's world as official `onGuestUnitAgreedResultNotify`:
  `guest_can_still_join` (the apply checks without the blacklist and the in-flight check),
  refused with 071's `join::agreed_result` (`PlayerMatchAgreedResultNotify`
  `REASON_SELF_MP_UNAVAILABLE`, the guest stays home); else the
  host's game is located (`player.locate`) and asked over `R.game.{id}.mp.match_join`
  (`MpMatchJoinReq { guest_uid, host_uid, match_type, guest_world_level }`, 5 s), the official
  `PlayerApplyEnterMpAfterMatchAgreedNotify`. A host not online, no world holding it there, or no
  reply answers `REASON_TARGET_SCENE_CANNOT_ENTER` (agent: official sends nothing back then).
- The host answers from the world holding it (`serve_match_join`, then `host_answers` on that
  world), as official `onPlayerApplyEnterMpAfterMatchAgreedNotify`, its checks in order
  (`host_refusal -> Result<(), HostRefusal>`): the host in its own world, in a match of the
  request's type, the world enterable (`multi::mp::enterable`, official `checkMpSceneEnterable`),
  allowances not filling the free slots (official `isAllowEnterPlayerFull`), the host's world
  level not above the guest's. A refusal answers `REASON_TARGET_SCENE_CANNOT_ENTER`; a pass
  writes the guest's `AllowedGuests` entry for `enter_ttl` (official `setEnterAllowPlayerUid`),
  runs `set_world_mp_mode` (official `onHostUnitMatchSucc`) and answers `REASON_SUCC`. Not built:
  the match server id check (one multi), the data version check (official config, off) and the
  host unit removal with `MATCH_UNIT_REMOVE_OP_MP_UNAVAILABLE` on an unenterable world (multi has
  no such remove reason; 037).
- Back on the guest's world (`answered`): a `REASON_SUCC` for a guest `guest_can_still_join` now
  refuses turns into `REASON_SELF_MP_UNAVAILABLE`, as an agreed apply is checked again; the
  reason goes out through `agreed_result`, and only a success moves the guest:
  `leave_world(uid, Transfer(player_uid = host))` with `CoopReason::MatchJoin`. The reason picks
  the enter reason 041 uses; admission on the host is the same `AllowedGuests` check as an
  accepted apply.

When a guest is admitted or leaves, 033 publishes the world's co-op entry to multi
(`R.multi.mp.status.update` with the player count, `R.multi.mp.status.remove` when the host
leaves; fields are 037's), addressed to the multi partition that owns the host's uid (036).

### Leaving and kicking (`leave.rs`)

- `BackMyWorldReq` (7.2 28289) and `ChangeWorldToSingleModeReq` (7.2 6686) run the same
  `judge::can_back` and the same steps below, each answered by its own response (`BackMyWorldRsp`,
  `ChangeWorldToSingleModeRsp { retcode }`). The 7.2 co-op menu sends `ChangeWorldToSingleModeReq`
  for a guest's leave and the host's "Return to Single-Player"; official 3.4 refuses it from a guest
  (1201), since its client sent `BackMyWorldReq` there, so a guest's copy is taken as the leave. The
  realm's own leave sends `BackMyWorldReq`. A refusal carries `quit_mp_valid_time`
  (`judge::quit_mp_valid_time`, official `getQuitMpValidTime`, below), as official
  `onChangeWorldToSingleModeReq` fills it with its 1230.
- `BackMyWorldReq` from a guest: `judge::can_back` (guest here, not entering a scene;
  `RET_MP_QUIT_MP_INVALID` otherwise). Response `BackMyWorldRsp { retcode }`, then
  `PlayerQuitFromMpNotify { QUIT_REASON_BACK_TO_MY_WORLD }`, then `runtime::defer`
  `leave_world(guest, Transfer(own uid))`. From the host alone in a single-player world it is a
  no-op. From the host of a multiplayer world it is official `changeMyWorldToSingleMode`,
  refused with `RET_MP_QUIT_MP_INVALID` while the host is entering a scene and for every refusal
  below, as official `onChangeWorldToSingleModeReq` answers them all (`judge::quit_mp`):
  - Alone: official `internalQuitMpMode`, refused while a guest is still arriving
    (`isMpToSingleValid`). `set_mode(Single)`, `WorldDataNotify` with the flag at 0 to the
    world, 051's `on_quit_mp_mode` interrupting every running scene play battle (official
    `BaseScenePlayBattle::onWorldMpModeChangeEvent`) and stopping every gallery of the host's
    scene (official `SceneGalleryComp::onQuitMpMode`),
    `PlayerQuitFromMpNotify { HOST_NO_OTHER_PLAYER }` and `ClientReconnectNotify { QUIT_MP }` to
    the host, then `BackMyWorldRsp`. Nothing closes the session: the client reconnects, its
    session close holds the host (031), and the login rebinds into the now single-player world,
    whose burst carries the flag at 0 (`leave.rs` covers that relogin).
  - With guests: official `checkKickAllPlayer` (`can_kick` per guest, the first refusal wins),
    then each guest is kicked as by `SceneKickPlayerReq` with `KICK_BY_HOST_LOGOUT` (the reason
    official `kickAllPlayer` passes) and the world keeps a pending quit (official
    `quit_mp_begin_time_`, a world resource). When the last guest has left and the host is alone,
    the quit runs as above (official `onWorldPlayerChangeEvent`); a refusal then clears it and
    the world stays multiplayer. Official has no timeout on a pending quit; neither has this.
- `SceneKickPlayerReq { target_uid }` from the host: `judge::can_kick`: caller owns the world,
  target is a present guest, target not entering a scene, target not in a dungeon scene, and no
  reward point still holds the target (`MP_GUEST_HAS_REWARD_REMAINED`, 1229: world-gadget's
  `latest_reserved_time` is not 0), as the official `checkKickPlayer` does.
  `SceneKickPlayerRsp { retcode, target_uid }`;
  `PlayerQuitFromMpNotify { QUIT_REASON_KICK_BY_HOST }` to the target, then
  `SceneKickPlayerNotify { kicker_uid, target_uid }` to the world (official `kickAllPlayer`'s
  order: the quit, then `Scene::kickPlayer`); deferred
  `leave_world(target, Transfer(Own(Return { reason: TeamKick, from: Elsewhere })))`, so the
  target arrives home with `ENTER_REASON_TEAM_KICK` as official `Scene::kickPlayer`'s
  `jumpToScene` does. The same kick sends the guests of a host going single.
- A guest who disconnects is saved at once and held in the host's world for 120 s (031's
  `reconnect_grace`, the official `time_wait_reconnect`), keeping its slot; a login inside the
  hold rebinds there (031). world-scene's `Resume` is the owner's, so the guest's rebind enters
  as an arrival (`admit::rejoin`): its unfinished entry again, else where it stands with reason
  `Login`, else the host's join (`TeamJoin`) when it never entered a scene. After it the guest
  leaves with `GraceExpired`: `Offline`, no transfer, and its next login is `Fresh` and lands in
  its own world.

### Host leaves: dissolve, not migration (human)

The human ruling is "World dissolves, guests go home". The official server never migrates a host:
`PlayerWorld::onLogout` calls `kickAllPlayerOnOwnerLeave`, which sends every guest back to its own
world. This plan does the same.

```rust
/// Called by leave_world before the host is extracted; sends each guest home.
pub fn dissolve(cx: &mut WorldCx, reason: LeaveReason);
```

| Host's reason | Guests get `PlayerQuitFromMpNotify` | Then |
|---|---|---|
| `Logout`, `GraceExpired`, `Kick`, `ForeignWrite`, `Shutdown` | `KICK_BY_HOST_LOGOUT` | `leave_world(guest, Transfer(own))` |
| `Transfer(home)` | `KICK_BY_HOST_ENTER_HOME` | same |
| `Disconnect` | none | the host is saved and held for 120 s (031); guests stay, and `GraceExpired` dissolves the world if the host has not come back |

Official 3.4 sends a logging-out host's guests `BACK_TO_MY_WORLD` (3) and no
`SceneKickPlayerNotify`; this server sends `KICK_BY_HOST_LOGOUT` (4), whose 7.2 text names the
host's logout, as the human kept (11-28-2026; MP-31).

Guests leave first, so their saves and transfers start while the host's world still exists. A
stopping world leaves its owner first, so the dissolve runs before any guest's own leave. On
`Shutdown` the gate's `Fresh` login for each guest goes to another live game, since node never
chooses a draining one; with no other game it closes the session with `TransferFailed` and the
guest logs in again later.

### Home visits (`home.rs`)

075 handles `TryEnterHomeReq` and pushes `EnterHome { uid, owner, target }`; its executor here
runs on the visitor's game (A):

1. Checks on A, in official order (`onTryEnterHomeReq`, `checkEnterHomeAvailability`, then
   `tryEnterHome`): the current avatar in combat (`HOME_IN_COMBAT`), a match not idle
   (`HOME_IN_MATCH`), a dungeon (`HOME_IN_DUNGEON`), a gallery started in a scene of the own world
   (`HOME_ANY_GALLERY_STARTED`), a started mp-blocking sub quest (`HOME_QUEST_BLOCK_HOME`, the
   quest ids in `param_list`), a pending try or a scene move (`HOME_IN_TRY_ENTER_PROCESS`), then
   `owner == uid` or `social::is_friend(uid, owner)` (`NOT_FRIEND`). A guest in co-op is not
   refused; its leave moves it like any transfer. A refusal sends `TryEnterHomeRsp { retcode,
   param_list, target_uid: owner }` with `Outbox::send`; no event is raised. Passing marks the
   player `TryingHome { owner, until }` for official `checkTryEnterInfo`'s 10 s.
2. For the own home, send `TryEnterHomeRsp { retcode: 0, target_uid: owner }` with
   `Outbox::send` (intents carry no `HandlerCtx`) and go to step 5. For a friend's home,
   `runtime::defer` the async check; `TryEnterHomeRsp` waits for its verdict, as the official
   `onServerGetFriendEnterHomeOptionRsp` answers only once the owner's option is known.
3. Async: the owner's facts, read where the owner stands: on A, else `R.node.player.locate` and
   `R.game.{O}.home.owner_facts` on the owner's game O (none while offline). Then
   `R.node.home.locate(owner)`. Hosted on C: `R.game.{C}.home.enter` (`HomeEnterReq`, with the
   requested spot and those facts). Not hosted: start the home on A (`start_home`), then the
   same check locally. For an offline owner, the game that judges reads the owner's stored brief
   from multi (`R.multi.{part}.social.brief.peek`, 036's `PlayerHomeBrief`) once the home is
   started, and sets its `enter_option` on the home's card before judging, as official
   `onServerGetFriendEnterHomeOptionReq` answers the option from the owner's brief; the saved
   home's option stands only when multi holds no home brief or does not answer.
4. On the home's game, `home_judges`, in the official order (`onServerGetFriendEnterHomeOptionRsp`,
   then `tryEnterHome` with `HomeWorld::canTryEnter`):
   - owner offline and no saved home (`LoadHomeRsp.exists` false): `RET_HOME_TARGE_PLAYER_HAS_NO_HOME`;
   - by `home::enter_option`: `REFUSE` refuses with `RET_HOME_HOME_REFUSE_GUEST_ENTER`; `DIRECT`
     allows whether the owner is online or not (an `AllowedGuests` entry on the home world);
     `NEED_CONFIRM` with the owner online needs the owner: locate the owner, then
     `R.game.{O}.mp.apply` with `APPLY_KIND_HOME` and `reply_game_id = C`; the owner gets
     `PlayerApplyEnterHomeNotify` and answers with `PlayerApplyEnterHomeResultReq`; the result
     comes back to C, which records the allowance and publishes the result to A. `NEED_CONFIRM`
     with the owner offline refuses with `RET_HOME_OWNER_OFFLINE`; an owner `locate` reports as
     `PLAYER_PRESENCE_PENDING` counts as offline, as a pending host does for an apply;
   - an allowed visitor then passes 052's `admission(world, visitor, &allowed)`, `allowed` being
     the uids in this home's `AllowedGuests` (full, edit mode, gallery).
   The verdict reaches A as `HomeEnterRsp`: A sends `TryEnterHomeRsp { retcode, target_uid:
   owner }`, retcode 0 when allowed or sent to the owner, else the refusal's retcode
   (`sendTryEnterHomeRsp`); an owner's later answer arrives as `PlayerApplyEnterHomeResultNotify`.
   Asking the owner (`home_apply.rs`), as official `applyEnterOtherHome`,
   `onPlayerApplyEnterHomeNotify`, `onPlayerApplyEnterHomeResultReq` and
   `onPlayerApplyEnterHomeResultNotify`:
   - A puts the visitor's `PlayerApplyEnterHomeNotify` (its `PlayerCard`) in `HomeEnterReq`'s
     `apply_notify`; C keeps a `PendingVisits` entry (the requested spot and A's game id, for
     `apply_ttl`) and sends `mp.apply` (`APPLY_KIND_HOME`) to the owner's game O.
   - O judges on the owner's world, official order without the PS and audit checks: home open
     state 1500 closed `OPEN_STATE_NOT_OPEN`; not a friend, or option `REFUSE`,
     `PLAYER_ENTER_OPTION_REFUSE`; `DIRECT` agrees (`PLAYER_ENTER_OPTION_DIRECT`); under
     `NEED_CONFIRM` a match not idle `HOST_IN_MATCH`, the owner in its own home in edit mode
     `HOST_IN_EDIT_MODE`, else the notify goes to the owner and `HomeApplies` keeps the
     applicant for 10 s in whole seconds (official `getApplyPlayerAppId` compares `getNow`
     seconds, `now <= since + 10`, so an answer counts 10 to 11 s after the apply).
   - O's immediate answer comes back in `MpApplyRsp`: queued, A sends no `TryEnterHomeRsp`
     (official `onServerGetFriendEnterHomeOptionRsp` replies to `NEED_CONFIRM` only from the
     owner's answer) and marks the visitor `ApplyingHome` for 10 s (official `home_apply_timer_`, which only ends the
     wait); agreed, C allows the visitor as for `DIRECT`; refused, A answers `TryEnterHomeRsp`
     9737 (9742 for `PRIOR_CHECK`). Official sends that refusal as a result notify after a
     `TryEnterHomeRsp` 0; here the notify is left out, as `HomeEnterRsp` carries no reason.
   - The owner's `PlayerApplyEnterHomeResultReq` answers `FAIL` past the 10 s or for an unknown
     applicant, else 0, and its result goes to C on `mp.apply_result`. C takes the pending visit
     and, when agreed, reruns `admission` and allows the visitor (a visitor that no longer fits
     becomes a refusal), then hands the result to A. A, only while `ApplyingHome` waits for that
     owner, sends `PlayerApplyEnterHomeResultNotify`; agreed, `visitor_refusal` again, then
     `TryEnterHomeRsp` 0 and the transfer; refused, `TryEnterHomeRsp` 9737 (9742 for
     `PRIOR_CHECK`). Official sends nothing when either 10 s window runs out, which leaves the
     7.2 visitor on "Pending Approval", as the 7.2 owner client's own decline lands about 0.1 s
     past the visitor's window. Beyond official (human, on by default, `[game.coop]
     refuse_home_apply_run_out`): when A's `ApplyingHome` runs out unanswered, A sends
     `PlayerApplyEnterHomeResultNotify { is_agreed: false, reason: SYSTEM_JUDGE }`, then
     `TryEnterHomeRsp` 9737; an answer arriving after it is dropped as before. The timer carries
     the wait's end and fires the refusal only for that wait, so an admin clock set back during
     it still ends it. `SYSTEM_JUDGE`,
     not the owner decline's `PLAYER_JUDGE`, because A's game does not know the owner's
     nickname, which `PLAYER_JUDGE`'s toast names (agent pick). Off, nothing is sent, as
     official.
5. On A, an allowed result: `PlayerApplyEnterHomeResultNotify` (after an owner's confirmation
   only), then `leave_world(visitor, Transfer(home_owner_uid = owner))`. The requested point and
   flags are stored on the home world's allowance and used by 052 at entry.

Home world tasks:

```rust
/// Claims the home in node and loads it; HostedElsewhere names the game that holds it.
pub async fn start_home(env: &RuntimeEnv, owner: Uid) -> Result<WorldHandle, HomeError>;

#[derive(Debug, thiserror::Error)]
pub enum HomeError {
    #[error("home of {owner} is hosted on game {game:?}")]
    HostedElsewhere { owner: Uid, game: ServerId },
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("home blob: {0}")]
    Blob(#[from] EnvelopeError),
    #[error("world: {0}")]
    World(#[from] WorldError),
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct HomeClaim { pub owner: Uid, pub epoch: HomeEpoch, pub version: DataVersion }
```

`start_home`: a per-owner async lock; `R.node.home.claim(owner)` (`GRANTED` with the epoch, or
`HostedElsewhere`); `R.dbgate.home.load(owner)` (absent is a new home, 052 creates defaults);
`directory.get_or_start(WorldKey { Home, owner })`; `decode_home` (015) and `world.run(|cx|
restore_home(...))` (052), and insert
`HomeClaim`. The home saves on 031's cadence as `AggregateKey::Home(owner)` with version
`HomeClaim.version + 1`, and at once when 052 reports the owner's leave (`HomeOwnerLeft`,
a dirty home only). When the home world stops (no player for the server's no-player time,
`idle_unload` for home worlds, 030: the official `home_no_player_destroy_time`, 600 s by default,
checked in `Home::onTimer` against `HomeWorld::getLastHasPlayerTime`), its
`Stopping` step snapshots the home, submits the save, and after the acknowledgement publishes
`R.node.home.release(owner, epoch)` for the epoch the game holds, unless a home world or a later
home save of the owner is still on this game (that save's own ack releases). Node grants every
claim at a new epoch (028), so a release sent before a re-claim never matches it. Node
re-announce includes every `HomeClaim` (028), sent by 031 with its players as
`AnnouncedHomeBody { owner_uid: owner, home_epoch: epoch }`; `version` stays here. This
`HomeClaim` is the game's struct, not 028's `HomeClaim` enum (the claim outcome).

A home node gave to another game after a node restart is unloaded here (028, human): node
publishes `DropHomeNotify { owner_uid, home_epoch }` on `R.game.{id}.home.drop` when another
game's re-announce wins it, and this game's own re-announce reply lists it in
`conflicting_homes`. `CoopService` subscribes to the topic and 031 hands it the reply's list.
Either way, a home world whose `HomeClaim` names that owner (and, for the notify, that epoch) is
unloaded at once rather than after the no-player time; a notify naming another epoch or a home
not hosted here is ignored at `debug!`. The unload sends no `R.node.home.release`, since node's
entry now names the winning game. Under the owner's home lock, the home world drops its
`HomeClaim` first, so neither its stop nor an owner's leave saves it (open question 1: the
winner's copy from dbgate is the one node vouches for, and changes since the loser's last save
are lost); every player inside quits the home as a `BackMyWorldReq` does (`leave_home`: the quit
notify `BACK_TO_MY_WORLD`, then `leave_world(Transfer(own))`, open question 2), keeping its
session, and a leave whose snapshot fails goes unsaved as a stop's does rather than staying to
be kicked; the home's allowances, arrivals and pending owner answers go too, so a visitor that
reaches it before the shutdown falls back to its own world; the claim is forgotten in
`HomeHosts` without a release, and the world shuts down. This covers a live home only. A drop
that arrives after an idle home was unlisted for its stop is ignored, and that stop's save and
its release (naming the old epoch, which node ignores) still go out; a save the timer or an
owner's leave queued before the drop is not withdrawn either, since the save queue cannot take
back a job in flight. Either can reach dbgate after the winner loaded the home, whose next save
then meets a newer row (`Foreign`).

Leaving a home: `BackMyWorldReq` in a home world or a waypoint teleport to a big-world scene is
`PlayerQuitFromHomeNotify { QUIT_REASON_BACK_TO_MY_WORLD }` then `leave_world(Transfer(own))`.
A kick is 052's `HomeKickPlayerReq`, which sends `PlayerQuitFromHomeNotify { KICK_BY_HOST }` and
raises `HomeVisitorKicked { owner, uid }`; this plan routes that event to a deferred
`leave_world(uid, Transfer(own))`.

Owner logout, as the official home does: the home world keeps its visitors. When the owner
leaves its own home world, by logout or any other move, the official `HomeWorld::playerLeave`
calls `Home::onOwnerPlayerLeave`, which only ends edit mode and refreshes the owner's home
snapshot and nickname; nothing kicks the visitors, and an owner who logs out elsewhere does not
touch the home at all. So the owner's `Leaving` (031) does nothing to the home here: when the
owner was in the home, the home world's own leave runs 052's owner-leave step (edit mode off,
snapshot), and the visitors stay until they leave or are kicked. The home world stops only
after it has had no player for the no-player time, never on the owner's logout. 052 and 075
follow this rule.

### Failure and rollback

| Step | Failure | What happens |
|---|---|---|
| apply | host offline, unreachable, or broker error | result refused (`CANNOT_ENTER_MP` or `SYSTEM_JUDGE`), `Applying` removed |
| judge | host refuses or does not answer within `apply_ttl` | result refused with the reason |
| result | guest no longer eligible | notify sent with `is_agreed = false`; host's allowance expires |
| save | transient dbgate errors | retried by 031; past `transfer_timeout` the session closes with `TransferFailed`; the save-wait entry keeps the data |
| save | foreign write | session closed with `ServerKick` (031) |
| gate | node refuses (`TARGET_OFFLINE`, `NO_GAME_SERVER`, or still refused at the 30 s deadline) | session closed with `TransferFailed`; the next login is `Fresh` |
| target | host gone, leaving or alone in a dungeon, allowance missing or expired, world full | `Fallback`: own world on the target server and `JoinPlayerFailNotify` (`RET_MP_OWNER_NOT_ENTER`, `RET_MP_PLAYER_NOT_ALLOW_ENTER`, `RET_MP_WORLD_IS_FULL`, `RET_MP_PLAYER_IN_DUNGEON`, `RET_MP_TARGET_ENTERING_OTHER`) |
| target | load or restore fails | 031's `RET_LOGIN_INIT_FAIL` and close; data stays in save-wait or dbgate |
| target | home hosted elsewhere, home full or in edit mode | own world on the target server and `JoinHomeWorldFailNotify { target_uid, retcode }` |
| any | target game dies after the handoff | the gate disconnects the client; the guest's data is saved; the next login is `Fresh` |

No step can lose the player's data: the first step that changes ownership is the save, and nothing
after it runs until dbgate has acknowledged it.

### Mixed client versions

Nothing in this plan depends on the client version. The game is version-blind; the gate
re-encodes every message per receiver, re-encodes invoke payloads embedded in them and shifts
entity ids to the receiver's layout (013, 027, 003). An invoke entry the base schema has no
mapping for reaches only receivers on the version it came from (007).
The official server refused co-op between data versions (`REASON_DATA_VERSION_NOT_LATEST`); the
human decision allows mixed worlds, so this plan never refuses on version (agent applies the
decision). A message a receiver's version does not have is dropped for that receiver at the gate.

### Errors

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal(pub Retcode);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judgement {
    Refuse(u32),        // PlayerApplyEnterMpResultNotify.Reason value
    Accept,
    AskHost,
}
```

### Multiplayer availability (`availability.rs`)

Official `PlayerMpComp` keeps `mp_mode_availability_`, the retcode of
`Player::checkMpModeAvailability`, and sends it as player prop `PROP_IS_MP_MODE_AVAILABLE`
(10018) = (retcode == 0). The 7.2 client greys out the Paimon menu's Co-Op Mode button while the
prop reads 0 and sends nothing on a click, so a server that never sends it shuts co-op off.

- The check stays `judge::mp_mode_available`, now `Result<(), MpRefusal>` with
  `MpRefusal { retcode, params }`, official's `pair<retcode, param_list>`. Official walks the
  components by type id (Avatar 2, Quest 4, Dungeon 8, Scene 9, Activity 24) and the first
  refusal wins, so the quest check runs before the dungeon's; a scene check added later goes
  after the dungeon's. Built besides the dungeon part: official
  `PlayerQuestComp::checkMpModeAvailability`, `RET_MP_QUEST_BLOCK_MP` (1206) with the set's quest
  ids while `mp_block_quest_set_` is not empty. Official adds a sub quest to the set in
  `Quest::onStart` and in `emplaceQuest` (a loaded `UNFINISHED` one) when its row has
  `isMpBlock`, and drops it on finish, fail and remove, so the set is the live sub quests in
  `Unfinished` whose `SubQuestRow.is_mp_block` is set; it is read from 058's `QuestBook` (ordered
  by id, as official's `std::set`), not kept twice. The GM bypass (`is_gm_talk_open` with GM value
  12) is not built. The dungeon part answers `RET_MP_ENTER_MAIN_PLAYER_IN_PLOT` (1217) in a plot or
  dreamland dungeon and `RET_MP_PLAYER_IN_DUNGEON` (1236) in an `isBanMpModeDungeon` one, each
  with the dungeon id.
- `GetPlayerMpModeAvailabilityReq` answers official `onGetPlayerMpModeAvailabilityReq`: a refusal
  of `mp_mode_available` as `mp_ret` with its `param_list`, else `RET_SUCC` with no params, and
  nothing else: a host with guests, a guest in another world or a player in a fight dungeon reads
  0, as the prop does. `PlayerApplyEnterMpReq` refuses on the check's retcode where official `onPlayerApplyEnterMpReq`
  does, inside `guest_can_apply` after the self check, and the host's `host_takes_guests` refuses
  on it with 1204 as official `checkMyWorldEnterable` does.
- The store is player-core's `PlayerProps` entry for `IsMpModeAvailable` (a `Basic` prop), so
  `prop` and the console read it. It is saved with the props; every login overwrites it.
- Login: a login burst hook at `RANK_MP` (1200, official `PlayerMpComp` is the 12th component,
  after `PlayerBoredComp`) computes it, writes it without queuing a notify and sends one
  `PlayerPropNotify` carrying 10018 whatever the old value, as official `notifyAllData` does.
  Player-core gains `set_prop_and_notify` for this. Official sends 10017 and 10024 in the same
  hook; 10017 already rides in `PlayerDataNotify`, 10024 is not built.
- Refresh (official `refreshMpModeAvailability`): recompute and `set_prop`, whose settle-time
  `PlayerPropNotify` goes out only when the value flips. It waits for the login send (a runtime
  `Sent` marker): before it the stored value is the saved one, and official starts it at 0
  (available) on every load, so a refresh during login must not send a flip from the save.
  Called from one react system on a changed `ScenePresence` (official `beginEnterScene`;
  `postEnterScene` refreshes again with nothing new to read here) or a changed `QuestBook`
  (official `acceptQuest`, `finishQuest`, `failQuest`, `removeQuest`, `refreshQuestComp`); not on
  058's quest events, since a removed or rolled back sub quest raises none. Not wired, as
  nothing they read exists here: `onMpUpdateTimer` (it catches the MP block's end time), the avatar
  team unlock, the GM quest command, the gallery start and the music game.
- The social brief (066) keeps computing `mp_mode_available` at each publish and republishes on
  the prop's `PropChanged`, instead of its own scene watch and `LastPublished.mp_available`.

Tests (`availability.rs`, on the co-op test world): `the_login_burst_sends_mp_mode_available`,
`a_plot_dungeon_flips_mp_mode_off_and_leaving_flips_it_back`,
`an_unchanged_availability_sends_no_notify`, `nothing_is_sent_before_the_login_burst`,
`a_quest_dropped_from_the_book_without_an_event_flips_mp_mode_back`; `judge.rs`:
`a_started_mp_block_quest_makes_mp_mode_unavailable` (the blocking ids),
`a_plot_dreamland_or_banned_dungeon_makes_mp_mode_unavailable` (retcode and dungeon id),
`applying_from_a_plot_dungeon_is_refused_as_mp_mode_unavailable`; `apply.rs`:
`the_availability_probe_answers_the_refusal_with_its_params`. In-game (`coop/INDEX.md`): the
Co-Op Mode button after a fresh login, and inside and after a story domain.

### Mp play host requests and the PlayStation pair

`MpPlayOwnerCheckReq` and `MpPlayOwnerStartInviteReq` (human, 009 open question 5: "Recover all
four now") are feature-match's (071, FEA-215), which answers them as official 3.4: `mp_play_id`
and `is_skip_match` echoed, `RET_MP_PLAY_NOT_ACTIVE` (1219) naming the requester while it holds
no open mp play. The co-op plugin registers neither; a second handler fails the build.

`PSPlayerApplyEnterMpReq` and `PlayerSetOnlyMPWithPSPlayerReq` (`playstation.rs`) answer on base
commands 1991 and 1992 alone: the 7.2 client builds neither (009 open question 5). Official
answers both with `RET_MP_NOT_PS_PLAYER` (1218) for every non-PlayStation player, the target id or
the flag echoed first. The PSN platform path (`LoginPlatform` types 4 and 8) is not built, so
every player is answered as official answers a non-PSN one.

### Searching and listing online players (`search.rs`, `multi/mp.rs`)

The 7.2 co-op screen (Paimon menu) sends `GetWorldMpInfoReq` (3966) from its setup,
`GetOnlinePlayerListReq` (22361) from its refresh and `GetOnlinePlayerInfoReq` (22360) to search
a UID; the ids are 009's client recovery. Official 3.4 answers the two player requests from
multiserver's `mp_player_map`, filled by each game's `UpdateMpStatusNotify`
(`PlayerMiscHandler::onGetOnlinePlayerInfoReq` and `onGetOnlinePlayerListReq`, multiserver's
`onGetPlayerMpStatusInfoReq` and `onGetPlayerMpStatusListReq`). Here that map is 037's co-op
directory, `mp.status.get` and `mp.status.list`, and this plan publishes to it.

The publish, `multi/mp.rs`, as 037 states it:

```rust
/// Runtime only: what this player's listing last said; present only while it is listed.
#[derive(Component)]
struct LastListing(MpListingBin);

/// Runtime only: `NO_ENTER` left the last listing up unrefreshed, so the next pass republishes.
#[derive(Component)]
struct Held;

/// Runtime only: a rebind reruns the `Login` hooks, which must not start a second refresh.
#[derive(Component)]
struct RefreshTimer;

/// Runtime only: the world's last mp status publish, which the next one waits for.
#[derive(Resource, Default)]
struct LastPublish(Option<oneshot::Receiver<()>>);

/// Runtime only: the session's login epoch and the last status sequence stamped under it.
#[derive(Component, Default)]
struct StatusVersion { login_epoch: u64, sequence: u64 }

/// From the login and a rebind, before their `Login` hooks; only a newer epoch restarts the count.
pub(crate) fn begin_session(world: &mut World, player: Entity, epoch: LoginEpoch);

/// What official `updateMpPlayerInfo` leaves on the directory for a player.
enum Verdict {
    List(MpListingBin),
    /// `MP_PLAYER_NOT_ENTERABLE`: official sends nothing, so the last listing stays up.
    Hold,
    Unlist,
}

/// `enterable`, then the card: from `PlayerCard`, the owner's guests and 066's blacklist.
fn verdict(world: &World, player: Entity) -> Verdict;

/// Official `checkMpSceneEnterable` in its order, as far as this server holds the facts.
fn enterable(world: &World, player: Entity) -> Result<(), Retcode>;

/// The version a leave unlists `player` at, `None` when unlisted; read before the extract.
pub(crate) fn unlisting(world: &mut World, player: Entity) -> Option<MpStatusVersion>;

/// Every reason unlists: a transfer's target never lists a guest, nor anyone in a home.
pub(crate) fn on_leave(world: &mut World, uid: Uid, version: MpStatusVersion);
```

- The card gives nickname, level, world level, the head image (`head_avatar_id`,
  `head_costume_id`, and `head_picture_id`, a new `MpListingBin` field 13 for the 7.x profile
  picture), name card, signature and the mp setting (`NO_ENTER` to `REFUSE`, `ENTER_FREELY` to
  `FREE`, `ENTER_AFTER_APPLY` to `ASK`; `REFUSE` never goes out, since `NO_ENTER` holds). Only
  the world's owner is listed; it lists the other players as `guests` (sorted) and `host_uid`
  stays 0. The blacklist is 066's `cache::blacklist`, sorted, empty without `feature-social`.
- Published at login, at the end of every react pass in which it differs from `LastListing`
  (setting, role, level or profile changed) or follows a hold, and every 60 s from a repeating
  wall timer the player owns, started once per player (`RefreshTimer`; a rebind reruns the
  `Login` hooks). Login and the timer publish only a `List` verdict, as official
  `onMpUpdateTimer` refreshes only a passing player.
  Region subjects go to partition 0 through `ServerCalls::request_region` and `publish_region`.
- Each world sends its mp statuses in order: every publish waits for the one before it
  (`LastPublish`). Multi serves the update and remove topics on separate tasks, so that order
  holds per topic only. Every update and remove carries `MpStatusVersion` (037 open question 1,
  human answer "Per-uid version"): the session's login epoch from `LoginInput`, then a sequence the
  player's `StatusVersion` counts up from 1 per publish or removal. A login or transfer arrival
  starts it (`begin_session` in `enter_world`), and a rebind restarts it only at a strictly newer
  epoch, so the count never goes back within one epoch nor to an older one. Multi drops an update
  older than the last version it saw for the uid, so an update still in flight no longer relists a
  player after its removal, and an update from a transfer's source world, at the old epoch, no
  longer lands over the target world's publishes.
- `RemoveMpStatusNotify` from `save::leave` once the leave goes ahead (an aborted, re-entered leave
  sends nothing; a kick, a held or failed extract and a foreign write still unlist), for a player
  that was listed, a transfer included: only an owner is listed, and the world it moves to lists it
  neither as a guest nor at home (1215 usually unlists it first on a move to another owner's
  world, but no react pass need run before the extract). The leave stamps the removal's version
  (`unlisting`) before the extract despawns the player. Not from a
  `Leaving` hook: world-scene's hook strips `LeavingWorld` before later hooks run, and an aborted
  leave keeps the player, so nothing goes out until the leave is certain.
- Official lists a player only while `PlayerMpComp::checkMpSceneEnterable(0)` passes
  (`updateMpPlayerInfo`, also run from a 10 s timer), and sends `DelMpStatusNotify` when it stops
  passing, except for `MP_PLAYER_NOT_ENTERABLE` (1205, setting `NO_ENTER`), which keeps the last
  listing and stops refreshing it. `enterable` runs official's checks in order: a current
  (`ScenePresence`) or destination (`Entering`) scene whose `SceneExcelConfigData.mpType` is
  `SCENE_MP_SINGLE_PLAYER_SINGLE_MODE` (1248, `MP_OWNER_IN_SINGLE_SCENE`; scene 1068 in 7.2,
  `SceneRow.mp_type`); neither a current nor a destination scene (-1); with world-play, a hide and
  seek or char amusement multistage play in the current scene, else the spawned destination
  (1240, `MP_IS_IN_MULTISTAGE`: official asks each play with uid 0, which no play's team holds,
  and the mechanicus play never refuses); then
  `checkMyWorldEnterable`: a world that is not a big world (-1, official's scene without a player
  world), a player that does not own
  the world (-1, every guest), an operator mp block's end still ahead (1226, `MP_IS_BLOCK`,
  official's place right after the owner check), `OPEN_STATE_MULTIPLAYER` not open (1223), `mp_mode_available` failing
  (1204), `NO_ENTER` (1205), a full world (1208, `MAX_WORLD_PLAYERS` present), a player held for
  reconnect with no session (1210, `MP_PLAYER_DISCONNECTED`: the seam's runtime `Disconnected` marker,
  set by `mp::on_detach` where `save` detaches the session for the hold and cleared by the rebind's
  `Login` hook, so the owner leaves the directory at the disconnect, not when the grace ends, and
  is listed again at the rebind), an owner leaving for
  a world someone else owns (`LeavingWorld` with the `CrossWorldTransfer` destination owner kept as
  `LeavingFor`, 1215: official's destination scene owned by someone else, so a move to the owner's
  own home keeps the listing), a draft invite out (`ActiveInvite`, 1235, `MP_HAS_ACTIVE_DRAFT`),
  a dungeon while the world is in single mode (1236) and, with world-play, a gallery running or
  preparing in any scene of the world (1233, `MP_CUR_WORLD_NOT_ENTERABLE`, official
  `isForbidOtherPlayerEnter`). Any failure
  but 1205 removes the listing in the react pass where it starts and republishes when it passes
  again. 1205 keeps a listing that is up (`Held`): it is not refreshed, so multi drops it after
  180 s, a later failure of any other check sends nothing either (official acts only when
  enterable flips), and the first pass that passes again republishes it even when unchanged, as
  official's edge does. A player who logs in with `NO_ENTER`
  is never listed.
- A battle with a direct type (1227, `MP_ENTER_MAIN_PLAYER_IN_MP_PLAY`, official
  `checkHasBattleWithDirectType`), after the leaving check (1215) and before the active draft
  (1235): 051's direct scene play battle, in any state but `None`, on the owner's main world
  scene.
- Off, no fact on this server for them: the gallery transfer awaiter (1233, official
  `isForbidPlayerEnterBySceneTransferAwaiter`, which only the island party galleries set), the
  transfer guard (1251). Each waits on a feature this server lacks (Progress 11-26): island party
  galleries and a play that starts a transfer guard. 1212 (the owner missing from its own world) cannot fail here.

The handlers, `search.rs`, both `on_notify`, answered once multi replies; a requester under an
operator mp block is answered `MP_IS_BLOCK` (1226) with the end time in `param` at once, before
any other check, as official:

- `GetOnlinePlayerInfoReq`, the target in official order: a `psn_id` answers `PSN_ID_NOT_FOUND`
  (7036; the directory holds no PSN ids, and official answers the same for a blank one); an
  `online_id` answers `ONLINE_ID_NOT_FOUND` (28) when blank after trimming spaces, else
  `ONLINE_ID_NOT_EXISTS` (7023; no online ids either); a `target_uid` of 0 answers
  `UID_NOT_EXIST` (2001); no id at all answers `FAIL`. Then `mp.status.get`: an unlisted uid
  answers `PLAYER_NOT_ONLINE` (140) with `target_uid` set, a listed one its card.
- `GetOnlinePlayerListReq`: `mp.status.list { viewer, blacklist }` (the viewer's own blacklist),
  one card per listing. Official `onGetPlayerMpStatusListRsp` drops only the viewer and the uids
  in the viewer's blacklist after multi answers; a host that blacklists the viewer stays listed,
  and its card's `blacklist_uid_list` lets the client refuse. Multi's `joinable` drops the same
  two and nothing else; refusing players, guests and full worlds are never listed (above).
- A card is `OnlinePlayerInfo` from a listing: the profile fields, `blacklist_uid_list`, and
  `cur_player_num_in_world` from the role (1 alone, 1 plus the guests as host). The guest branch
  (1 plus the host's guests from `GetMpStatusRsp.host`, 0 when that host is unlisted) is
  unreachable now: the game lists no guest, so a guest's uid answers `PLAYER_NOT_ONLINE`.
- Multi unreachable or failing answers `FAIL` (official's initial retcode), logged on a
  power-of-two throttle.
- Not built: `FEATURE_CLOSED` (142, no feature switch),
  and official's `FAIL` for a requester missing from the directory (a requester alone in a
  dungeon is unlisted here and still gets the list).

`GetWorldMpInfoReq` (3966), `on_request` in `search.rs`, as official
`PlayerSceneComp::onGetWorldMpInfoReq`: `is_in_mp_mode` from `WorldState.mode` (`Multi`), and
`quit_mp_valid_time` only in co-op with more than one player, where official answers
`getQuitMpValidTime`: for the host in its own world, the latest time a reward point still holds
one of its guests (unix seconds), else 0. Official also answers 0 during a scene play or co-op
play battle, which this server does not model. Official reads the player's own world; here it is the
world the player is in, since a guest's own world is not loaded while it visits.

`GetPlayerMpModeAvailabilityReq` (3902) keeps `apply.rs`'s handler; its rework waits on
`fix/game-mp-mode-available` (open task below).

Tests: `search.rs` (`a_zero_target_uid_answers_uid_not_exist`,
`a_blank_online_id_answers_online_id_not_found`, `an_online_id_answers_online_id_not_exists`,
`a_psn_id_answers_psn_id_not_found`, `no_player_id_answers_fail`, `a_target_uid_is_searched`,
`an_unlisted_target_answers_player_not_online`, `an_unreachable_multi_answers_fail`,
`a_listed_target_answers_its_card`, `a_card_carries_the_listing_profile`,
`a_cards_world_count_follows_the_role`, `the_list_answers_one_card_per_listing`,
`the_world_info_answers_whether_the_world_is_in_co_op`), `multi/mp.rs`
(`a_solo_owner_is_listed_with_its_card`,
`the_owner_lists_its_guests_and_a_guest_is_unlisted_whatever_its_setting`,
`a_changed_listing_replaces_the_last_one`,
`no_enter_holds_the_last_listing_until_the_player_opens_again`,
`a_held_listing_stays_up_when_an_earlier_check_fails_too`,
`a_player_logging_in_with_no_enter_is_never_listed`,
`a_full_world_unlists_its_host_unless_no_enter_holds_it_first`, `a_player_in_no_scene_is_unlisted`,
`an_owner_with_a_draft_invite_out_is_unlisted_until_it_settles`,
`a_disconnected_owner_is_unlisted_until_it_logs_in_again`,
`no_enter_keeps_a_disconnected_owners_listing_held`,
`an_owner_leaving_for_another_world_is_unlisted`,
`an_owner_leaving_for_its_own_home_stays_listed`,
`co_op_unavailable_unlists_a_player_before_its_dungeon_counts`,
`a_host_alone_in_a_dungeon_is_unlisted_until_it_leaves`, `a_dungeon_in_co_op_keeps_the_listing`,
`a_player_without_co_op_unlocked_is_unlisted_until_it_unlocks`,
`a_second_login_keeps_the_one_refresh_timer`, `a_publish_waits_for_the_one_before_it`, and on the
in-process broker `a_logout_takes_the_player_off_the_directory`,
`a_host_disconnect_takes_it_off_the_directory_before_the_hold_ends`,
`a_host_entering_a_dungeon_alone_leaves_the_directory` and
`a_guest_moving_to_the_host_leaves_the_directory`),
multi's `mp.rs` (`the_head_picture_survives_the_bin`,
`joinable_drops_only_the_viewer_and_the_viewers_blacklist`). The client's screens are in-game
checks.

### Transfer guard (world-scene `transfer_guard.rs`)

Official 3.4 `SceneTransferGuardComp`: a play holds a world scene for the players it moves in.

```rust
/// Official `TransferGuardParam`, the fields its coin collect caller sets.
pub struct GuardParam { pub points: BTreeMap<Uid, (Vec3, Vec3)>, pub entered: BTreeSet<Uid>,
    pub allowed: Vec<TransferReason>, pub duration: Duration }
#[derive(Component)] pub struct TransferGuard { .. }   // on the scene entity while it runs
pub fn start_guard(world: &mut World, scene: Entity, param: GuardParam) -> Result<(), GuardRefused>;
pub fn attach_guard(world: &mut World, scene: Entity) -> Result<(), GuardRefused>;
pub fn stop_guard(world: &mut World, scene: Entity);
pub fn guard_refuses_jump(world: &World, player: Entity, reason: TransferReason) -> bool;
pub fn guard_refuses_entry(world: &World, player: Entity, scene_id: SceneId, reason: TransferReason)
    -> bool;
pub fn guard_unlists(world: &World, scene: Entity) -> bool;
pub struct TransferGuardKick { pub uid: Uid }   // event; the game kicks with `KICK_BY_PLAY`
```

- `start_guard` refuses a non big world scene, a running guard, more than four points, points
  without the scene owner, and an `entered` set outside the points (`checkCanStartTransferGuard`,
  `checkTransferGuardParam`). A zero duration is official's 60 s.
- Each second (`onTimer`): every player in the scene that is neither the owner nor guarded is
  kicked; an unattached guard past its timeout stops.
- A guarded player's finished transfer into the scene joins `entered`; its leave drops it
  (`onPlayerPostEnterScene`, `onPlayerLeaveScene`).
- `begin_transfer` refuses a guarded player's jump with `CUR_PLAY_CANNOT_TRANSFER` (529) unless the
  reason is in official's white set (login, GM, revival, team kick, join and back, host from single
  to mp, gallery back) or the guard allows it (`checkJumpToSceneValid`). Official asks both the
  destination scene's guard (`guard_refuses_entry`, so a guarded player not yet in it) and the
  current scene's (`guard_refuses_jump`).
- The listing reads `guard_unlists` on the owner's play scene after 1240:
  `MP_IS_NOT_IN_TRANSFER_GUARD` (1251), official's `checkMpSceneEnterable` for uid 0.
- Tests: world-scene's guard start refusals, timeout, kick, enter and leave, jump and entry
  refusal; game's listing.
- Not built, no caller here: official's transfer on start, stop and timeout, the match punish,
  the relogin and reborn guard points and the enter callback. Its only caller,
  `CoinCollectActivity::startCoinCollectTransferGuard` from a coin collect draft, is unreachable on
  7.2: the coin collect play's prepare, skill choice, stage preparation and interrupt have no 7.2
  command (009 12-03), so that play stays unbuilt and a 7.2 server never starts a guard.

## Persistence

None of its own. The guest's state moves only through 031's save (021 role rules), the home through
the home aggregate (015, 052). `ApplyBook`, `AllowedGuests`, `Applying` and `HomeClaim` are
runtime only; an apply in flight is lost on a crash and the client times out.

## Events and intents

- Publishes `PlayerJoinedWorld` and `PlayerLeftWorld` (mechanism 1, on the host's world; its own
  subscriber calls 071's `on_member_joined` and `on_member_left`).
- Executes intents `EnterHome` (075), `SetWorldMpMode`, `PreApproveGuests` and `JoinHostWorld`
  (071's types) as
  game-crate executors (mechanism 2); consumes 052's `HomeVisitorKicked` and 041's
  `CrossWorldTransfer`.
- Leaving and async work go through `runtime::defer` (030 addition).
- Reads facts through other plans' functions on `&World` (054, 066, 071, 041, 052), the transaction
  style of 032 mechanism 5 without a pay step.

## Packets

Handled (`on_request` unless noted): `PlayerApplyEnterMpReq`, `PlayerApplyEnterMpResultReq`,
`JoinPlayerSceneReq` (answered 0, nothing else), `GetPlayerMpModeAvailabilityReq`
(`mp_mode_available`'s refusal with its params and nothing else), `BackMyWorldReq`,
`ChangeWorldToSingleModeReq`, `SceneKickPlayerReq`, `PlayerApplyEnterHomeResultReq`,
`PlayerChatReq`. `TryEnterHomeReq` is 075's and `HomeKickPlayerReq` 052's; this plan executes the
`EnterHome` intent and the `GetPlayerMpModeAvailabilityReq` (runs `guest_can_apply` without a
target), `BackMyWorldReq`, `SceneKickPlayerReq`, `PlayerApplyEnterHomeResultReq`,
`GetWorldMpInfoReq`, and with `on_notify`, answered after multi, `GetOnlinePlayerInfoReq` and
`GetOnlinePlayerListReq`. `TryEnterHomeReq` is 075's and `HomeKickPlayerReq` 052's; this plan
executes the `EnterHome` intent and the `HomeVisitorKicked` event they produce.

Sent: `PlayerApplyEnterMpRsp`, `PlayerApplyEnterMpNotify` (from the payload),
`PlayerApplyEnterMpResultRsp`, `PlayerApplyEnterMpResultNotify`, `PlayerQuitFromMpNotify`,
`SceneKickPlayerRsp`, `SceneKickPlayerNotify`, `BackMyWorldRsp`, `ChangeWorldToSingleModeRsp`,
`TryEnterHomeRsp`,
`PlayerApplyEnterHomeNotify`, `PlayerApplyEnterHomeResultRsp`, `PlayerApplyEnterHomeResultNotify`,
`PlayerQuitFromHomeNotify` (back to own world, kick), `WorldDataNotify` (the multiplayer flag
on a mode switch), `PlayerPreEnterMpNotify` (`STATE_START` at each guest's arrival, to the
players already there; `STATE_TIMEOUT` to the others 300 s after an arrival no world enter took) and `WorldPlayerInfoNotify` (each guest's world enter, to everyone), `PlayerChatNotify`
(the world chat's enter and leave lines, and each typed line), `PlayerChatRsp`,
`PlayerChatCDNotify` (a sender's flood cooldown), `ClientReconnectNotify` (the host's quit from
multiplayer); `JoinPlayerFailNotify` and
`JoinHomeWorldFailNotify` through 031.

Orderings: on the host, each arrival's `PlayerPreEnterMpNotify`; at the guest's
`SceneInitFinishReq`, world-scene's `join_scene` places the guest's field and cuts the fields
already in that scene (041's `resize_fields`, the cut avatars disappearing) before its `joined`
hook announces the guest: `WorldPlayerInfoNotify` and the guest's own chat enter line, then the
first guest's `WorldDataNotify` and the host's in-place re-entry; the others' enter line at the
guest's `EnterSceneDoneReq`, or a recipient's own when it is mid-entry then; an unentered slot's
`PlayerPreEnterMpNotify` `STATE_TIMEOUT` before the deferred leave of a guest still there; the host's quit from multiplayer sends `WorldDataNotify`, `PlayerQuitFromMpNotify` and
`ClientReconnectNotify` before `BackMyWorldRsp`; a leave's `WorldPlayerInfoNotify` before its
`SceneTeamUpdateNotify` and chat leave line; the guest gets `PlayerApplyEnterMpRsp` before any result notify; a
friend's `TryEnterHomeRsp` after the home's verdict; the result notify
before the transfer starts; `PlayerQuitFromMpNotify` before the source server's session transfer,
so the client shows the reason before its loading screen; `BackMyWorldRsp` before
`PlayerQuitFromMpNotify` (response first, then the leave runs deferred, after the flush).

## Data

None directly. The multiplayer and home open state ids are read by 054 from
`OpenStateConfigData`, which exists for 7.2. The world chat's limits are the 7.2 client's
`CONST_VALUE_MP_CHAT_PARAM` row (`ConstValueExcelConfigData`), kept as constants a pack test pins.

## Tests

Unit tests:

- `judge.rs`: `applying_to_yourself_is_refused`, `applying_from_a_dungeon_is_refused`,
  `applying_with_a_guest_in_your_world_is_refused`, `a_second_apply_in_flight_is_refused`,
  `a_full_world_refuses_only_an_enter_freely_host_with_allow_enter_player_full`,
  `a_host_who_blocks_the_applicant_refuses_with_blacklist`,
  `a_player_in_the_hosts_world_who_blocks_the_applicant_refuses_it`,
  `an_applicant_whose_card_blocks_anyone_in_the_world_is_refused`,
  `the_blacklist_refuses_after_the_host_lookup_and_before_the_scene_and_slots`,
  `applying_to_a_player_you_block_is_refused_after_the_self_check`,
  `applying_to_a_player_you_block_is_refused_after_the_open_state_check`,
  `a_no_enter_host_refuses_a_blocked_applicant_with_blacklist`,
  `enter_freely_accepts_and_every_other_setting_asks_the_host`,
  `a_host_in_a_match_refuses_with_host_in_match_before_the_full_world_and_its_setting`,
  `a_host_above_the_cards_world_level_refuses_after_the_scene_and_before_the_match`,
  `the_host_cannot_be_kicked`, `a_guest_entering_a_scene_cannot_be_kicked`.
- `apply.rs` (two worlds, in-process broker, paused time):
  `an_apply_reaches_the_host_as_an_apply_notify`, `a_no_enter_host_is_asked_like_an_after_apply_one`,
  `a_repeat_apply_after_the_window_asks_the_host_again`,
  `an_unanswered_apply_expires_with_system_judge`, `an_agreed_guests_join_request_is_answered_then_moves_it`,
  `a_result_after_the_applying_window_still_reaches_the_guest`,
  `the_applying_window_blocks_a_second_apply_for_ten_seconds`,
  `a_pending_host_is_refused_like_an_absent_one`,
  `an_agreed_result_for_an_ineligible_guest_becomes_a_refusal`,
  `a_declined_result_for_a_guest_already_in_co_op_says_it_cannot_enter_mp`,
  `only_a_transfer_unavailable_mp_mode_or_co_op_stops_an_applicants_result`,
  `an_apply_forwards_the_applicants_blacklist_on_its_card`,
  `an_agreed_result_admits_a_guest_who_blocked_the_host_after_applying`.
- `admit.rs`: `coop_reason_maps_joins_to_team_join_and_returns_to_team_back`,
  `coop_reason_uses_enter_home_and_exit_home_for_homes`,
  `a_host_target_arrives_at_the_hosts_position`, `an_allowed_guest_is_admitted_once`,
  `the_allowance_expires_after_the_enter_ttl`,
  `two_guests_for_the_last_slot_admit_only_one`, `a_missing_host_falls_back_to_the_own_world`,
  `the_allowance_is_valid_for_sixty_seconds`,
  `a_transfer_to_the_own_uid_is_the_own_world_as_owner`, `a_home_target_is_always_a_guest_role`.
- `leave.rs`: `dissolve_sends_every_guest_home_before_the_host_leaves`,
  `a_host_disconnect_keeps_the_guests_for_the_120_s_hold`,
  `a_disconnected_guest_keeps_its_slot_for_the_120_s_hold`,
  `a_guest_gone_before_its_world_enter_raises_no_leave_and_times_out_after_300_s`,
  `a_guest_still_unentered_after_300_s_times_out_and_leaves_without_a_leave_line`,
  `a_guest_arriving_again_gets_a_fresh_300_s_slot`,
  `entering_home_as_host_dissolves_with_enter_home_reason`,
  `back_my_world_responds_before_the_quit_notify`.
- `home.rs`: `a_kicked_visitor_is_sent_to_its_own_world`,
  `the_owners_logout_keeps_every_home_visitor`, `a_full_home_refuses_through_admission`,
  `a_direct_home_admits_a_friend_while_the_owner_is_offline`,
  `a_refusing_home_answers_home_refuse_guest_enter`,
  `need_confirm_with_the_owner_offline_answers_home_owner_offline`,
  `an_offline_owner_without_a_saved_home_answers_has_no_home`,
  `a_friends_try_enter_home_rsp_waits_for_the_verdict`,
  `a_refusal_on_the_visitors_game_sends_try_enter_home_rsp_then_raises_enter_home_failed`,
  `admission_gets_the_homes_allowed_guests`,
  `a_home_claimed_elsewhere_is_entered_there`,
  `a_stopping_home_saves_before_releasing_its_claim`,
  `an_empty_home_stops_only_after_the_no_player_time`,
  `a_cross_world_transfer_into_the_own_home_takes_the_home_path`,
  `a_cross_world_transfer_into_a_strangers_world_is_refused`,
  `a_home_drop_naming_another_epoch_is_ignored`,
  `a_dropped_home_with_this_epoch_is_unloaded_without_a_save_or_a_release`,
  `a_home_lost_in_the_reannounce_reply_is_unloaded_without_a_save`,
  `a_home_drop_naming_another_epoch_leaves_the_home_running`,
  `everyone_in_a_dropped_home_goes_back_to_its_own_world_even_when_dropped_twice`,
  `a_visitor_allowed_into_a_home_as_it_is_dropped_is_turned_back`,
  `a_visitor_whose_owner_never_answers_is_refused_when_its_wait_runs_out`,
  `with_the_run_out_refusal_off_the_visitor_hears_nothing`,
  `an_owners_answer_after_the_run_out_refusal_is_dropped`,
  `a_wait_runs_out_into_a_refusal_even_after_the_clock_was_set_back`,
  `need_confirm_with_a_pending_owner_answers_home_owner_offline`.
- `home_apply.rs`: `the_owners_answer_counts_for_ten_seconds_and_only_once`,
  `an_answer_past_ten_seconds_finds_no_apply_and_drops_it`,
  `a_repeat_apply_replaces_the_earlier_one`,
  `a_pending_visit_is_taken_once_and_not_after_it_runs_out`,
  `the_visitor_awaits_only_its_owners_answer_inside_ten_seconds`,
  `an_owner_who_must_confirm_is_asked`, `the_owners_checks_refuse_in_a_fixed_order`,
  `a_direct_owner_agrees_even_in_a_match`,
  `only_a_prior_check_refusal_answers_waiting_prior_check`; the cross-game flow is in-game only.
- `matchjoin.rs`: `pre_approved_guests_are_admitted_without_an_apply`,
  `pre_approval_past_the_free_slots_is_refused`, `a_pre_approval_lasts_until_its_until`,
  `set_world_mp_mode_switches_a_single_world_and_jumps_the_host_in_place`,
  `set_world_mp_mode_leaves_a_multiplayer_world_alone`,
  `set_world_mp_mode_outside_the_own_world_does_nothing`,
  `a_guest_after_set_world_mp_mode_does_not_jump_the_host_again`,
  `a_matched_guest_that_may_not_leave_is_told_its_mp_is_unavailable`,
  `a_matched_guest_free_to_leave_asks_its_host_before_any_answer`,
  `the_hosts_success_reaches_the_guest_before_its_move`,
  `the_hosts_refusal_reaches_the_guest_who_stays`,
  `a_success_for_a_guest_that_may_no_longer_leave_becomes_mp_unavailable`,
  `a_matching_host_lets_the_guest_in_and_turns_multiplayer`,
  `a_host_outside_its_own_world_refuses_a_matched_guest`,
  `a_host_not_matching_or_matching_another_type_refuses`,
  `a_host_whose_world_cannot_be_entered_refuses`,
  `a_host_whose_allowances_fill_the_free_slots_refuses`,
  `a_host_above_the_guests_world_level_refuses`,
  `a_refused_matched_guest_gets_no_allowance`, and over the `Coop` harness
  `a_matched_guest_on_another_game_joins_once_its_host_agrees`,
  `a_matched_guest_whose_host_is_not_matching_stays_home`,
  `a_matched_guest_whose_host_is_offline_stays_home`,
  `the_first_guest_switches_the_world_to_multi_and_jumps_the_host_in_place`,
  `the_host_is_not_jumped_while_entering_a_scene`,
  `the_last_guest_leaving_keeps_the_world_multi_and_posts_each_leave_line`,
  `the_first_arrival_leaves_the_world_single_until_the_guest_enters`,
  `the_first_guest_entering_is_announced_before_the_mode_switch_and_the_host_jump`,
  `an_arrival_tells_the_others_only_who_is_entering`,
  `every_world_enter_tells_everyone_who_is_here_and_posts_the_enter_line`,
  `a_world_enter_is_announced_once_and_only_after_an_arrival`,
  `the_enter_line_waits_for_the_guests_scene_init_finish`,
  `the_world_enter_raises_player_joined_world_and_the_arrival_does_not`,
  `a_guest_gone_before_its_world_enter_times_out_its_slot_and_raises_no_leave`,
  `a_field_cut_while_a_guest_was_on_its_way_grows_back_when_it_never_enters`,
  `set_world_mp_mode_tells_the_whole_world_the_mode`,
  `a_lone_host_going_single_is_told_then_sent_to_reconnect`,
  `a_host_with_guests_kicks_them_and_goes_single_once_the_last_has_left`,
  `a_guest_that_cannot_be_kicked_keeps_the_world_multi`,
  `the_hosts_back_my_world_kicks_the_guest_then_turns_the_world_single`,
  `the_host_reconnecting_after_single_mode_logs_in_to_a_single_world` (`leave.rs`),
  `a_lone_host_quits_now_unless_a_guest_is_on_the_way`,
  `a_host_with_guests_quits_after_kicking_them_all_if_each_can_be_kicked` (`judge.rs`),
  `a_hint_is_a_system_line_from_the_player_on_the_world_channel` (`chat.rs`).
- `world_chat.rs`:
  `a_line_reaches_every_world_player_trimmed_and_stamped_with_the_sender_and_time`,
  `an_icon_reaches_the_world_as_it_came`,
  `a_line_on_another_channel_reaches_nobody_and_is_answered_zero`,
  `a_world_out_of_multiplayer_refuses_with_not_in_mp_mode`,
  `a_sender_without_a_scene_or_content_fails`,
  `text_is_checked_after_trimming_with_the_raw_utf8_codes`,
  `a_rejected_text_sends_nothing_and_does_not_count`,
  `a_second_line_within_the_interval_is_too_frequent`,
  `the_ninth_line_in_the_window_starts_the_cooldown_and_tells_the_sender`,
  `a_rewound_clock_lets_the_next_line_through`,
  `the_chat_limits_match_the_7_2_mp_chat_param_row` (with `OPEN_SHEN_TEST_PACK`); common
  `the_count_restarts_once_the_window_has_passed`,
  `a_rewind_moves_the_interval_and_the_cooldown_back_with_the_clock`.
- `tests/transfer.rs` (two game servers in one process, in-process broker and tunnels, a fake gate
  driving `TunnelEvent::Transfer`): `a_guest_moves_across_servers_and_keeps_its_items`,
  `a_guest_moves_within_one_server_through_the_same_steps`,
  `a_transfer_waits_for_the_save_acknowledgement`,
  `a_guest_returns_to_its_own_world_with_its_chests_intact`.

In-game checks live in `docs/CATALOGUE.md` (13, Co-op and multiplayer; 11, Serenitea Pot) under
the feature each proves:

- `apply.rs`, `judge.rs`: MP-9, MP-10, MP-11, MP-12.
- `admit.rs` and `tests/transfer.rs`: MP-13, MP-15, MP-16, MP-18, MP-59.
- `leave.rs`: MP-27, MP-28, MP-29, MP-30, MP-31.
- `world_chat.rs`: MP-34.
- `matchjoin.rs`: MP-41.
- `home.rs`, `home_entry.rs`, `home_apply.rs`: HOM-9, HOM-10, HOM-64, HOM-68, HOM-90.

## References

- hk4e-sources (paths under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  - `gameserver/src/handler/mp_handler.cpp`: `onPlayerApplyEnterMpReq` (guest checks),
    `MpHandler::onPlayerApplyEnterMpNotify` (host checks, routed by uid, answered to
    `src_app_id`), `judgeApplyEnterMp` (`setEnterAllowPlayerUid`, result to the applicant's app
    id),
    `onPlayerApplyEnterMpResultReq` (no pending-apply book), `onPlayerApplyEnterMpResultNotify`
    (ends the apply, re-checks availability).
  - `gameserver/src/player/mp/player_mp_comp.cpp` (`applyEnterMp`: the notify addressed by the
    host's uid through nodeserver; `onApplyEnterMpBegin` and `onApplyEnterMpEnd`: the 10 s
    `mp_apply_timer_`; `setEnterAllowPlayerUid` and `getValidAllowEnterPlayerNum`: the 60 s
    allowance; `getApplyPlayerAppId`, `checkMpSceneEnterable`, `isAllowEnterPlayerFull`).
  - `gameserver/src/handler/player_home_handler.cpp` (`onTryEnterHomeReq`,
    `onServerGetFriendEnterHomeOptionRsp`: the option and owner-online rules and their retcodes,
    `onPlayerApplyEnterHomeResultReq`), `gameserver/src/scene/home_world.cpp`
    (`canTryEnter`, `playerLeave`, `kickPlayer`, `kickAllPlayer`), `gameserver/src/home/home.cpp`
    (`onOwnerPlayerLeave`: edit mode off and snapshot, no kick).
  - `gameserver/src/handler/login_handler.cpp` (`asyncDelPlayerStatusCallback`: "[TRANSFER] send
    transfer notify" after the save and status delete), `gateserver/src/service/login_handler.cpp`
    (`onPlayerTransferNotify`: cached login request replayed with `is_transfer`, disconnect on
    failure).
  - `gameserver/src/player/player.cpp` (`initAndBeginEnterScene`: `joinPlayerScene`, then
    `JoinPlayerFailNotify` and the own world on failure; `joinHomeScene`).
  - `gameserver/src/scene/player_world.cpp` (`playerEnter`: multiplayer mode and the owner's
    `jumpInplace` when the count passes one, `playerLeave`, `kickPlayer`,
    `checkKickPlayer`, `onLogout`, `kickAllPlayerOnOwnerLeave`, `getMaxPlayerCount`),
    `gameserver/src/scene/player_scene_comp.cpp` (`joinPlayerScene`, `backMyWorld`,
    `joinHomeScene`, `jumpInplace` with `ENTER_REASON_HOST_FROM_SINGLE_TO_MP`),
    `gameserver/src/scene/scene.cpp` (peer ids, `genNewEntityId`).
  - `gameserver/src/handler/scene_handler.cpp` (`onPlayerChatReq`: the world chat's checks, the
    flood check and `PlayerChatCDNotify`), `gameserver/src/scene/world.cpp` (`addChatInfo`),
    `gameserver/src/scene/world.hpp` (`notifyChatChannelPlayer`: channel 0 to every player),
    `hk4e_common/src/hk4e_utils.cpp` (`checkStrUtf8Len`: 130 and 131),
    `hk4e_data/src/txt_data_manual/ConstValueExcelConfig.cpp` (the `mp_chat_*` limits).
  - `gameserver/src/gameserver_service.cpp` (`packetThreadRoute`: a transfer login runs on the
    host's thread, `addTransferPlayer`).
  - `nodeserver/src/service/home_mgr.cpp` (home owner to game server),
    `nodeserver/src/service/nodeserver_service.cpp` (`NodeserverService::defaultProcessPacketFunc`:
    a uid-addressed packet goes to `PlayerMgr::findPlayerGameserverId`'s game, dropped when the
    player is offline).
  - `gameserver/src/player/match/player_match_comp.cpp` (`PlayerMatchComp::onHostUnitMatchSucc`:
    for a dungeon match, `PlayerWorld::setIsInMpMode` and `PlayerSceneComp::jumpInplace` when the
    world was single).
  - `gameserver/src/home/home.cpp` (`Home::onTimer`: the home stops after
    `home_no_player_destroy_time` without a player), `gameserver/src/config/config.cpp`
    (`home_no_player_destroy_time` 600, `time_wait_reconnect` 120).
- Grasscutter: `src/main/java/emu/grasscutter/game/systems/MultiplayerSystem.java` (apply, reply,
  leave, kick in one process), `src/main/java/emu/grasscutter/game/world/World.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerPlayerApplyEnterMpReq.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerSceneKickPlayerReq.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerBackMyWorldReq.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerTryEnterHomeReq.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_mp.proto`, `cmd_scene.proto`
  (`JoinPlayerFailNotify`, `SceneKickPlayerReq`, `BackMyWorldReq`), `cmd_home.proto`,
  `define.proto` (`MpSettingType`, `FriendEnterHomeOption`).

## Tasks

- [x] Add the `MP_*` and `HOME_*` retcodes named here to 003's `Retcode` list.
- [x] `game.proto` messages per `010_INTERNAL_MESSAGES` and their entries in 010's lock file;
  catalogue constants for `mp.apply`, `mp.apply_result` and `home.enter` (renamed message) in
  011's table.
- [x] Recover the 7.2 client's co-op apply prompt timeout by runtime inspection or static analysis
  of the 7.2 client, record how it was obtained, and set `apply_ttl_ms` from it. Runtime: 10 s
  (`src/open-shen-game/src/config.rs`).
- [x] `judge.rs`: refusal tests with `todo!()` bodies, watch them fail, implement.
- [x] `admit.rs`: admission and slot tests on a test world, then `admit` and `host_admits`.
- [x] `apply.rs`: two-world tests on the in-process broker, then the guest and host halves and
  the expiry timer.
- [x] `leave.rs`: dissolve and kick tests, then the handlers and `dissolve`; wire `dissolve` into
  031's `leave_world`.
- [x] `tests/transfer.rs` with a fake gate; make both server layouts pass.
- [x] `home.rs`: home tests, then `start_home` (claim, load, restore), `HomeEnterReq` serve, the
  stop save and release path, home leave, the `EnterHome` executor and `HomeVisitorKicked` route
  (052 and 075 first).
- [x] `home.rs`: the requested `EnterTarget` and the owner's facts over `home.enter`, carried in
  `HomeEnterReq` (lead decision). Built: `src/open-shen-game/src/coop/home_entry.rs`.
- [x] `home_apply.rs`: asking an online owner under `NEED_CONFIRM` (7.2 7623), state tests
  first.
- [x] `home.rs`: the facts of an owner online on a third game, neither the visitor's nor the
  home's, reaching the home. Built: `home.owner_facts` in `coop/home_entry.rs`.
- [x] `home.rs`: the `R.game.{id}.home.drop` subscription and the `conflicting_homes` hand-off
  from 031 as far as matching the home, with `a_home_drop_naming_another_epoch_is_ignored` first.
- [x] `home.rs`: unloading a dropped home and its tests (open questions 1 and 2 answered).
- [x] `matchjoin.rs`: tests, then `set_world_mp_mode`, `pre_approve` and the three executors
  (with 071).
- [x] `matchjoin.rs`: the host-side answer of a matched guest (071's report): `mp.match_join`,
  `host_answers` and the guest's `answered`, tests seen failing first.
- [x] Multi co-op directory publishes once 037 defines the fields.
- [x] `search.rs` and `multi/mp.rs`: tests with `todo!()` bodies, watch them fail, implement the
  publish and the two handlers.
- [x] `search.rs`: `GetWorldMpInfoReq` (3966), its test first.
- [x] `multi/mp.rs`: the ordered publish, the removal from `save::leave`, one refresh timer, and
  the 1236 listing condition, each test seen failing first.
- [x] `multi/mp.rs`: the 1223 listing condition (`OPEN_STATE_MULTIPLAYER`), its test seen failing
  first.
- [x] `multi/mp.rs`: the rest of official `checkMpSceneEnterable` that has facts here as the
  listing condition (no scene and non-big world -1, guest -1, mp mode
  unavailable 1204, `NO_ENTER` 1205 holding the last listing, full world 1208, leaving owner
  1215), then multi's `joinable` dropping only the viewer and its blacklist; each test seen
  failing first.
- [x] `multi/mp.rs`: the single player scene listing condition, 1248, after `SceneRow.mp_type`;
  each test seen failing first. Built: `src/open-shen-game/src/multi/mp.rs`,
  `crates/open-shen-resources/src/excel/scene.rs`.
- [x] `multi/mp.rs`: the unconnected listing condition, 1210, from `save`'s reconnect hold; each
  test seen failing first. Built: `src/open-shen-game/src/multi/mp.rs`,
  `src/open-shen-game/src/save/mod.rs`, `crates/open-shen-types/src/retcode.rs`.
- [x] `multi/mp.rs`: the listing conditions whose facts are now on main: multistage 1240 and the
  world forbidding entry 1233 (both with world-play), draft 1235 (feature-match's
  `ActiveInvite`). Built: `src/open-shen-game/src/multi/mp.rs`,
  `crates/open-shen-types/src/retcode.rs`.
- [ ] `multi/mp.rs`: the listing condition without a fact on this server yet: the gallery
  transfer awaiter 1233 (island party galleries only). Built: direct battle 1227 (Progress 11-30)
  and mp block 1226 from the `mpblock` command (Progress 12-07); not built: a login
  `FeatureBlockInfo` block (nothing sends one) and `PlayerStartMatchRsp`'s 1226. Each blocker is in Progress 11-26; none is a small change. Blocked until
  the feature that sets each fact exists; rechecked 11-26, none does.
- [x] world-scene `transfer_guard.rs` and `multi/mp.rs`: official `SceneTransferGuardComp` as
  designed under "Transfer guard", and the 1251 listing condition after 1240; tests seen failing
  first. Built: `crates/open-shen-world-scene/src/transfer_guard.rs`,
  `src/open-shen-game/src/multi/mp.rs`, `src/open-shen-game/src/coop/leave.rs`. Its coin collect
  start has no 7.2 caller: the coin collect play has no 7.2 commands (Progress 12-03).
- [x] `apply.rs`: rework the `GetPlayerMpModeAvailabilityReq` (3902) handler on the availability
  `fix/game-mp-mode-available` builds. Blocked until that branch is on main. Built:
  `src/open-shen-game/src/coop/apply.rs` answers it from `availability.rs` (11-20).
- [x] Create `src/open-shen-game/src/coop/INDEX.md` with the in-game items; run the full gate.
- [x] `multi/mp.rs`: stamp every update and removal with `MpStatusVersion` (037 open question 1,
  human answer), tests against `todo!()` stubs seen failing first.
- [x] `admit.rs`: mark an arriving guest `Unentered` so 041's field count leaves it out (open
  question 4, human answer), its test seen failing first.
- [x] `world_chat.rs`: `PlayerChatReq` on the world chat channel with its retcodes and flood
  check; tests first.
- [x] `admit.rs`: official `PlayerWorld::onTimer`'s 300 s slot timer, `STATE_TIMEOUT` for a
  guest still connected that never reaches its world enter, and for a guest that left before it
  (sent at the leave today, official waits for the timer). Its slot is a `PlayerIndex` entry
  here, so the timer must also send the guest home; a test first. Built:
  `src/open-shen-game/src/coop/admit.rs` (`slot_expired`) and `leave.rs` (`left`).
- [x] `availability.rs`: prop `IS_MP_MODE_AVAILABLE` at login and on a flip, with the quest
  check in `mp_mode_available`; tests first.
- [x] `mp_mode_available` returns official's retcode and `param_list`; the availability probe and
  the apply answer it; the refresh watches the `QuestBook`; tests first.
- [x] The host's side refuses on `mp_mode_available` (1204 in `host_takes_guests`, an apply result
  answered 0 without a judgement) and the probe answers it alone; tests first.

## Open questions

1. ~~Does a game that loses a home to node (`DropHomeNotify`, or `conflicting_homes` in its
   re-announce reply) submit the home's save before unloading it? Recommended: no save; the
   winning game loaded the home from dbgate and its copy is the one node vouches for, so the
   changes since the loser's last save are lost. Alternative: submit the save first, and dbgate's
   data version check keeps whichever save lands first.~~
   Answered (human, 11-28-2026): "No save (recommended)". The losing game unloads the home
   without saving it; see Home world tasks.
2. ~~Where do players inside a dropped home go? Recommended: to their own worlds as kicked visitors
   do (`leave_world(uid, Transfer(own))`), which keeps each player's session. Alternative: kick
   them with `CloseReason::ServerRelogin`, as node's displaced players are.~~
   Answered (human, 11-28-2026): "Back to their own worlds, sessions kept (recommended)". Each
   player inside goes back to its own world with its session; see Home world tasks.
3. ~~What makes the 7.2 host's HUD co-op button show its 1P marker? Seen missing in-game while the
   party list and co-op screen were right; it cannot be settled from official 3.4. The host now
   gets what official sends, in its order: `PlayerPreEnterMpNotify`, `WorldPlayerInfoNotify`,
   `WorldDataNotify { IS_IN_MP_MODE: 1 }`, the in-place `PlayerEnterSceneNotify`
   (reason 58, `ENTER_GOTO`), then a same-scene burst with `ScenePlayerInfoNotify` (both peers)
   and `SceneTeamUpdateNotify { is_in_mp: true }` with `avatar_info` and `scene_avatar_info`; the
   peer id stays 1. The chat enter line, official's after `WorldPlayerInfoNotify`, now reaches the
   host after its re-entry (Joining). Candidates if the marker is still missing: the order (before this change the
   host read `WorldDataNotify` and its re-entry ahead of the player list), `ScenePlayerInfo.
   is_connected` (official never sets it, ours always does), or a 7.2-only packet 3.4 lacks.
   Recommended: rerun the `admit.rs` check first, then try clearing `is_connected` for the host.~~
   Answered (7.2 client read, 11-28-2026): the HUD's online icon (`MonoInLevelMainPage.
   SetOnlineStateIcon(state, index)`, 0x1525FAEE0) shows the numbered marker for state 1 or 2
   and index 1 to 4. Its refresh (0x148A4CB60, on main page events) takes the state from the
   world's multiplayer flag and the index from the local uid's place in the mp module's uid
   list (0x148DF5A40), plus one; a uid missing from the list leaves the icon as it was. That
   list is `WorldPlayerInfoNotify.player_uid_list`, cleared and refilled in order by its
   handler (0x148DD64F0). So the host shows 1P when the list names it first and the world is
   multiplayer by the refresh; `is_connected` plays no part. MP-16's in-game check is ticked
   with the current order, so nothing is left to build.
4. ~~Should a host's field cut while the first guest was on its way in grow back when that guest
   leaves before its world enter? The host's world is still single then, and world-scene's
   `grow_field` deliberately grows only in multiplayer mode
   (`a_field_stays_cut_mid_entry_or_outside_multiplayer_mode`), so it stays cut until the host's
   next scene entry. Official never cuts it, since its player count leaves out a pre-entered
   guest. Recommended: leave a pre-entered guest out of the count the field cuts use (041), which
   removes the cut at its source. Alternative: let `grow_field` grow a single world's host too.~~
   Answered (human, 11-23-2026): "Leave guest out". A co-op guest that leaves before it finished
   entering the host's world is not counted in 041's field count, so the host's field is not cut
   for it; see Joining.

## Progress

- [11-17-2026] (22:01:52) 028 knock-on (the 028 answers on home drop and pending presence,
  human): a home node drops from this game (`DropHomeNotify` on `R.game.{id}.home.drop`, or
  `conflicting_homes` in the re-announce reply) stops at once without a release; its save and
  occupants are open question 1 (superseded by the 22:14:11 entry). A host or home owner `locate`
  reports as `PLAYER_PRESENCE_PENDING` is treated as absent or offline, as before node reported
  pending entries.
- [11-17-2026] (22:14:11) Review fix: the dropped home's save and its occupants are now open
  questions 1 and 2; the unload and its two tests are blocked by them, and only the matching
  that picks the home is a buildable task.
- [11-17-2026] (23:53:49) Follow-up: the re-announce sends this plan's `HomeClaim` struct as
  028's `AnnouncedHomeBody { owner_uid, home_epoch }`; it is not 028's `HomeClaim` enum.
- [11-18-2026] (04:00:54) From 041 (world-scene enter): subscribe to
  `events::CrossWorldTransfer { uid, dest: CrossWorldDest, reason }` and call
  `enter::begin_arrival(world, player, Arrival { dest, reason })` in the target world after
  `restore_player`; `is_entering`, `in_own_main_world`, `in_dungeon`, `jump_in_place` and
  `set_return_location` are in `enter`. The co-op team resize on a player count change is not
  built yet (not M1).
- [11-18-2026] (12:13:57) From 041 (world-scene enter): an other-world `begin_transfer` inserts
  `enter::LeavingWorld` on the player, and every transfer is `IN_TRANSFER` until it is gone;
  remove it when the cross-world move fails, so the player can transfer again.
- [11-19-2026] (16:15:19) Design for the M6 build on `feat/game-coop-transfer`, from the Design
  above and what is merged. Built here because nothing else owns it yet: 031's transfer half
  (`LeaveReason::Transfer(coop::Target)`, the session kept open with route `Transferring` until
  the save-wait entry completes, `Offline` then `session_transfer`, `transfer_timeout_ms` closing
  with `TransferFailed`; a transfer login accepted, admitted through `coop::admit`, entered with
  its role and `begin_arrival`, `JoinPlayerFailNotify` on a fallback, the response's
  `is_transfer` and target fields). `coop::Target { Player(Uid), Home(Uid) }` is the game's Copy
  form of the tunnel's `TransferTarget`. The pending transfer sits in `LoginService` beside the
  save-wait cache, not in `SaveWaitEntry`. `host_admits` consumes the allowance into an arriving
  reservation (`AllowedGuests::arriving`, valid until `enter_ttl`) that counts toward the four
  slots until the guest's `enter_world` clears it. `[game.coop]` reaches worlds as the
  `CoopTimes` preset resource. Guest checks run in the official `onPlayerApplyEnterMpReq` order:
  open state (`OPEN_STATE_MULTIPLAYER`, 49), self, own world and dungeon, mp mode, an apply in
  flight, entering. Kick refusals are official `checkKickPlayer`'s: the host or an absent target
  `FAIL`, a target mid-transfer `MP_TARGET_PLAYER_IN_TRANSFER`, one in a dungeon
  `DUNGEON_CANNOT_KICK`. An agreed result whose slot check fails answers the host's retcode and
  keeps the pending apply, so its expiry tells the guest, as official leaves the guest waiting.
  Quit notifies that precede a leave go straight onto the session (`send_now`), since the leave
  detaches it before the next flush. Agent picks: the blacklist (066) and in-match (071) checks
  are left out until those facts exist; `apply_ttl_ms` stays 20000 (not recovered); the target of
  a transfer cannot see why the player moved, so a return to one's own world arrives with
  `TeamBack`. Tests: `judge.rs`, `admit.rs`, `apply.rs`, `leave.rs` and `matchjoin.rs` as listed
  under Tests, on the in-process harness; the two-server transfer tests run in the crate's own
  test modules (the harness is crate-private), with two game envs on one bus. In-game: the list
  above, recorded in `src/open-shen-game/src/coop/INDEX.md`.
- [11-19-2026] (16:47:03) Built on `feat/game-coop-transfer`: the retcodes `DUNGEON_CANNOT_KICK`
  and `MP_TARGET_PLAYER_IN_TRANSFER` (the other `MP_*` and `HOME_*` ones were there), the
  `game.proto` apply and home enter messages with their catalogue subjects, `judge.rs`,
  `admit.rs`, `apply.rs`, `leave.rs`, `service.rs`, the home drop matching in `home.rs`,
  `pre_approve` and `set_world_mp_mode` in `matchjoin.rs`, 031's transfer half, and the
  co-op service started and stopped with the game. The `tests/transfer.rs` cases run as
  `apply.rs` and `leave.rs` tests, since the login harness is crate-private: within one server,
  across two games on one bus, the wait for the save acknowledgement, the `TransferFailed`
  timeout, the `JoinPlayerFailNotify` fallback and the `TeamBack` return; the return's chest
  check stays with the in-game item on `proto/save.proto`. Not built: the apply prompt timeout
  recovery (`apply_ttl_ms` stays 20000), the home world path (052 and 075), the match join
  executors (071), the blacklist and in-match checks (066, 071), the dropped home unload (open
  questions 1 and 2) and the multi directory publish (037). The co-op tests step the paused
  clock a second at a time: one jump past the tunnel's 15 s ping timeout drops the gate tunnel.
- [11-19-2026] (17:20:00) Review fixes on `feat/game-coop-transfer`. Only the world's owner
  answers an apply, and an agree first runs `judge::host_takes_guests` (official
  `checkMyWorldEnterable`), as official `onPlayerApplyEnterMpResultReq` does. `host_admits`
  reruns it at the arrival as official `joinPlayerScene`: read from the 3.4 reference, a host in a
  dungeon is redirected to its main world scene, then `checkMpSceneEnterable` fails the join with
  `RET_MP_PLAYER_IN_DUNGEON` unless the world is already multiplayer; both halves are built, the
  redirect landing at `SavedPresence.prev_*`. A host leaving the world fails it with
  `RET_MP_TARGET_ENTERING_OTHER` (official: its destination scene belongs to another world). The
  apply expiry timer sits on the world root; `coop::arrived` runs before attach; a transfer's
  timeout ends only its own transfer (an id per transfer, as holds have); a stopping world leaves
  its owner first; `on_conflicting_homes` matches the claim through `drops` like `on_drop`. Agent
  pick: a host's decline is not refused by those checks (official runs them before reading
  `is_agreed`, which only delays the guest's refusal to the expiry). The two leave tests the
  16:47:03 entry claimed, `dissolve_sends_every_guest_home_before_the_host_leaves` and
  `a_disconnected_guest_keeps_its_slot_for_the_120_s_hold`, are now written (they passed at once:
  the behaviour was built). New tests, each seen failing first:
  `a_guests_answer_to_the_hosts_apply_is_refused`,
  `a_host_leaving_or_alone_in_a_dungeon_cannot_agree`,
  `a_pending_apply_expires_after_its_host_left`,
  `a_guest_whose_session_closes_before_attach_is_held_as_a_joined_guest` (`apply.rs`),
  `a_host_leaving_or_alone_in_a_dungeon_fails_the_join`,
  `a_host_in_a_dungeon_with_guests_is_joined_where_it_left_the_big_world` (`admit.rs`),
  `a_stopping_coop_world_sends_every_guest_home` (`leave.rs`, failing about half the runs before,
  with the player order a `HashMap`'s) and `a_transfer_timeout_ends_only_its_own_transfer`
  (`login/mod.rs`). In-game checks added unticked in `coop/INDEX.md`: enter freely, the explicit
  host logout, a killed guest's relogin within the hold, and a host entering a domain before the
  guest arrives. Not run.
- [11-19-2026] (17:45:00) Second review fixes on `feat/game-coop-transfer`. An apply result from
  a non-owner, or from a host `host_takes_guests` refuses, answers `RET_MP_PLAYER_NOT_ENTERABLE`
  (1205, added to the retcodes), as official `onPlayerApplyEnterMpResultReq`; the inner codes the
  17:20:00 entry named stay with `host_admits`. A held guest's relogin no longer hits
  world-scene's owner-only `Resume`: `rebind` enters it through `admit::rejoin` (the unfinished
  entry, where it stands, or the host's join). New tests, each seen failing first (kicked):
  `a_held_guest_logging_in_again_lands_back_in_the_hosts_scene` (`leave.rs`),
  `a_guest_held_before_its_first_entry_logs_in_again_at_the_host` and
  `a_guest_held_mid_arrival_logs_in_again_into_that_arrival` (`apply.rs`). Not changed: the
  dissolve test still pins the guest's quit before the host's close, since the saver sends
  different aggregates concurrently and dbgate sees the two saves in either order. In-game check
  added unticked: a guest killed on the loading screen relogs into the host's world. Not run.
- [11-19-2026] (19:56:00) 049 M6 (`feat/world-gadget-mp-rescale`): `PlayerJoinedWorld` and
  `PlayerLeftWorld` have a second game-side subscriber besides the one calling 071's
  `on_member_joined`/`on_member_left`: the seam's `routes::register_gadget`, registered with the
  world-gadget plugin, calls world-gadget's `rescale_monsters` on both.
- [11-20-2026] (12:18:27) Built on `fix/game-mp-mode-available`: the 7.2 client greyed out the
  Paimon menu's Co-Op Mode button (no packet on a click) because nothing sent prop
  `IS_MP_MODE_AVAILABLE` (10018); setting it by console made the button active at once. Design under
  "Multiplayer availability" above: `availability.rs` sends it in the login burst at `RANK_MP`
  (1200, official's 12th component) through player-core's new `set_prop_and_notify`, and refreshes
  it with `set_prop` (a notify only on a flip) on a changed `ScenePresence` and on
  `QuestStateChanged` and `ParentQuestStateChanged`. `mp_mode_available` gained official
  `PlayerQuestComp`'s check (a live `Unfinished` sub quest whose row has `isMpBlock`, read from the
  `QuestBook`). The social
  brief republishes on the prop's change instead of watching scenes itself (066). With it, a new
  player's first login sets `MpSettingType` to `ENTER_AFTER_APPLY` as official
  `PlayerMpComp::onFirstLogin` (054). Not built: `onMpUpdateTimer` and the other official refresh
  sites whose inputs do not exist here, the quest check's GM bypass, and prop 10024
  (`IS_ONLY_MP_WITH_PS_PLAYER`), which official sends in the same hook. Tests, each seen failing
  first: `the_login_burst_sends_mp_mode_available`,
  `a_plot_dungeon_flips_mp_mode_off_and_leaving_flips_it_back`,
  `an_unchanged_availability_sends_no_notify`, `nothing_is_sent_before_the_login_burst` (added after
  the born tests caught a refresh at login sending a flip ahead of the burst),
  `a_started_mp_block_quest_makes_mp_mode_unavailable`. In-game checks added unticked on
  `availability.rs` in `coop/INDEX.md`: the Co-Op Mode button after a fresh login, and inside and
  after a story domain. Not run.
- [11-20-2026] (12:39:32) Review fixes on `fix/game-mp-mode-available`: the refresh now runs
  from one react system on a changed `ScenePresence` or `QuestBook`, since a removed or rolled back
  sub quest raises no quest event and left the prop at 0. `mp_mode_available` returns
  `Result<(), MpRefusal>` with official's retcode and `param_list` (1206 with the blocking quest
  ids, then 1217 or 1236 with the dungeon id), `GetPlayerMpModeAvailabilityReq` answers it as
  `mp_ret` and `param_list`, and `guest_can_apply` refuses on it after the self check, so the
  probe, the apply and the prop agree. The prop official sends beside 10018 is 10024, not 10028;
  `PlayerMpComp` is official's 12th component (`RANK_MP` 1200). The availability tests keep one
  react schedule, since a fresh one reads every component as changed. Tests, each seen failing
  first: `a_quest_dropped_from_the_book_without_an_event_flips_mp_mode_back`,
  `applying_from_a_plot_dungeon_is_refused_as_mp_mode_unavailable`,
  `the_availability_probe_answers_the_refusal_with_its_params`, and the retcode and params in
  `a_plot_dreamland_or_banned_dungeon_makes_mp_mode_unavailable` and
  `a_started_mp_block_quest_makes_mp_mode_unavailable`. Not built: the destination dungeon check.
- [11-20-2026] (13:02:24) Second review fixes on `fix/game-mp-mode-available`: the host's side
  now refuses on `mp_mode_available` too. `host_takes_guests` answers `RET_MP_MODE_NOT_AVAILABLE`
  (1204, added to the retcodes) first, as official `checkMyWorldEnterable`, so enter freely and
  the arrival refuse a host with a blocking quest or in a plot dungeon; an apply result from such
  a host answers 0 and judges nothing, as official `onPlayerApplyEnterMpResultReq` does (not the
  host's refusal retcode, which the review asked for). `GetPlayerMpModeAvailabilityReq` drops
  the `guest_can_apply` fallback and answers `mp_mode_available` alone, which corrects the
  12:39:32 entry's claim that the probe and the prop agreed; `guest_can_apply` now always takes
  a target. The component order note follows official's type ids, not construction order. Tests,
  each seen failing first: `a_host_whose_mp_mode_is_unavailable_takes_no_guests` (`judge.rs`),
  `a_host_with_a_blocking_quest_takes_no_guests` (`availability.rs`),
  `a_host_whose_mp_mode_is_unavailable_answers_without_judging` and
  `the_availability_probe_ignores_the_applicant_checks` (`apply.rs`).
- [11-20-2026] (12:16:44) Design for `feat/game-coop-player-search` (the 7.2 co-op screen's search
  got no reply): under "Searching and listing online players", the mp status publish this plan
  owed 037, `search.rs` for `GetOnlinePlayerInfoReq` and `GetOnlinePlayerListReq`, and
  `MpListingBin.head_picture_id`. The cmd ids are 009's (22361, 3902, 3966).
- [11-20-2026] (12:27:38) Built on `feat/game-coop-player-search` as designed: `multi/mp.rs` (the
  publish, `ServerCalls::request_region` and `publish_region`), `search.rs`, the retcodes
  `ONLINE_ID_NOT_FOUND`, `UID_NOT_EXIST`, `ONLINE_ID_NOT_EXISTS` and `PSN_ID_NOT_FOUND`, and
  `MpListingBin.head_picture_id` with multi keeping it. Every new test was seen failing on a
  `todo!()` stub first. `GetPlayerMpModeAvailabilityReq` is only mapped (3902); `apply.rs`'s
  handler and `judge.rs` are untouched for `fix/game-mp-mode-available`. `GetWorldMpInfoReq`
  stays unhandled. Three in-game checks added on `search.rs`, unrun.
- [11-20-2026] (12:57:10) Review fixes on `feat/game-coop-player-search`: each world's mp status
  publishes wait for the one before (`LastPublish`); the removal moved from a `Leaving` hook to
  `save::leave` after a successful extract (world-scene's hook stripped `LeavingWorld`, so every
  transfer unlisted the player); a rebind no longer starts a second refresh timer
  (`RefreshTimer`); a player alone in a dungeon is unlisted (official 1236) and relisted after;
  `GetWorldMpInfoReq` (3966) is answered; multi's list keeps hosts that blacklist the viewer, as
  official. Every new test was seen failing first. The rest of the official listing condition
  and the 3902 rework are open tasks.
- [11-20-2026] (13:13:56) Second review fixes on `feat/game-coop-player-search`: a player without
  `OPEN_STATE_MULTIPLAYER` open is unlisted (official 1223) and relisted once it opens; a broker
  test asserts the dungeon unlist reaches multi as a removal (seen failing with the removal
  deleted); the publish order is worded per topic, an update can still overtake a removal (037
  open question 1); the leave removal goes out once the leave goes ahead; the rest of the
  official listing condition is listed case by case; an unticked check for a host that
  blacklists the viewer.
- [11-20-2026] (14:01:51) The 7.2 client's join, answer, leave and kick requests now decode
  (009): `PlayerApplyEnterMpReq` 9526, `PlayerApplyEnterMpResultReq` 4544, `BackMyWorldReq` 6686
  and `SceneKickPlayerReq` 21380, all already registered here. An unticked check on `apply.rs`
  covers the full join (A requests, B sees the popup and accepts, A loads into B's world).
  `PlayerApplyEnterHomeResultReq` is listed above as handled but has no handler; its 7.2 candidate
  is in 009 open question 5.
- [11-20-2026] (16:08:11) The guest's `JoinPlayerSceneReq` decodes on 7.2 (5840, 009). Official
  starts the guest's transfer on that request; ours starts it in `apply_result`, which this change
  keeps. `apply.rs` now answers the request `JoinPlayerSceneRsp` with retcode 0 and does nothing
  else, so the full join check should show it decoded and no second transfer; an unticked check
  on `apply.rs` records it.
- [11-20-2026] (17:05:54) Two 7.2 clients showed the host's client never entering co-op: its
  jump in place is a same-scene entry, whose burst has no world rows, so only the guest ever got
  `WorldDataNotify` and `WorldPlayerInfoNotify`. As official `setIsInMpMode` and
  `playerEnter`, the switch to multiplayer now sends the flag before the host's jump, each
  arrival sends `PlayerPreEnterMpNotify` and `WorldPlayerInfoNotify`, all to every world player
  but the arriving guest, and the switch back to single sends the flag at 0 (Joining). The join
  and back-to-my-world checks are unticked again, with new host-side checks on `admit.rs` and
  `leave.rs`. Not built: `WorldPlayerRTTNotify` (official sends it every second from the
  world timer; no player's round trip is tracked), the enter and leave world chat channel
  notifies, and official's `ChangeWorldToSingleModeReq` exit, which ours replaces by switching
  when the last guest leaves.
- [11-20-2026] (17:49:37) Review and in-game fixes on `fix/game-coop-host-mp-mode`, each after
  official 3.4. Arrival order is now official `playerEnter`'s: `PlayerPreEnterMpNotify`,
  `WorldPlayerInfoNotify` and the world chat enter line (`PlayerChatNotify`, new `coop/chat.rs`;
  the guest's own copy deferred past its login), then `WorldDataNotify` and the host's jump. A
  guest leaving sends the rest `SceneTeamUpdateNotify` without it after the player list
  (world-scene `leave_world`), and the chat leave line. `SceneTeamUpdateNotify.is_in_mp` follows
  official `SceneTeam::isInMpMode`. The world no longer turns single when the last guest leaves:
  the host's `BackMyWorldReq` in a multiplayer world runs `changeMyWorldToSingleMode` (Leaving
  and kicking), ending with `ClientReconnectNotify`, and the host's relogin after it lands in a
  single-player world. Not built: the host's field widening on a guest leaving (team resize),
  ~~`PlayerChatReq` (typed co-op chat)~~, `ChatChannelDataNotify` for the extra channels. The HUD 1P
  marker is open question 3. New unticked checks on `admit.rs`, `leave.rs` and world-scene's
  `membership.rs`; the `leave.rs` back-to-my-world check is reworded for the world staying
  multiplayer. Tests seen failing first; the relogin test passed at once (existing behaviour).
- [11-20-2026] (18:12:39) Second review fixes: `guest_can_apply` refuses `RET_MP_IN_MP_MODE` while
  the own world's flag is on, as official `isInMpMode`, so a host left alone in its multiplayer
  world cannot apply elsewhere. A kick sends the target's `PlayerQuitFromMpNotify` before the
  world's `SceneKickPlayerNotify` (official `kickAllPlayer` order). The host leaving its world for
  good turns it single and drops a pending quit, so its next login does not open in co-op. The
  in-game check list matches `coop/INDEX.md`, with a new check for the host's quick relogin, and
  world-scene's `membership.rs` check expects the full party bar only after single mode. Tests
  seen failing first.
- [11-20-2026] (18:20:20) A guest leaving grows every remaining field back, as official
  `PlayerAvatarComp::onWorldPlayerChangeEvent`: new world-scene `team::grow_field` (the field kept
  in order, topped up from `ActiveTeam` to the new allowed count, one `SceneTeamUpdateNotify`),
  called by `coop::left` after the chat leave line. This builds the team resize the earlier
  entries list as not built. New unticked check on `leave.rs`. Tests seen failing first.
- [11-20-2026] (18:06:07) On `feat/multi-coop-listing-match-tables`: the listing condition is
  official `checkMpSceneEnterable` as far as this server has the facts. Built: no scene and a
  non-big world (-1), every guest (-1), mp mode unavailable (1204), `NO_ENTER` (1205) holding the
  last listing unrefreshed (`Held`, `Verdict::Hold`), a full world (1208) and an owner leaving its
  world (1215), in official order; multi's `joinable` drops only the viewer and its blacklist. A
  listed player's leave now always removes its listing, a transfer included, since the target world
  never lists a guest (`a_guest_moving_to_the_host_leaves_the_directory`, seen failing with the
  transfer exception kept). Still off, no fact: 1248 (`mpType` is not read), 1240, 1233, 1251, 1226,
  1210, 1227, 1235 and the forbidding world (open task). Every new test was seen failing on a
  `todo!()` stub first. Three in-game checks added on `src/multi/`, unrun.
- [11-20-2026] (19:20:16) Review fixes on `feat/multi-coop-listing-match-tables`: 1215 fails only
  for an owner bound for a world someone else owns (`LeavingFor`, kept from the
  `CrossWorldTransfer` destination), so a move to the owner's own home keeps the listing, as
  official; a held (1205) listing stays up when another check fails later, since official sends
  nothing while enterable stays false. The guest card branch of `search.rs` is recorded as
  unreachable. Both new tests were seen failing first. `search.rs`'s ticked uid search check is
  unticked, since the listing behind it changed.
- [11-20-2026] (19:42:52) Second review fixes on `feat/multi-coop-listing-match-tables`: the
  Tests paragraph lists the two listing tests the first review fixes added.
- [11-20-2026] (18:44:50) On `fix/world-scene-coop-field-on-arrival`: a guest joining a world
  that stayed multiplayer left the host's field at four, since only the host's jump in place cut
  it. Each scene entry now cuts every other field (041's `resize_fields`). New unticked check on
  world-scene's `team/mod.rs`. Not run in-game.
- [11-20-2026] (20:03:17) On `feat/game-coop-world-chat`: `PlayerChatReq` is built in
  `coop/world_chat.rs` after official `onPlayerChatReq` (struck from the 17:49:37 not-built list):
  typed lines and icons go to every world player on channel 0, sender included, with official's
  retcodes (-1, 1211, 800, 799, 130, 131) and the per-player flood check sending
  `PlayerChatCDNotify`; the limits are the 7.2 `CONST_VALUE_MP_CHAT_PARAM` row, pinned by a pack
  test. `chat.rs` now shares `now` and `world_line` with it. Not built: the chat ban (798), the
  word filter, the world's unread chat history and the dungeon-without-a-world branch (1116), as
  the Design section says. New unticked check on `world_chat.rs`. Tests seen failing on `todo!()`
  stubs first; the pack test pins constants and passed at once.
- [11-20-2026] (21:20:00) Review fixes on `feat/game-coop-world-chat`: a home world counts as
  multiplayer for world chat (official `HomeWorld::isInMpMode`), test
  `a_home_world_counts_as_multiplayer_whatever_its_mode`; `PlayerChatReq` moved to the handled
  list; a keyboard emoji in text is refused (130), only the panel's sticker passes (new unticked
  check). The co-op chat check (line, sticker, reply on both clients) is seen working in game.
- [11-20-2026] (20:42:46) Built on `fix/game-coop-joined-message-timing`: two 7.2 clients showed
  the host "<guest> has joined the world" as soon as the host's in-place reload ended, well before
  the guest finished entering. Official 3.4 announces a guest in two steps:
  `Player::enterSceneReady` -> `preEnterScene` -> `PlayerWorld::playerPreEnter` sends
  `PlayerPreEnterMpNotify` START, and `Player::sceneInitFinish` -> `PlayerWorld::playerEnter`
  (before `playerEnterScene`) sends `WorldPlayerInfoNotify`, the chat enter line, then on the
  first guest `setIsInMpMode` and the host's `jumpInplace`, then `WorldPlayerChangeEvent`.
  Ours sent all of it at the guest's arrival. Now `coop::arrived` keeps only the slot and the
  START, and the rest moved to the guest's `SceneInitFinishReq` through world-scene's
  `InfoHooks::joined` (`admit::entered`, once per arrival through the new `PreEntered` mark),
  sent to everyone with no deferred copy for the guest; `PlayerJoinedWorld` moved with it. A
  guest gone before its world enter raises no `PlayerLeftWorld` and posts no leave line. Which of
  `WorldPlayerInfoNotify` or the chat enter line the 7.2 client shows the message from was not
  recovered statically; both moved, so either way it now waits for the guest. Agent picks: the
  START stays at the arrival, one client round trip before official's `EnterSceneReadyReq`
  (world-scene has no hook there); the hook runs after the guest's field avatars are placed, not
  before its whole scene join; official's `STATE_TIMEOUT` for a slot nobody takes is not built.
  `a_guest_whose_session_closes_before_attach_is_held_as_a_joined_guest` is now
  `a_guest_whose_session_closes_before_attach_is_held_and_never_turns_the_world_multi`, since a
  guest held before its world enter no longer turns the world multiplayer. Tests seen failing
  first. The joined check on `admit.rs` is reworded for the new timing; the chat join line, the
  1P marker, the full join on `apply.rs` and the party bar grow back are unticked, since the code
  behind them changed. Not run.
- [11-20-2026] (21:34:04) Review fixes on `fix/game-coop-joined-message-timing`, main merged in:
  a guest gone before its world enter still refreshes the facts, rescales monsters and grows the
  fields back (only `PlayerLeftWorld` and the leave line are skipped), and the others get official
  `PlayerPreEnterMpNotify` `STATE_TIMEOUT` with the nickname `PreEntered` now keeps (struck from
  the 20:42:46 not-built list); the enter line test asserts both the host's and the guest's
  session. The Orderings state that the field cut of the guest's `join_scene` precedes the
  announcement. Not built: official's 300 s slot timer (new task), and a single world's host field
  cut while the first guest loads stays cut if it never enters (open question 4). Tests
  `a_guest_gone_before_its_world_enter_times_out_its_slot_and_raises_no_leave` and
  `a_field_cut_while_a_guest_was_on_its_way_grows_back_when_it_never_enters` seen failing first;
  the strengthened enter line test passed at once (existing behaviour). Not run in-game.
- [11-20-2026] (22:05:21) Fixes after an in-game run of `fix/game-coop-joined-message-timing`: on
  a rejoin the host's "has joined" toast showed with the guest's avatar, but on a first join the
  host's in-place reload swallowed it, since the chat enter line raises it. The others' enter line
  now waits for the guest's `EnterSceneDoneReq` (world-scene's `SceneEnterDone`), and a recipient
  mid-entry then, the jumping host, gets it at its own; the guest's copy stays at its
  `SceneInitFinishReq`. A deviation from official's `playerEnter`, recorded under Joining.
  `PlayerPreEnterMpNotify` `STATE_TIMEOUT` is now listed under Sent, and Joining states ours goes
  out at the leave, not 300 s after the pre-enter. Agent picks: the TIMEOUT at the leave, earlier
  than official's timer; an owed line whose guest or recipient left is dropped, so a guest gone
  between its init finish and its enter done shows the others its leave line alone. Tests
  `the_others_get_the_enter_line_once_at_the_guests_enter_done`,
  `a_host_jumping_in_place_gets_the_enter_line_after_its_own_enter_done` and
  `the_guest_gets_its_enter_line_at_init_finish_and_the_host_after_both_entries` seen failing
  first. The joined and chat join checks on `admit.rs` stay unticked. Not run in-game.
- [11-20-2026] (22:40:00) In-game run of `fix/game-coop-joined-message-timing` at 0cfb7892: on a
  first join the host's toast was still lost, its enter line arriving at its `EnterSceneDoneReq`
  under the loading screen. A recipient now waits for its `PostEnterSceneReq`
  (`TransferFinished`); test `a_host_jumping_in_place_gets_the_enter_line_after_its_own_post_enter`
  seen failing first. Rerun: B sees "<A> is trying to enter your world" as A starts loading, then
  "<A> has entered the world" as B's reload clears with A's avatar in view; on a rejoin the toast
  comes with A's avatar. The joined, chat join, apply join, leave screen and party grow-back
  checks are ticked.
- [11-21-2026] (03:50:51) On `feat/feature-match`: `matchjoin.rs` executes 071's
  `SetWorldMpMode` (`set_world_mp_mode`), `PreApproveGuests` (`pre_approve`, a refusal logged at
  `warn!`) and `JoinHostWorld` (`guest_can_apply` with `InFlight::Ignored`, then the deferred
  `leave_world` to the host's world, whose admission picks `TeamJoin` as `CoopReason::MatchJoin`
  would); registered by the co-op plugin, so the game links `open-shen-feature-match`.
- [11-21-2026] (04:27:22) On `feat/feature-match`, after review: `JoinHostWorld` carries the match
  type and its executor answers the guest with 071's `agreed_result` (`REASON_SUCC` before the
  move, `REASON_SELF_MP_UNAVAILABLE` when `guest_can_apply` refuses). The host-side answer and the
  pre-approval ordering stay open.
- [11-21-2026] (05:10:26) From 071's `feat/feature-match`: `PreApproveGuests` also comes once from
  a formed general team's first member, carrying every other member.
- [11-21-2026] (23:51:58) Design for `feat/game-home-entry` (home entry within one game). The
  `EnterHome` executor lives in `coop/home_entry.rs`, built with `world-home` and
  `feature-home` and registered by the seam's home glue:
  - `visitor_refusal(world, player, owner) -> Result<(), MpRefusal>` on the visitor's world, in
    the official order of step 1 above (corrected by the review fixes below). A guest in co-op is
    not refused (agent pick: official shows no such check), its leave moves it like any transfer.
  - `start_home(env, owner, Option<OwnerFacts>) -> Result<WorldHandle, Retcode>`: the directory's
    home world, then 032's `apply_pending` and the owner's facts (`seam::home_world::OwnerFacts`:
    module, trust rank, unlocks, nickname, friend option). A home with no module takes the
    owner's current realm (else the first one) at the owner's trust rank, laid out from the
    default saves. No node claim, dbgate load or save yet: the home lives in memory until its
    600 s idle unload. A friend's home not hosted takes its online owner's facts; with the owner
    offline it is `HOME_TARGE_PLAYER_HAS_NO_HOME`.
  - `judge_entry(world, uid, target, owner_online)` on the home: the friend option (`REFUSE`
    `HOME_HOME_REFUSE_GUEST_ENTER`; `NEED_CONFIRM` the same while the owner is online, as the
    owner cannot be asked yet, `HOME_OWNER_OFFLINE` otherwise), a module to stand in, 052's
    `admission`, then an `AllowedGuests` allowance and the requested target for the arrival.
  - `TryEnterHomeRsp { retcode, target_uid: owner }` once the verdict is in, then
    `leave_world(Transfer(Home(owner)))`. `admit` turns `Target::Home` into `home_admits`: the
    allowance consumed into the arrival, `Guest` role, reason `EnterHome`, the exterior's born
    pose (the main house for `MainHouse`, a scene point of the exterior for `Point`). A failed
    admission falls back to the own world with `JoinHomeWorldFailNotify`.
  - Leaving: `BackMyWorldReq` in a home world and a waypoint to a big-world scene send
    `PlayerQuitFromHomeNotify { BACK_TO_MY_WORLD }`, then `leave_world(Transfer(own))`; 052's
    `HomeVisitorKicked` is that leave without the notify (052 sent `KICK_BY_HOST`).
  - Tests: the visitor refusals, the judge's option and admission, `home_admits` consuming the
    allowance, the owner facts a fresh home takes, `can_back` in a home, and
    `JoinHomeWorldFailNotify` for a home fallback. The entry itself (scene, loading, leave) is
    in-game only.
- [11-22-2026] (00:05:12) Built on `feat/game-home-entry` as designed above: `coop/home_entry.rs`,
  `admit`'s home branch, `JoinHomeWorldFailNotify` on a home fallback, the home quit for
  `BackMyWorldReq` and a waypoint out, `HomeVisitorKicked`, and the retcodes
  `HOME_IN_TRY_ENTER_PROCESS`, `HOME_IN_COMBAT` and `HOME_IN_DUNGEON`. Tests seen failing first:
  `a_visitor_in_a_dungeon_or_on_the_move_is_refused`, `another_players_home_needs_a_friendship`,
  `a_friend_is_turned_away_by_the_homes_option`, `a_home_without_a_realm_takes_nobody_in`,
  `an_allowed_friend_arrives_once_at_the_exteriors_born_pose`,
  `the_owner_comes_home_past_its_own_refusing_option_to_the_main_house` (the last two on the test
  pack), `everyone_in_a_home_quits_it_with_back_my_world_the_owner_too` and
  `a_home_transfer_that_fell_back_names_the_home_in_its_fail_notify`. Still open in the home task:
  node's claim and release, the dbgate load and the home save (a home is lost at its idle unload or
  a restart), a home hosted on another game (`home.enter`), asking an online owner under
  `NEED_CONFIRM` (no 7.2 id for `PlayerApplyEnterHomeResultReq`), and `ExitHome` as the enter reason
  back from a home (the return uses `TeamBack`, as the own-world admission does not know where the
  player came from). Not run in-game.
- [11-22-2026] (01:18:14) Review fixes on `feat/game-home-entry`:
  - `visitor_refusal` checks in official order (combat, match, dungeon, gallery, quest with its
    ids, pending try or move, friendship), with the retcodes `HOME_IN_MATCH`,
    `HOME_ANY_GALLERY_STARTED` and `HOME_QUEST_BLOCK_HOME`.
  - `TryingHome` marks the pending try (9722 for a second one until it times out after 10 s);
    `settle` drops a verdict without its try, reruns `visitor_refusal` on an allowed one, and
    keeps the player's big-world spot as the return location (official `setMyCurSceneId`).
  - world-scene's `Resume` from a saved scene of the other world kind (a save made in a home)
    goes to `prev_*`, else the main scene, which also rescues saves holding a home scene.
  - `start_home` applies the owner's facts before `apply_pending`; a home visitor's arriving slot
    is freed once it enters.
  - Tests seen failing first: `resume_from_a_home_scene_returns_to_the_previous_big_world_point`,
    `resume_from_a_home_scene_without_a_previous_point_goes_to_the_main_scene`,
    `a_visitor_in_a_match_is_refused_before_its_dungeon`,
    `a_second_try_waits_for_the_first_until_it_times_out`,
    `a_verdict_without_its_pending_try_is_dropped`,
    `an_allowed_verdict_is_refused_after_the_visitor_went_into_a_dungeon`,
    `an_allowed_verdict_keeps_the_spot_a_resume_from_the_home_comes_back_to` and
    `a_queued_first_realm_gives_way_to_the_owners_realm_and_trust_rank`. Still open: node's home
    claim (a home entry can reach a game without the home when more than one runs), the home save.
    Not run in-game.
- [11-22-2026] (03:03:57) Design for `feat/game-home-save` (the home save pipeline):
  - `runtime::HomeHosts` on `RuntimeEnv`: a per-owner `tokio` lock holding the last home world
    started, and the epochs node granted here until each is released (re-announce reads these).
  - `start_home(env, owner, facts) -> Result<WorldHandle, HomeError>` under the owner's lock: a
    live home world takes the facts and pending calls as before. Else it waits for the last world
    to finish (its stop save is queued by then), `R.node.home.claim(owner)` (`HostedElsewhere`
    returns the game), then the newest unacknowledged home save in the `SaveQueue`, else
    `R.dbgate.home.load(owner)`. A home with no row and no owner facts releases the claim and is
    `HOME_TARGE_PLAYER_HAS_NO_HOME`. Then `get_or_start`, `open_home` and `restore_home`,
    `HomeClaim { owner, epoch, version }`, the save timer, the facts and pending calls. A failed
    load or restore releases the claim and stops the world.
  - Saving (`coop/home_save.rs`): `AggregateKey::Home(owner)`, `SaveBody::Home`, `home.save`;
    every `save_interval` on a wall timer on the home root a dirty home saves at
    `HomeClaim.version + 1`. The world task's stop always saves it with
    `AfterAck::ReleaseHome { epoch }`; the ack publishes `R.node.home.release(owner, epoch)` under
    the owner's lock, skipped when a newer home world of the owner already runs here. A refused
    home save re-dirties a running home; a foreign one is only logged (the owner is not kicked).
  - `envelope.rs`: `HOME_FORMAT`, `encode_home`, `decode_home`, `seal_home`, `open_home`.
  - Re-announce sends each held claim as `AnnouncedHomeBody { owner_uid, home_epoch }`.
  - `HostedElsewhere` in `EnterHome`: `R.game.{C}.home.enter` (`HomeEnterReq`); game C starts the
    home if need be and answers with `judge_entry`; an allowed reply transfers the visitor to the
    home as before (node routes `TransferToHome` to C). The drop unload stays unbuilt.
  - Tests: the home envelope round trip and golden bytes, `send_home`'s ack, `start_home` claiming
    and loading (a new home, a saved one, a queued save over the row, `HostedElsewhere`, no home
    without facts releasing), the cadence save at version + 1, the stop save releasing after the
    ack (and not while a newer world runs), re-announce listing claims, `home.enter` judged on
    the hosting game, and a furnished realm saved, unloaded and started again keeping its layout.
    The realm surviving its idle unload and a restart is in-game only.
- [11-22-2026] (03:26:23) Built on `feat/game-home-save` as designed above, with the home saving
  every `[game.login_save] home_save_interval_ms` (300 s, 031's official
  `home_timer_save_time_interval`), not the player's interval. `HomeError` and `host` live in
  `coop/home_save.rs`; the release and re-announce halves in `coop/home.rs`; `CoopService` serves
  `home.enter`. A home that never saves since its stop save was refused keeps node's claim here
  until the server goes (agent pick: release only after an ack, as above). `home.enter` carries no
  requested spot (`HomeEnterReq` has no field for it), so a visitor of a home on another game
  arrives at the exterior's born pose; the hosting game counts the owner online only when the
  owner is on it. Tests seen failing first: `a_new_home_is_claimed_at_version_zero_with_the_owners_facts`,
  `an_offline_owner_without_a_saved_home_has_none_and_the_claim_is_released`,
  `a_home_hosted_on_another_game_is_not_started_here`,
  `a_dirty_home_saves_one_version_up_and_a_clean_one_not_at_all`,
  `the_stop_save_releases_the_claim_only_once_acknowledged`,
  `a_furnished_realm_saved_at_its_stop_keeps_its_layout_when_loaded_again`,
  `a_home_started_again_before_its_stop_save_landed_takes_the_queued_save`,
  `a_saved_home_row_is_restored_at_its_version`, `the_hosting_games_answer_is_the_visitors_verdict`,
  `a_home_enter_from_another_game_is_judged_on_the_home_hosted_here`,
  `a_node_restart_reannounces_each_home_claimed_here`,
  `a_home_save_is_sealed_and_acknowledged_with_its_release`, the four home envelope tests and
  `the_home_saves_every_five_minutes_unless_configured`. Still open: the drop unload (open
  questions 1 and 2), asking an online owner under `NEED_CONFIRM`, and `ExitHome` as the reason
  back. Not run in-game.
- [11-22-2026] (04:00:14) Review fixes on `feat/game-home-save`:
  - The release after a home save skips while a home world or a later home save of the owner is
    on this game, and releases the epoch the game holds; `AfterAck::ReleaseHome` carries none.
    A failed restore keeps the claim while a queued home save waits, so a stop save under way
    can't be overtaken by another game loading an older row.
  - Node grants every home claim at a new epoch, the holder's re-claim included (028), so a
    release published just before a re-claim can't remove the renewed entry.
  - A home save meeting a newer row (`SaveEvent::Foreign`) releases the claim the same way, as
    node has already handed the home on; a refused one still keeps it.
  - `serve_enter` starts a home not live here from its owner's facts when the owner is online on
    this game, as the local verdict does.
  - Tests seen failing first: `a_release_waits_for_the_stop_save_queued_behind_the_acked_one`,
    `a_queued_stop_save_that_fails_to_restore_keeps_the_claim_until_it_lands`,
    `a_foreign_stop_save_drops_the_claim`,
    `a_home_enter_for_an_online_owner_without_a_saved_home_starts_from_its_facts`,
    `a_claim_by_the_hosting_game_is_granted_at_a_new_epoch` (028), and, against a broken build,
    `a_home_root_waits_for_the_home_save_interval` (031's name, in `coop/home_save.rs`) and
    `a_home_claimed_elsewhere_is_entered_there` (two games on one bus through `Coop::apart`).
  - Still open: a visitor's game may now host the home while the owner is online on another
    game; the owner's home facts changed there (friend enter option, unlocks, nickname) reach
    only that game's `home_pending`, so the hosting game judges visitors on stale facts until the
    home unloads, and `home.enter` carries no owner facts. Either route `HomeFact` calls through
    `node.home.locate` to the hosting game, or carry the owner's facts in `HomeEnterReq` (a
    protocol change). New unticked in-game check: a visit across two game servers. Not run
    in-game.
- [11-22-2026] (11:13:03) Task boxes synced with main: the `GetPlayerMpModeAvailabilityReq` rework
  ticked (`src/open-shen-game/src/coop/apply.rs` over `availability.rs`). Docs only.
- [11-22-2026] (11:47:09) Flaky-test fix on `fix/game-coop-leave-flake`:
  `a_host_disconnect_keeps_the_guests_for_the_120_s_hold` answers saves through the whole hold
  (up to a second before the kick), so no save backs off past `Coop::transferred`'s wait;
  `Coop::pass` sleeps instead of advancing paused time. No in-game check.
- [11-22-2026] (11:35:07) `apply_ttl_ms` is 10000 on `fix/game-coop-apply-ttl`, recovered at
  runtime: the run-out check with two 7.2 clients (`coop/INDEX.md`, ticked 11-20) saw the host's
  prompt auto-reject after 10 s. The expiry timer starts as the notify leaves, so it can now land
  before the host client's own decline, which is then answered `FAIL`; the run-out check is
  unticked until a client shows that is harmless. Test: the config default, seen failing first;
  `a_repeat_apply_does_not_notify_twice` and
  `a_result_after_the_applying_window_still_reaches_the_guest` now give the host a 20 s
  `apply_ttl`, since both need an apply that outlasts the 10 s applying window. Not run in-game.
- [11-22-2026] (12:49:36) Built on `feat/game-coop-slot-timer`: official `PlayerWorld::onTimer`'s
  300 s slot timer. `arrived` opens a slot (`PreEntered`: nickname, `until`, `timed_out`) and a
  timer on the world root; `slot_expired` sends the others `STATE_TIMEOUT` and ends the slot, or,
  for a guest still here, marks it timed out and defers its leave to its own world, whose `left`
  then ends it without `PlayerLeftWorld`. `left` no longer sends the timeout itself. Agent picks:
  the guest sent home by the timer gets no quit notify (official never sends it anywhere, and it
  never joined the world); `SLOT_TTL` is a constant, not config, as official's 300 is. Not built:
  the open slot of a guest that left counting toward the four players and blocking single mode, as
  official's slot map does. Tests seen failing first:
  `a_guest_gone_before_its_world_enter_raises_no_leave_and_times_out_after_300_s` (the renamed
  timeout test), `a_guest_still_unentered_after_300_s_times_out_and_leaves_without_a_leave_line`,
  `a_guest_arriving_again_gets_a_fresh_300_s_slot`. Not run in-game.
- [11-22-2026] (12:58:13) Built on `feat/game-coop-listing-facts`: the 1248 listing condition.
  `SceneRow` reads `mpType` as `SceneMpType` (7.2 sets it on two rows, scene 1068 single player),
  and `enterable` refuses a current or destination scene of that type with
  `MP_OWNER_IN_SINGLE_SCENE` (1248, added to `Retcode`) before the no-scene check, as official
  `checkMpSceneEnterable`. The other listing conditions still have no fact here: 1240, 1233 and 1251
  are scene play components official reads off the scene (multistage, gallery awaiter, transfer
  guard), 1226 the mp block end time, 1210 the session state (`&World` still holds none), 1227 and
  1235 the battle and draft components. Tests seen failing first:
  `a_scene_row_reads_its_mp_type_and_defaults_without_one`,
  `a_player_in_a_single_player_scene_is_unlisted`, and with the 7.2 pack
  `the_real_pack_marks_the_bartender_room_single_player`. Not run in-game.
- [11-22-2026] (17:29:47) The quit to single calls 051's `on_quit_mp_mode` (official
  `onQuitMpMode`) after the mode flag notify, with the `world-play` feature. Wiring, no test.
- [11-22-2026] (19:14:28) On `feat/world-home-rest` (052): `home_save::owner_left` saves a dirty
  home on 052's `HomeOwnerLeft`, registered by the seam's home glue. Test
  `the_owner_leaving_saves_a_changed_home_without_waiting_for_the_timer`. Not run in-game.
- [11-22-2026] (23:57:39) On `fix/game-coop-matched-join-answer`, 071's report built as official
  3.4 `onGuestUnitAgreedResultNotify` and `onPlayerApplyEnterMpAfterMatchAgreedNotify`: the
  guest's world checks the guest, then asks the host's game over the new `R.game.{id}.mp.match_join`
  (`MpMatchJoinReq/Rsp`); the world holding the host runs `host_refusal` (own world, in a match of
  that type, `multi::mp::enterable`, free slots, world level), allows the guest for `enter_ttl`
  and turns multiplayer on a pass, else answers `REASON_TARGET_SCENE_CANNOT_ENTER`; the guest
  relays the answer and moves only on a success. A dungeon host no longer pre-approves agreed
  guests (official has no such step), so no join can arrive before its allowance. Agent picks: a
  host not online or not answering is `REASON_TARGET_SCENE_CANNOT_ENTER`; a success for a guest
  that may no longer leave turns into `REASON_SELF_MP_UNAVAILABLE`. Not built: the host unit
  removal on an unenterable world (no `MP_UNAVAILABLE` remove reason in 037), the match server id
  and data version checks. Tests seen failing first (listed under Tests);
  `a_matched_guest_on_another_game_joins_once_its_host_agrees` already passed against the stubs,
  as the old executor moved the guest without asking. Not run in-game.
- [11-22-2026] (23:48:12) Built on `feat/game-coop-unlist-held-owner`: the 1210 listing
  condition. `save`'s `detach_and_hold` (the reconnect hold and a held abort) calls
  `mp::on_detach`, which marks the player `Disconnected`; `enterable` refuses it with
  `MP_PLAYER_DISCONNECTED` (1210, added to `Retcode`) after the full world check, as official
  `checkMyWorldEnterable` orders `isConnected`, so the owner leaves the directory in the settle
  after its disconnect instead of at the grace end. The rebind's `Login` hook clears the marker
  and relists. `NO_ENTER` (1205) still holds a listing that is up. Tests seen failing first:
  `a_disconnected_owner_is_unlisted_until_it_logs_in_again`,
  `no_enter_keeps_a_disconnected_owners_listing_held` and, on the in-process broker,
  `a_host_disconnect_takes_it_off_the_directory_before_the_hold_ends`. Not run in-game.
- [11-23-2026] (02:48:00) On `fix/multi-mp-listing-version`, two human answers (11-23-2026). 037
  open question 1, "Per-uid version": `multi/mp.rs` stamps every update and removal with
  `MpStatusVersion`, the login epoch and `StatusVersion`'s count (`begin_session` from `enter_world`
  and `rebind`, restarting only at a new epoch; `unlisting` stamps a leave's removal before the
  extract, so `on_leave` drops its unused `reason`). Open question 4, "Leave guest out":
  `admit::arrived` marks the guest world-scene's `Unentered`, which 041's `field_players` leaves out
  until the guest's `join_scene`, and the `ChangeMpTeamAvatarReq` share (`seam/team.rs`) reads the
  same count. Tests `each_status_counts_up_within_the_login_epoch`,
  `a_new_epoch_restarts_the_count_and_the_same_epoch_keeps_it`,
  `a_leave_unlists_a_listed_player_after_its_last_publish`,
  `an_arriving_guest_is_left_out_of_the_field_count` and the logout removal's stamp in
  `a_logout_takes_the_player_off_the_directory` seen failing against `todo!()` first. In-game checks
  added, not run.
- [11-23-2026] (03:55:00) Fix review on `fix/multi-mp-listing-version`: `begin_session` restarts
  the count only at a strictly newer epoch, so a rebind carrying an older one keeps the newer
  count (`an_older_epoch_keeps_the_newer_epochs_count`); the `ChangeMpTeamAvatarReq` share reads
  041's `field_players_counting`, so a loading guest beside its host gets 2, not 10
  (`a_guest_on_its_way_in_counts_itself_for_its_own_share`); transport pins `MpStatusVersion` and
  both versioned notifies with golden bytes. Tests seen failing first, the golden ones excepted.
  Not run in-game.
- [11-23-2026] (05:42:19) M6 exit run, clause 7: the host's 7.2 Exit to Login Interface sent
  `PlayerForceExitReq` (22134), which v72 did not map, so the host left by the disconnect path and
  the guest went home only after the two-minute hold. Mapped in the protocol and handled in 031's
  `save::on_force_exit` as a `Logout` leave, which sends the guest home at once
  (`KICK_BY_HOST_LOGOUT`). No change here; in-game check on `save/INDEX.md`, not run.
- [11-23-2026] (08:52:22) Built on `feat/game-coop-home-enter-target-facts`, the lead's pick for
  the cross-game half of the home entry: the target and the owner's facts travel in `HomeEnterReq`
  (`target`, `target_point`, `owner_facts` as `HomeOwnerFacts`), not a `HomeFact` route through
  `node.home.locate`. The visitor's game sends the requested spot, and the owner's facts when the
  owner is the visitor or is online there; `serve_enter` applies carried facts to the home, live
  or not, before `judge_entry` with the requested target, and counts the owner online when facts
  came. Facts of an owner online on a third game still miss the home, and `NEED_CONFIRM` stays
  unbuilt. Tests `the_requested_spot_and_the_owners_facts_survive_home_enter`,
  `a_home_enter_from_another_game_lands_on_the_spot_it_asked_for` and
  `a_home_enter_judges_on_the_owners_facts_it_carries` written against `todo!()` stubs. New
  unticked in-game check on `coop/INDEX.md` (two clients, two game servers). Not run in-game.
- [11-23-2026] (09:01:12) On `feat/game-match-m6-m7-closure-gaps`: the listing conditions 1240
  (a hide and seek or char amusement play in the player's scene), 1235 (a draft invite out) and
  1233 (a gallery running in the world, official `isForbidOtherPlayerEnter`), in official's order.
  Official's other 1233, the gallery transfer awaiter, is set only by island party galleries,
  which are not built, so it stays open with 1251, 1226 and 1227. The draft test was seen failing
  first; the gate passed (fmt, workspace clippy, the touched crates' tests). In-game check
  recorded, not run.
- [11-23-2026] (12:53:28) `apply_ttl_ms` defaults to 15000: a 5 s margin past the 7.2 client's
  10 s apply prompt (margin size an agent pick), so the host client's own decline when its prompt
  runs out reaches a pending apply and is answered `SUCC`, and the guest sees `PLAYER_JUDGE`
  instead of the expiry's `SYSTEM_JUDGE`. The key stays overridable. Tests: the config default,
  and `a_decline_as_the_clients_ten_second_prompt_runs_out_is_answered`. The run-out check in
  `coop/INDEX.md` is reworded for the margin, still not run.
- [11-23-2026] (14:15:39) Client recovery batch 7 (009): the 7.2 client sends
  `PlayerApplyEnterHomeResultReq` as 7623 with `apply_uid` 3 and `is_agreed` 10, from the same
  apply type switch that sends the mp answer 4544 (the home world case). The v72 protocol maps it,
  but no handler is registered here, so asking an online owner under `NEED_CONFIRM` stays unbuilt.
  `PlayerApplyEnterHomeNotify` (24164) and `PlayerApplyEnterHomeResultNotify` (24268) were already
  mapped; the notify's 7.2 bool at 5 has no base field and no recovered meaning.
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: a repeat apply
  (after the guest's 10 s window, while the first is still pending for its 15 s) now replaces the
  pending apply and asks the host again, as official asks on every apply, instead of answering
  `QUEUED` silently and expiring with `SYSTEM_JUDGE` for an apply the host never saw. Test
  `a_repeat_apply_after_the_window_asks_the_host_again` replaces `a_repeat_apply_does_not_notify_twice`;
  failed first and passed the gate. In-game check recorded in `coop/INDEX.md`, not run.
- [11-23-2026] (16:41:48) `fix/world-home-batch7-follow-ups`: asking an online owner under
  `NEED_CONFIRM`, designed in step 4 above. New `coop/home_apply.rs` registers
  `PlayerApplyEnterHomeResultReq` (7.2 7623); `apply.rs` sends home applies and results there;
  `judge_entry` answers `Entry::AskOwner` instead of refusing, and `HomeEnterOutcome::QUEUED`
  carries an asked owner across games. Retcodes `HOME_APPLY_ENTER_OTHER_HOME_FAIL` (9737) and
  `HOME_WAITING_PRIOR_CHECK` (9742) join the types crate. Deviations: the owner's game skips
  official's PS and audit checks, an immediate refusal reaches the visitor as `TryEnterHomeRsp`
  9737 without the result notify, and an agreed visitor that no longer fits the home is refused
  with `SYSTEM_JUDGE` instead of the admission's own retcode. The state tests were seen failing
  on `todo!()` stubs first. Four unticked in-game checks on `coop/INDEX.md`, not run.
- [11-24-2026] (23:16:36) In-game failure R13-1 on `fix/game-realm-exit-reason`: a map waypoint
  out of the own realm entered Teyvat with `TeamBack` (53) and `ENTER_BACK`. Official 3.4
  `onSceneTransToPointReq` calls `jumpToScene` with `ENTER_REASON_TRANS_POINT` (42); from a
  `WORLD_HOME` it sends `PlayerQuitFromHomeNotify` (`BACK_TO_MY_WORLD`) and jumps into the own
  player world with that reason, and the type is `ENTER_JUMP` while `cur_world_owner_uid_` is the
  player (its own home), `ENTER_BACK` otherwise. `backMyWorld` (`BackMyWorldReq`, the realm's own
  leave) uses `ENTER_REASON_TEAM_BACK` (53) through the same `jumpToScene`; nothing in 3.4 sends
  `EXIT_HOME` (65). So `coop_reason` loses `from_home`, a return out of a home rides
  `Target::Own(Return)` (tunnel `TransferTarget.enter_reason` and `from_own_home`) and keeps the
  reason it began with, and 041's arrival into the own big world is `ENTER_JUMP` from the own
  home, `ENTER_BACK` from elsewhere. The realm's own leave keeps `TeamBack` and now enters as
  `ENTER_JUMP` too. Co-op returns (back, kick, host left, a friend's home) are unchanged. Tests
  seen failing on `todo!()` first. Unticked in-game checks on world-scene's and coop's
  `INDEX.md`, not run.
- [11-25-2026] (18:20:30) In-game fail B-27 on `fix/proto-v72-home-leave-request`: the realm's
  own leave sent 7.2 28289, undecodable. 009 now maps `BackMyWorldReq` on 28289 and
  `ChangeWorldToSingleModeReq` on the 6686 the co-op menu sends (Leaving and kicking).
  `leave.rs` answers both through one `back` step; `ChangeWorldToSingleModeReq` gets
  `ChangeWorldToSingleModeRsp`, where 6686 had `BackMyWorldRsp`. Tests
  `a_guests_single_mode_request_sends_it_home_after_the_response` and
  `the_hosts_single_mode_request_kicks_the_guest_then_turns_the_world_single`, seen failing on a
  `todo!()` stub first. The co-op menu's ticked leave checks (MP-27, MP-29, MP-30, PRO-79) are
  unticked to rerun with the new reply; PRO-296 and HOM-9 carry the new checks, not run.
- [11-25-2026] (17:23:59) In-game fail L10-7 (MP-28) traced in the 7.2 client: no server change. The
  client's `SceneKickPlayerNotify` handler toasts `UI_STC_KickedBySquadLeader` when `target_uid` is
  its own uid, and that key's English text is "World host has disconnected". Its
  `PlayerQuitFromMpNotify` handler sets the load screen text by reason: `KICK_BY_HOST` shows
  `ONLINE_REMOVED_BY_MASTER` ("Co-Op team has been changed, returning to your own world..."),
  `KICK_BY_HOST_LOGOUT` shows `ONLINE_HOST_LOGOUT`. `INFO_PLAYER_KICK_OUT` ("You have been removed
  from the team by the host") is not referenced by the client's C# code. Official 3.4 sends the same
  two notifies in the same order (quit first, then `Scene::kickPlayer`'s notify and the `TEAM_KICK`
  jump), so the guest's screen in the rerun is the 7.2 kick. MP-28's check is reworded to those
  texts, not run.
- [11-25-2026] (17:39:53) Checked on `fix/game-coop-lone-host-reconnect`: a host left alone in
  co-op stays multiplayer through a held relog (a console `relog` included), as official 3.4.
  Official clears `is_in_mp_mode_` only in `internalQuitMpMode` (the host's own quit, or a pending
  quit finishing in `onWorldPlayerChangeEvent`); a login inside `time_wait_reconnect`
  (`disconnectClientAndLogin`, `Player::login` with `is_relogin`) reuses the `PlayerWorld`;
  `onLogout` destroys it and `WorldBin` holds no mode, so a login after the hold starts single.
  Ours already does both, so no code changed: new unit test
  `a_lone_hosts_held_relogin_keeps_the_world_multiplayer` and MP-71's checks. Whether a lone host
  should get single-player quest progress anyway was answered (human, 11-28-2026): no, as
  official; single-mode quests wait for "Return to Single-Player", as built.
- [11-25-2026] (17:35:01) Design for `feat/game-home-owner-third-game` (HOM-15, an owner online on
  a third game). Official 3.4 never asks the owner's game: the visitor's game sends
  `ServerGetFriendEnterHomeOptionReq` to multi's social service, which answers the option and
  home availability from the owner's brief and `is_online` from the player status, and the home
  takes the rest of its owner's facts only at `Home::onOwnerPlayerEnter`. 036's social brief
  carries no home facts, so here the game the owner is online on is asked instead:
  - `R.game.{id}.home.owner_facts` (`HomeOwnerFactsReq { owner_uid }` to `HomeOwnerFactsRsp {
    facts }`, `facts` unset unless the owner is online on the answering game), served by
    `CoopService` from `owner_facts` on the owner's world.
  - `online_facts(env, owner)` reads the owner's facts on this game, else asks
    `R.node.player.locate` and, when it names another game, that game over `home.owner_facts`.
    `facts_game(here, located)` is the routing: no game, or this one (the owner between worlds
    here), means offline. A failed request is offline too, logged. It runs for a live home as
    well, since a home on another game than its owner's gets no `HomeFact` call.
  - The visitor's game carries the facts in `HomeEnterReq.owner_facts` from wherever they came;
    the hosting game reads them itself only when none came. On both sides the owner counts online
    exactly when facts came, so `NEED_CONFIRM` asks an owner on a third game instead of answering
    `HOME_OWNER_OFFLINE`, and `start_home` builds an unsaved home from them.
  - The owner logging off mid-visit changes nothing for visitors in the home (052's
    `visitors_stay_when_the_owner_logs_out`, as official); the next entry finds it offline and is
    judged on the saved home. An ask already sent waits out its 10 s apply window.
  - Tests first: `facts_game`, `serve_owner_facts` answering only for an owner online here, and,
    on two games on one bus, a home enter judged on the live facts of an owner on the other game
    (its option and nickname over the saved home's). The three-process run is an in-game check.
- [11-25-2026] (18:00:49) Built on `feat/game-home-owner-third-game` as designed above:
  `HomeOwnerFactsReq/Rsp` and `game::HOME_OWNER_FACTS` in transport, `CoopService` serving it,
  and `online_facts`, `facts_game`, `local_facts` and `serve_owner_facts` in
  `coop/home_entry.rs`; `verdict` and `serve_enter` count the owner online when facts came.
  Tests `the_owners_facts_are_asked_of_the_game_holding_it_never_of_this_one`,
  `a_facts_request_is_answered_only_for_an_owner_online_here` and
  `a_home_enter_judges_an_owner_on_another_game_on_its_live_facts` seen failing on `todo!()`
  stubs first. The facts still reach a home only at an entry: a change the owner makes on its
  own game while the home runs elsewhere stays in that game's `home_pending`. New unticked
  in-game check on HOM-15 (three game servers), blocked on a three-game setup. Not run in-game.
- [11-25-2026] (18:24:18) Design for `feat/multi-brief-home-option` (HOM-15 follow-up, an
  offline owner's option). Official 3.4 keeps `PlayerHomeBriefData` (`friend_enter_home_option`,
  `is_home_available` from open state 1500, and the audit's `last_save_time`, `prior_check_time`
  and module list) in the social brief; the owner's game sends it whole in
  `SyncPlayerBriefNotify` at login (`notifyAllData`), at logout (`onLogout`), on
  `onSetFriendEnterHomeOptionReq`, on `updateLastSaveTime` and on an audit pass. The visitor's
  game asks multi (`ServerGetFriendEnterHomeOptionReq`), which answers the option from the brief
  and `is_online` from the player status, the latter only under `NEED_CONFIRM`.
  - 036's `PlayerBrief` gains `home` (`PlayerHomeBrief { enter_option }`), filled by the game's
    brief publish, which already runs at login and logout and now also on
    `FriendEnterHomeOptionChanged`. Multi's merge (`brief::merge`): an older brief is dropped as
    before, a publish without `home` keeps the stored one, as `show_avatars` does.
  - The judging game, after `start_home` and only for an offline owner, peeks the owner's brief
    and sets its option on the home's card (`judge_started`); a missing brief or an unreachable
    multi leaves the saved option. An online owner keeps the live `home.owner_facts` path: the
    live facts also carry the realm, trust rank, unlocks and nickname `start_home` builds or
    refreshes a home from (official takes those at `Home::onOwnerPlayerEnter`, which never runs
    for a home on another game than its owner's), and its live option is never older than the
    brief, so the answer is the same.
  - Left out: `is_home_available` (an owner without open state 1500 has no saved home, which
    already answers `HOME_TARGE_PLAYER_HAS_NO_HOME`), and the audit fields (no home audit here).
  - Tests first: `brief::merge` (older dropped, newer replaces the option, a homeless publish
    keeps the stored home), the game brief carrying the option and an option change marking it,
    and an offline owner's home judged on its saved option, then on the published
    `NEED_CONFIRM` (`HOME_OWNER_OFFLINE`), then on the published `DIRECT` (allowed).
- [11-25-2026] (19:00:35) Built on `feat/multi-brief-home-option` as designed above: common's
  `PlayerHomeBrief` on `PlayerBrief.home` (20), multi's `brief::merge`, the game's brief carrying
  the option and republished on `FriendEnterHomeOptionChanged`, and `judge_started` with
  `briefed_option` in `coop/home_entry.rs` (seam `home.rs`'s `set_enter_option` shared with the
  option change). Tests `a_newer_brief_replaces_the_home_option_and_an_older_one_is_dropped`,
  `a_brief_without_home_facts_keeps_the_stored_ones`,
  `the_brief_carries_the_friend_option_and_a_change_republishes_it` and
  `an_offline_owners_home_is_judged_on_the_option_its_brief_published` seen failing on `todo!()`
  stubs first. New HOM-107 with an unticked in-game check; not run in-game.
- [11-25-2026] (19:03:35) Prop `IS_MP_MODE_AVAILABLE` after L11-5, on `fix/game-mp-available-prop`.
  The 0 was official. The console `quest clear 407` reran the accept conds, which accepted 39404
  (its cond, 39401 finished, held); 39404 has `isMpBlock`, so the prop went to 0 as official
  `Quest::onStart` and `refreshMpModeAvailability` do. It came back at the relog because 39404's
  fail cond `QUEST_CONTENT_ENTER_MY_WORLD` (scene 3) failed it at `PostEnterSceneReq` and its fail
  exec rolled main 394 back: official `postEnterScene` refreshes, then `triggerEnterSceneEvent`
  raises `EnterMyWorldEvent`, and the fail refreshes again, so official sends 1 at the same
  moment. The login burst's 0 matches official too: `PlayerQuestComp::onLogin` runs
  `refreshQuestComp` (accepting by cond) before `PlayerMpComp::notifyAllData` reads
  `checkMpModeAvailability`, and 39404 was live by then. hk4e-sources' full condition list is
  `IsMpOpen` (const value), then by component the avatar team lock, the `isMpBlock` quests (GM
  bypass), the dungeon, the scene (a gallery started or a single-player scene in the own world),
  the mp block end time and activities; no open state or prologue check. Its refresh triggers are
  `beginEnterScene`, `postEnterScene`, quest start, finish, fail, remove and `refreshQuestComp`,
  the team unlock, the GM command, the music game and `onMpUpdateTimer`. The built conditions and
  triggers already match, so no code changed; the avatar lock, scene, mp block and activity
  checks stay unbuilt. The 0 on every login of uid 100000012 is quest side: our rollback keeps 39401 finished when its accept conds fail ("only its progress
  resets"), where official `internalRollbackParentQuest` removes it and accepts it again unforced,
  and the login rollback (`tryRollbackAllParentQuest`, every live parent with a
  `min_rewind_quest`, run in `refreshQuestComp` before the cond accepts) is not built, so 39404 is
  accepted again at each login and fails at each scene entry. Left for 058. New tests
  `the_login_burst_sends_mp_mode_off_while_a_blocking_quest_runs` and
  `a_failed_blocking_quest_flips_mp_mode_back` pin both halves; each was seen failing against a
  broken burst value and a fail that kept blocking. New unticked in-game check on MP-1. Not run
  in-game.
- [11-25-2026] (19:17:45) WLD-243 on `feat/world-gadget-chain-items`: the reward point readers,
  as official 3.4. `judge::can_kick` refuses a guest a reward point still holds with
  `MP_GUEST_HAS_REWARD_REMAINED` (1229, official `checkKickPlayer` after its dungeon check), so
  `quit_mp` (official `checkKickAllPlayer`) refuses with it too and the host's refusal stays
  1230. `judge::quit_mp_valid_time(world, uid)` (official `getQuitMpValidTime` over
  `getRewardPointLatestReservedTimeForAllPlayer`): 0 unless `uid` owns the world, it is
  multiplayer and holds more than one player, else the latest reserved time of every guest.
  `ChangeWorldToSingleModeRsp` carries it on a refusal, `GetWorldMpInfoRsp` always. Official's
  scene play and co-op play battle zero is not modelled. Tests seen failing on `todo!()` stubs
  first: `a_guest_a_reward_point_still_holds_cannot_be_kicked`,
  `only_a_host_in_co_op_waits_for_its_guests_last_reward_point`. In-game checks on WLD-243
  unticked, not run.
- [11-25-2026] (23:41:54) In-game L12-3 on `fix/game-login-never-resumes-other-home`: a home
  visitor's console `relog` rebinds in the friend's home world it is held in, as official 3.4
  `reloginInHomeWorld` (any home world, whoever owns it) and as MP-18 for a co-op guest; not
  changed. A login after the hold enters the own world at the spot the visit started from (041's
  progress note). In-game checks on WLD-9 and HOM-64 unticked, not run.
- [11-26-2026] (07:57:43) In-game L13-1 on `fix/game-coop-host-world-data-notify`: checked
  against official 3.4, nothing changed. The host does get the multiplayer flag: `to_multi` sends
  it to the whole world at the first guest's world enter, as `setIsInMpMode` ->
  `notifyWorldPropData` -> `notifyAllPlayer`, and the run's log holds it for the host before its
  in-place jump. `setIsInMpMode` notifies only on a change, so a later join and every leave send
  none; the leave's flag at 0 the guest got is its own world's enter burst. Official appears the
  guest's avatar at its `EnterSceneDoneReq` (`Player::enterSceneDone`'s `entityAppear`) and
  `Scene::playerEnter` sends the team update at `SceneInitFinishReq`, both before the guest's
  `PostEnterSceneReq` clears its loading screen, and the toast rides the spawn as decided above.
  The world turns single only in `internalQuitMpMode`, from `changeMyWorldToSingleMode` or from
  `onWorldPlayerChangeEvent` while a quit is pending, so a world the last guest left stays
  multiplayer until the host returns to single-player, as here. The WLD-27 checks are reworded to
  that behaviour; in-game, not run.
- [11-26-2026] (06:15:28) On `feat/world-scene-vision-and-quest-spawn`, the four listing
  conditions left (MP-7) checked against official 3.4; none has a fact here or a small official
  way to add one, so none is built:
  - 1233, `SceneGalleryComp::isForbidPlayerEnterBySceneTransferAwaiter`: the base awaiter's
    `isForbidPlayerEnterMyWorld` is false; only `IslandPartyDraftGallerySceneTransferAwaiter`
    forbids, and island party draft galleries are not built.
  - 1251, `SceneTransferGuardComp::checkMpSceneEnterable`: a guard starts only from the coin
    collect activity (a stub here) and the brick breaker and lantern rite boat multistage plays
    (not built; 051 builds hide and seek, char amusement and mechanicus).
  - 1226, `getMpBlockEndTime`: set only by an operator feature block (`FeatureBlockInfo` type 2
    at login, `ServerBlockPlayerMpNotify`, which also sends `MpBlockNotify`, removes a match unit
    and returns the player to its world); this server has no feature block, a feature of its own.
  - 1227, `PlayerScenePlayComp::checkHasBattleWithDirectType`: scene play battles cannot start on
    7.2 (051 Progress 11-22, client recovery).
- [11-26-2026] (06:47:24) L15-7 on `fix/home-visit-late-answer`: an owner answering a home visit
  request 10.1 s after the notify (the 7.2 owner client's own decline when its popup runs out) got
  `PlayerApplyEnterHomeResultRsp` -1. Official 3.4 `getApplyPlayerAppId` compares whole `getNow`
  seconds (`now <= since + 10`), so its window is 10 to 11 s; `HomeApplies` compared milliseconds
  and dropped that answer. It now compares whole seconds. Official flow, rechecked: the visitor
  gets no `TryEnterHomeRsp` while the owner decides; accept is the result notify then
  `TryEnterHomeRsp` 0 and the transfer; refuse is the notify then 9737 (9742 for `PRIOR_CHECK`);
  owner offline is 9719 at once; when the visitor's `home_apply_timer_` (10 s, `startS(10)` on the
  200 ms player unix timer) ends, `onApplyEnterHomeEnd` only clears the flag and sends nothing, and
  a result arriving after it is dropped (`is_applying_enter_home_ is false`); an owner answer past
  its window is -1 with nothing sent to the visitor. So the owner's run-out decline, which reaches
  the visitor about 10.1 s after its timer started, is dropped by official too unless the 200 ms
  tick fires late; `ApplyingHome` starts after `MpApplyRsp` returns, slightly later than
  official's, and stays at 10 s. Not built: a reply to the visitor when its window runs out
  (official sends none and 7.2 has no retcode for it); a human decision. Tests:
  `an_answer_in_the_eleventh_whole_second_still_counts`,
  `an_answer_in_the_twelfth_whole_second_finds_no_apply`, seen failing first. In-game, not run.
- [11-26-2026] (13:46:31) On `feat/world-scene-player-rtt-notify`, `WorldPlayerRTTNotify` (MP-72),
  as official 3.4 `notifyAllPlayerRttInfo`, which `PlayerWorld::onTimer` and
  `HomeWorld::onTimer` both run once a second: world-scene's `players.rs` lists each player
  holding a peer with its `PlayerRtt` (the gate's KCP rtt, stamped on `PingReq` and
  `SceneInitFinishReq` as official, 041) and sends it to the whole world on a 1 s wall timer from
  `plugin.rs`, which every world kind starts. Official sends it with one player too, and never
  with an empty list. A player without a stamp reports official's initial `rtt_` of -1, a `u32`
  4294967295. 7.2 numbering (cmd 28137, list 5, uid 10, rtt 5) was already mapped. Tests: the
  timer's period and recipient, peer order and the unstamped value; the co-op list's ping is an
  unticked check.
- [11-26-2026] (15:14:32) On `feat/game-coop-listing-conditions`, the four listing conditions left
  (MP-7) rechecked against official 3.4 and this server; none has a source here, so nothing is
  built and MP-7 is now blocked on those features (CHECKLIST section 4):
  - 1233: both forbidding awaiters are island party ones.
    `IslandPartyDraftGallerySceneTransferAwaiter` (any uid while active) comes from
    `PlayerDraftComp`, and feature-match refuses an island party draft as an activity;
    `IslandPartyMatchGallerySceneTransferAwaiter` (a uid outside its set while active) comes
    from `prepareAutoStartGalleryOnGeneralMatchSucc`, and here a general match success starts
    no play (`seam/matched_play.rs`).
  - 1251: `startTransferGuard` is called only by `CoinCollectActivity` (activities are stubs), the
    brick breaker and lantern rite boat multistage plays (not built) and an official GM command;
    the coin collect gallery world-play builds never starts one.
  - 1226: `setMpBlockEndTime` only from `fromFeatureBlockBin` (`FeatureBlockInfo` type 2) and
    `onServerBlockPlayerMpNotify`; the admin ban here is a login ban, not a co-op block.
  - 1227: `checkHasBattleWithDirectType` reads the owner's open scene play battles, which cannot
    start on 7.2 (051 Progress 11-22, client recovery).
- [11-26-2026] (18:40:00) on `fix/game-coop-join-kick-world-hold` (V1-2, PRO-226):
  `JoinPlayerSceneRsp` was never sent. The agreed apply result started the guest's transfer, so
  the guest's `JoinPlayerSceneReq`, which the 7.2 client sends on that result, reached a world it
  had already left. Official 3.4's `onPlayerApplyEnterMpResultNotify` only notifies, and
  `onJoinPlayerSceneReq` moves the guest: 104 without a current avatar, 102 when it is dead, else
  on another gameserver a `PLAYER_TRANSFER` logout queued behind the response, answered
  `JOIN_OTHER_WAIT` (509), or on the same one `joinPlayerScene` answered 0. Every join here is a
  transfer, so ours follows the other-server branch: the result only notifies, and the request
  answers 509 and defers the guest's `leave_world`, so the response goes out first; the host's
  admission still decides at the transfer login. The match join's own move is unchanged. Test
  `an_agreed_guests_join_request_is_answered_then_moves_it`, seen failing first; the co-op tests
  that join now send the request after the result. In-game check under PRO-226, not run.
- [11-28-2026] (07:40:34) Coverage sweep of the 27 open items against main
  (`docs/plan-sweep-056-033-032`). No item is a GAP, so no code changed.
  - STALE, the 25 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under MP-9 to MP-59 and HOM-9 to HOM-90, where their state lives (most are ticked
    there, none here). The list now names the catalogue features per file.
  - BLOCKED, kept open: unloading a dropped home (Open questions 1 and 2, unanswered); the
    listing conditions 1233, 1251, 1226 and 1227 (MP-7), rechecked: no island party draft
    gallery, transfer guard, feature block or scene play battle exists on main yet.
- [11-28-2026] (11:43:19) On `fix/game-mp-join-fail-in-dungeon-retcode` (MP-14): a guest
  arriving while its host was mid-transfer into a domain got `JoinPlayerFailNotify` 1212, since
  `host_admits` read the host's missing `ScenePresence` (gone from `EnterSceneReadyReq` until
  `SceneInitFinishReq`) as a host not in its world. Official `checkMpSceneEnterable` answers 1248
  (`MP_OWNER_IN_SINGLE_SCENE`) when the current or the destination scene is
  `SCENE_MP_SINGLE_PLAYER_SINGLE_MODE` and -1 when there is neither, then `checkMyWorldEnterable`
  answers 1236 only when the host's current scene is a dungeon of a single-player world
  (`isInDungeon` never reads the destination). Before `EnterSceneReadyReq` the current scene is
  still the big world, and until `SceneInitFinishReq` there is none, so official admits the guest
  in both windows, and accepts an agree: `joinPlayerScene` takes the host's destination while it
  is in transfer, else its current scene, swaps a dungeon for the host's main world scene and
  joins at the host's spot there, or at the destination position for a big world destination.
  `host_takes_guests` now runs those scene checks first (one helper with the mp listing's
  `enterable`) and refuses 1236 on the current scene only; `host_admits` (and a guest's relogin)
  join a host bound for a dungeon at the big world spot it left, a host bound for a big world
  spot at that spot, and answer 1212 only for a host missing from its world. The 7.2 client has
  no text for any of these codes. Tests
  `a_host_bound_for_a_dungeon_before_ready_is_joined_in_the_big_world`,
  `a_host_between_ready_and_init_finish_is_joined_where_it_left_the_big_world`,
  `a_multiplayer_host_bound_for_a_dungeon_is_joined_where_it_left_the_big_world`,
  `a_host_moving_between_big_world_spots_is_joined_at_its_destination`,
  `a_host_in_no_scene_and_no_transfer_fails_the_join`,
  `a_host_on_its_way_into_a_dungeon_can_still_agree` and
  `a_host_in_or_bound_for_a_single_player_scene_fails_the_join_as_single_scene`, seen failing
  first; `a_host_alone_in_the_dungeon_it_was_bound_for_fails_the_join_as_in_dungeon` pins the
  unchanged 1236 once the host's dungeon has loaded.
- [11-28-2026] (12:44:36) On `fix/game-coop-blacklist-refuses-apply` (MP-5, L26-3): a host
  entering freely admitted an applicant it had blacklisted, since neither side checked a
  blacklist. Official 3.4 refuses on both: `onPlayerApplyEnterMpReq` answers 1224
  (`RET_MP_PLAYER_IN_BLACKLIST`) when the target is on the applicant's own blacklist, after the
  self check and the 1226 mp block, before `checkMpModeAvailability`; `onPlayerApplyEnterMpNotify`
  refuses with `PLAYER_IN_BLACKLIST` (7) after the host lookup and the data version check and
  before the scene, slot, match and setting checks when any player in the host's world blocks
  the applicant or is on the applicant card's `blacklist_uid_list`. Both are built in that
  order (Applying and accepting, above), and the apply notify's card now carries the applicant's
  blacklist. The blacklists are 066's cache, so without `feature-social` only the card's list
  refuses. Tests listed under Tests, plus
  `an_applicant_whose_card_blocks_the_host_is_refused_without_asking`, seen failing first.
  In-game: MP-5's blacklist check (rerun) and MP-9's new 1224 check, not run.
- [11-28-2026] (13:18:31) On the same branch, after review: the 1224 check moved out of the checks the
  agreed-result and match-join rechecks share, so those run as `guest_can_still_join` and admit
  a guest who blocked its host after applying or matching, as official's rechecks do (they read
  only the scene, `checkMpModeAvailability` and `isInMpMode`).
  `an_agreed_result_admits_a_guest_who_blocked_the_host_after_applying` seen failing first.
- [11-28-2026] (17:53:02) On `feat/feature-home-answered-decisions` (HOM-14), open questions 1
  and 2 answered (human): "No save (recommended)" and "Back to their own worlds, sessions kept
  (recommended)". A home node drops from this game (`home.drop` naming the held epoch, or
  `conflicting_homes`) is now unloaded under the owner's home lock: the home world drops its
  `HomeClaim`, so neither its stop nor an owner's leave saves it, each player inside quits it as
  `BackMyWorldReq` does (`leave_home`, `BACK_TO_MY_WORLD`, `TransferReason::TeamBack`; agent
  pick, since official has no drop and its `kickAllPlayer` reasons all name a host or an
  operator), `HomeHosts` forgets the claim without `node.home.release`, and the world shuts down.
  Tests `a_dropped_home_with_this_epoch_is_unloaded_without_a_save_or_a_release`,
  `a_home_lost_in_the_reannounce_reply_is_unloaded_without_a_save` and
  `a_home_drop_naming_another_epoch_leaves_the_home_running`, seen failing on `todo!()` stubs
  first. The players' move needs two games and a node restart race: HOM-14's in-game check, not
  run.
- [11-28-2026] (18:01:02) On `feat/feature-home-answered-decisions` (HOM-65), backlog q180
  answered (human): "Send not-agreed + TryEnterHomeRsp 9737, off by default", note "On by
  default". When a visitor's `ApplyingHome` wait runs out with no owner answer, the visitor now
  gets `PlayerApplyEnterHomeResultNotify` not agreed and `TryEnterHomeRsp` 9737, behind
  `[game.coop] refuse_home_apply_run_out`, on by default (`home_apply::refuse_when_run_out`, a
  wall timer on the visitor that leaves an answered or renewed wait alone). Agent pick: reason
  `SYSTEM_JUDGE`, as the visitor's game has no owner nickname for `PLAYER_JUDGE`'s toast. Tests
  `a_visitor_whose_owner_never_answers_is_refused_when_its_wait_runs_out` and
  `with_the_run_out_refusal_off_the_visitor_hears_nothing`, seen failing on `todo!()`
  stubs first. HOM-65's run-out check is reworded and unticked; not run.
- [11-28-2026] (18:01:27) Backlog q146 answered (human): "Keep (recommended)". An online owner's
  home enter option keeps coming from its game over `home.owner_facts` (HOM-15), and an offline
  owner's from the option its social brief published (HOM-107), both as built on 11-25; nothing
  changes.
- [11-28-2026] (19:27:24) On `feat/feature-home-answered-decisions`, review fixes (HOM-14,
  HOM-65): a dropped home now also drops its allowances, arrivals and pending owner answers
  (`home_apply::turn_away_visitors`), so a visitor reaching it before the stop falls back to its
  own world instead of being kicked, and each player inside leaves through
  `leave_stopping_world`, so an aborted snapshot goes unsaved instead of staying to be kicked.
  The run-out timer carries the wait's end as its payload and refuses only that wait, so an
  admin clock set back still ends it. The idle stop race and a save queued before the drop are
  documented under Home world tasks, not closed: the save queue cannot take back a job in
  flight. Tests `everyone_in_a_dropped_home_goes_back_to_its_own_world_even_when_dropped_twice`
  (the owner and a visitor, two drops; seen failing with the leave loop removed),
  `a_visitor_allowed_into_a_home_as_it_is_dropped_is_turned_back` and
  `a_wait_runs_out_into_a_refusal_even_after_the_clock_was_set_back`, each seen failing first,
  and `an_owners_answer_after_the_run_out_refusal_is_dropped`.
- [11-29-2026] L29-1 on `fix/world-team-share-after-leave` (MP-24, MP-27): after the guest left,
  a host that had picked a co-op pair in Party Setup kept the pair through a teleport and a relog.
  `coop::left` grew the field from `ActiveTeam`, which in co-op is the share the pick had cut to
  the pair, so nothing grew, and the L25-4 entry rule then kept the pair. Official 3.4's
  `PlayerAvatarComp::onWorldPlayerChangeEvent` tops the scene team share up from the selected
  team (`findAvatarTeam(cur_avatar_team_id_)`, formal avatars, temp ones skipped) and writes it
  back with `setSceneTeamAndAddToScene`; it skips a player mid-transfer and one whose scene team
  is not the world's (a dungeon). `left` now passes player-core's `selected_avatars` to
  world-scene's `grow_field`, which skips a dungeon and returns the grown field, and
  `share_grown_field` makes it the co-op share. The world stays multiplayer after the last guest,
  as official; the four come back through the grow, not a mode change. Not built: official's
  gallery `isForbidAppendAvatar` skip. Tests
  `a_host_left_alone_on_its_picked_pair_fields_its_selected_team_again_through_a_relog`,
  `a_cut_field_grows_from_the_team_it_is_given_not_the_active_one` and
  `a_field_cut_in_a_dungeon_stays_cut` were seen failing first. MP-24's new check (with the L29-1
  FAIL line) and MP-27's grow check are unticked. Not run in-game.
- [11-29-2026] (21:55:00) L33-1 on `fix/multi-gcg-match-accept`: a `JoinPlayerSceneReq` naming
  the sender itself answers `FAIL` (-1) and moves nothing, as official `joinPlayerScene`
  ("target_uid cannot be self"), which the same-server branch reaches for a self target. It used
  to start a transfer into the player's own world, cancelling a card game duel on its way in.
  Every other join is still the other-server transfer. Test
  `a_join_naming_the_player_itself_fails_and_leaves_it_in_place`, seen failing first. In-game:
  none; the 7.2 client sent it only on the card game agreed result 071 no longer sends.
- [11-29-2026] (22:25:21) rv854 fix on `fix/multi-gcg-match-accept`: the self-target refusal now
  runs after the current avatar checks, as official `onJoinPlayerSceneReq` checks the avatar
  before `joinPlayerScene` refuses a self target, so a dead avatar naming itself answers
  `AVATAR_NOT_ALIVE` (102), not `FAIL`. Test
  `a_dead_avatar_joining_itself_is_refused_as_dead_first`, seen failing first. In-game: none.
- [11-30-2026] (07:39:20) On `feat/activity-requests-rest`, the four listing conditions left (MP-7) rechecked
  against official 3.4 and this branch; none is in reach, so none is built:
  - 1233: feature-match still refuses an island party draft as an activity and a general match
    success starts no play, so neither forbidding awaiter can exist.
  - 1251: official starts a transfer guard only from `CoinCollectActivity` (its draft exec and
    play start, with `SceneTransferGuardComp`'s timer, kick, punish and relogin positions), the
    brick breaker and lantern rite boat multistage plays and a GM command; feature-activity has no
    coin collect kind and neither multistage play is built, and world-play's coin collect gallery
    starts no guard.
  - 1226: still no operator feature block (`FeatureBlockInfo` type 2, `ServerBlockPlayerMpNotify`).
  - 1227: scene play battles still cannot start on 7.2 (051 Progress 11-22, client recovery).
- [11-30-2026] MP-7 on `feat/world-play-scene-play-battles`: 1227 is built, official 3.4
  `checkMyWorldEnterable`'s `checkHasBattleWithDirectType` after 1215 and before 1235, reading
  051's direct scene play battle on the owner's main world scene. Test
  `an_owner_running_a_direct_scene_play_battle_is_unlisted_before_its_draft_counts`, seen failing
  on `todo!()` first. 1226 stays off: official sets the mp block end only from an operator feature
  block (`FeatureBlockInfo` type 2 at login, `ServerBlockPlayerMpNotify`, which also removes the
  match unit, sends the guests or the player home and sends `MpBlockNotify`), and no plan says
  how an operator sets one here. In-game check under MP-7, not run.
- [11-30-2026] (16:29:49) `feat/client-recovery-protocol-readers` (PRO-81): `coop/playstation.rs`
  answers `PSPlayerApplyEnterMpReq` and `PlayerSetOnlyMPWithPSPlayerReq` on base commands 1991 and
  1992 (`PlayerSetOnlyMPWithPSPlayerRsp` 1993) with 1218 and the id or flag echoed, as official
  `onPSPlayerApplyEnterMpReq` and `onPlayerSetOnlyMPWithPSPlayerReq` answer a non-PlayStation
  player. No 7.2 command reaches them (009, same date); built on the assumed answer of q368, with
  the in-game check kept on its client recovery blocker. Tests seen failing on `todo!()` stubs.
- [12-02-2026] (09:20:00) Official 3.4 `isInMpMode` checked for 050's candidate team host check
  (`fix/world-group-owner-and-mp-held`): it reads only the world's flag, so a held (disconnected)
  guest counts no more than any other player; world-dungeon's `is_host_in_mp` now reads
  `WorldState.mode` too. In-game: DUN-45.
- [12-03-2026] (02:05:00) MP-73 on `feat/game-mp-apply-host-in-match`: `judge::host_judges`
  refuses a host in a match with `REASON_HOST_IN_MATCH` after the slot check and before the co-op
  setting, as official `onPlayerApplyEnterMpNotify`. `judge::in_match` (a `MatchState` that is not
  idle) is now shared with the home apply's owner check. Test, seen failing on a `todo!()` stub:
  `a_host_in_a_match_refuses_with_host_in_match_before_its_setting`.
- [12-03-2026] (03:20:00) MP-73 review fixes: `host_judges` takes the applicant's card and
  follows official `onPlayerApplyEnterMpNotify`: the world level check
  (`REASON_WORLD_LEVEL_LOWER_THAN_HOST`, MP-74) before the match check, and the full world only
  for an "enter freely" host after it, with official's `REASON_ALLOW_ENTER_PLAYER_FULL`. Tests
  seen failing first: `a_full_world_refuses_only_an_enter_freely_host_with_allow_enter_player_full`,
  `a_host_in_a_match_refuses_with_host_in_match_before_the_full_world_and_its_setting`,
  `a_host_above_the_cards_world_level_refuses_after_the_scene_and_before_the_match`.
- [12-03-2026] (06:10:00) MP-12 on `feat/game-coop-apply-no-enter`: `judge::host_judges` asks
  a `NO_ENTER` host like an `ENTER_AFTER_APPLY` one instead of refusing with
  `REASON_PLAYER_CANNOT_ENTER_MP`, as official `onPlayerApplyEnterMpNotify` sends every setting
  but `ENTER_FREELY` to `onBeApplied` and the host's notify. Tests seen failing first:
  `enter_freely_accepts_and_every_other_setting_asks_the_host`,
  `a_no_enter_host_refuses_a_blocked_applicant_with_blacklist`,
  `a_no_enter_host_is_asked_like_an_after_apply_one`. MP-12's in-game check reworded, unticked.
- [12-03-2026] (07:30:00) MP-10 on `feat/game-coop-apply-no-enter`: the applicant's
  `apply_result` checks every result, agreed or refused, with official
  `onPlayerApplyEnterMpResultNotify`'s three conditions only (mid-transfer, co-op unavailable,
  already in co-op) and refuses with `REASON_PLAYER_CANNOT_ENTER_MP`, where it rechecked only an
  agreed result with `guest_can_still_join` and `REASON_SCENE_CANNOT_ENTER`. The matched recheck
  keeps `guest_can_still_join`; home applies are untouched. Tests seen failing first:
  `only_a_transfer_unavailable_mp_mode_or_co_op_stops_an_applicants_result`,
  `a_declined_result_for_a_guest_already_in_co_op_says_it_cannot_enter_mp`,
  `an_agreed_result_for_an_ineligible_guest_becomes_a_refusal`.
- [12-03-2026] (09:30:00) WLD-426 and MP-7's 1251 on `feat/game-coop-transfer-guard`: world-scene
  `transfer_guard.rs` builds official 3.4 `SceneTransferGuardComp` for its coin collect caller's
  fields: the start checks, attach and stop, the 1 s timer (every other guest in the scene kicked
  with `KICK_BY_PLAY` through coop's `checkKickPlayer`, an unattached guard stopped at its timeout,
  60 s when none is named), entered and left players, and `begin_transfer`'s
  `CUR_PLAY_CANNOT_TRANSFER` for a guarded player's jump outside official's white set. The
  listing answers `MP_IS_NOT_IN_TRANSFER_GUARD` after 1240 while a guard runs on the play scene.
  Nothing starts a guard yet: official's only caller, `CoinCollectActivity::startCoinCollectTransferGuard`
  from a coin collect draft, needs the coin collect multistage play (not built; the 7.2 client
  also lacks its prepare and interrupt requests) and the galleries' transfer points (079 "Gallery
  transfer points and timeout": official 3.4 data has them, the pack does not). Not built, no
  caller asks: transfer on start, stop and timeout, the match punish, the relogin and reborn guard
  points, the enter callback, the owner's leave stopping it. Tests seen failing on `todo!()`
  stubs first: world-scene `a_guard_starts_only_on_a_world_scene_holding_its_owner`,
  `an_unattached_guard_stops_after_60_s_and_an_attached_one_runs_on`,
  `the_guard_kicks_each_player_in_its_scene_it_does_not_guard_but_the_owner`,
  `a_guarded_players_arrival_counts_as_entered_and_its_leave_drops_it`,
  `a_guarded_player_jumps_only_for_a_white_or_allowed_reason`, `a_running_guard_unlists_its_scene`;
  game `an_owner_whose_scene_runs_a_transfer_guard_is_unlisted_before_its_draft_counts`. In-game:
  WLD-426, MP-7, both blocked until a play starts a guard.
- [12-03-2026] (12:00:00) Review fix on `feat/game-coop-transfer-guard`: `begin_transfer` also asks
  the destination scene's guard (`guard_refuses_entry`), as official `jumpToScene` does before the
  current scene's, and `stop_guard` ignores a despawned scene. Test seen failing first:
  `a_guarded_player_not_yet_in_the_guarded_scene_enters_it_only_for_a_white_or_allowed_reason`.
- [12-03-2026] (06:30:00) MP-75 on `feat/feature-social-chat-ban`: the chat ban is built.
  `PlayerChatReq` answers 798 (`CHAT_FORBIDDEN`) with `chat_forbidden_endtime` after the
  multiplayer check, and `PrivateChatReq` before any check, while player-core's saved `ChatBlock`
  end is ahead; the console's `chatban <seconds> | off` sets or lifts it, standing in for the
  operator's `ServerBlockPlayerChatNotify`. The word filter stays official 3.4's local mode, which
  passes every line (the pack's sensitive word table is empty and no chat handler reads it). Tests
  seen failing on `todo!()` stubs first: `a_banned_sender_is_refused_with_the_ban_end_until_it_passes`,
  `a_banned_sender_in_a_single_world_hears_not_in_mp_mode_first`,
  `a_banned_sender_is_refused_before_any_other_check_with_the_ban_end`,
  `a_ban_that_has_ended_lets_the_line_through`, `chatban_sets_the_end_from_now_and_off_lifts_it`.
  In-game check under MP-75, not run.
- [12-03-2026] (08:40:00) On `docs/instable-spray-and-coin-collect-ids`: the 7.2 client has no
  command id for the coin collect prepare request, the skill choice request and its reply, the
  stage preparation notify or the interrupt request and its reply (009, same date): none of their
  classes overrides the cmd id getter and none is in the client's message type table. So on 7.2
  the coin collect multistage play and its `startCoinCollectTransferGuard` cannot be reached and
  stay unbuilt, and the 1251 listing condition (`MP_IS_NOT_IN_TRANSFER_GUARD`) has no starter on
  a 7.2 server. The transfer guard stays built for a later caller; 079 "Gallery transfer points
  and timeout" notes the same.
- [12-04-2026] (06:04:38) R-1 on `fix/multi-coop-join-stall`: a guest whose account was partway
  through Prologue Act I's quest 353 (steps 35302 and 35312 running) got an agreed
  `PlayerApplyEnterMpResultNotify` and never sent `JoinPlayerSceneReq`. Not a server fault: the
  7.2 client's result handler sends the request only while its `BAN_GOTO_MULTIPLAYER` function
  ban is clear, and it bans that for every running step with a `banType` (Applying and accepting,
  above). Official 3.4 never reads the column, so the server stays as it was by default;
  `[game.coop] refuse_quest_banned_apply` (off) refuses such an apply with 1206 instead. The
  reverse join worked because the ban only holds the guest's own client. Tests seen failing first:
  `only_an_unfinished_step_with_a_ban_group_bans_the_clients_join`,
  `a_running_ban_group_quest_refuses_an_apply_only_with_the_option_on`. In-game check under MP-10,
  not run.
- [12-06-2026] (17:55:00) CAT-6 on `fix/feature-home-guest-init-and-5017-tab`: a visitor relogging
  inside another player's realm sent no `HomeSceneInitFinishReq`, so it got no realm marks. Official
  `beginEnterScene` (the relogin path) picks `ENTER_SELF_HOME` for any home scene, owner or not;
  `rejoin` sent the visitor `ENTER_OTHER_HOME`. A relogin where the player stands now arrives as
  `ArrivalFrom::Relogin`, which `enter_type` turns into `ENTER_SELF_HOME` in a home. A big-world
  guest's relogin keeps `ENTER_OTHER`, though official sends `ENTER_SELF` there too. Tests
  `a_relogin_into_a_home_is_self_home_even_for_a_guest`,
  `a_guests_relogin_where_it_stands_arrives_as_a_relogin`, seen failing first. In-game check under
  HOM-16, not run.
- [12-06-2026] (19:30:00) CAT-6 review on `fix/feature-home-guest-init-and-5017-tab`: `rejoin`'s
  other two branches, a relogin mid-entry (a second relogin before the first loads included) and
  the host join for a guest that never entered, still arrived as `ArrivalFrom::Elsewhere`, so a
  visitor relogging there got `ENTER_OTHER_HOME`. Official `reloginInHomeWorld` picks the current
  scene, else the destination, else the main scene, and types each through `beginEnterScene`, so
  every `rejoin` branch now arrives as `ArrivalFrom::Relogin`. The big-world guest relogin keeping
  `ENTER_OTHER` is an open item under MP-18 in the checklist. Tests
  `a_guests_relogin_mid_entry_arrives_as_a_relogin_with_the_entrys_reason`,
  `a_guests_second_relogin_before_the_first_loads_still_arrives_as_a_relogin`,
  `a_guests_relogin_before_its_first_entry_arrives_at_the_host_as_a_relogin`, seen failing first.
  In-game check under HOM-16, not run.
- [12-07-2026] (20:04:39) On `feat/game-answered-gameplay-decisions-2`, the operator co-op block
  (MP-7's 1226), human answer "Build it" (q193, "Admin command + notify", answered 11-28-2026).
  Official 3.4 keeps `mp_block_end_time_` on `PlayerMpComp`, set by the operator's
  `ServerBlockPlayerMpNotify` or login `FeatureBlockInfo` type 2; here only the command sets it,
  as nothing sends a login `FeatureBlockInfo`. Built:
  - `MpBlock(end_secs)` on the player, saved as `game/mp-block` (`MpBlockBin`) so it follows the
    player through every world move and outlives a relogin, set by the `mpblock <seconds>` custom
    command (034; `command.mpblock`, online targets, 0 lifts it). `mp_block_end` is the end while
    it is ahead.
  - `checkMpModeAvailability` refuses first with `MP_IS_BLOCK` and the end as its param; the apply
    checks (`targets_another`, after the self check and before the blacklist) and the listing's
    `checkMyWorldEnterable` (right after the owner check) answer 1226.
  - `PlayerApplyEnterMpRsp` carries the end in `param` with 1226; a blocked host's
    `PlayerApplyEnterMpResultRsp` is 1226 with the end before anything else is judged, the apply
    left pending; `GetOnlinePlayerInfoReq` and `GetOnlinePlayerListReq` answer 1226 with the end
    before any other check; the host's side of an incoming apply refuses `HOST_IS_BLOCKED` (9)
    after the blacklist, as official `onPlayerApplyEnterMpNotify`.
  - The command, as official `onServerBlockPlayerMpNotify`: a running match is removed
    `INTERRUPTED`; in the big world a host kicks every guest (`KICK_BY_HOST_BLOCK`) and a guest
    goes home (`BE_BLOCKED`, agent pick for official `E_BACK_MY_WORLD_BY_HOST_BE_BLOCK`); then
    `MpBlockNotify { end_time }`, only when one of those happened, as official.
  - `IS_MP_MODE_AVAILABLE` refreshes when a block is set or lifted and, by a wall timer at the
    end, when it runs out (official polls every 10 s in `onMpUpdateTimer`).
  Tests `an_operator_block_refuses_co_op_with_its_end_until_it_passes`,
  `an_operator_block_survives_a_save_and_restore`,
  `a_blocked_host_refuses_an_apply_as_host_is_blocked_after_the_blacklist`,
  `an_operator_blocked_owner_is_not_enterable`, `a_blocked_applicant_is_answered_with_its_block_end`,
  `a_blocked_host_answering_an_apply_is_refused_and_the_apply_stays_pending`,
  `a_blocked_player_is_answered_its_block_end_without_a_search`,
  `an_operator_block_flips_mp_mode_off_until_it_runs_out_or_is_lifted` and
  `a_blocked_guest_goes_home_still_blocked_and_cannot_apply_again`. Not built: official
  `PlayerStartMatchRsp`'s 1226 with the end (feature-match) and a login `FeatureBlockInfo` block.
  In-game checks under MP-7, not run.
