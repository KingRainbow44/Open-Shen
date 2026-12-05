# Human - Match

"World / player / features"

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"Official transfer"

"Pure logic, outbox + events"

"UGC / custom dungeons, Limited-time activities, Recharge / payment"

---

# Agent - Match

## Scope

Builds `crates/open-shen-feature-match`, the player side of matchmaking and of the in-world group
confirmations:

- the player's match state cache (queued, confirming, joining) and its packets;
- requests relayed to multi (dungeon, mp play, general and card game matching), confirm and
  cancel, the host's world membership reports and the periodic unit sync;
- match punishments (force quit bans, set by the plays through a hook; the ban info);
- draft: the host's "invite everyone in my world, then confirm twice" flow and its exec;
- mp play and scene play records and their owner check and invite flows.

Left to other plans: the pools, team formation and every match timer (037_MULTI_MATCH_MP); the
transfer of matched guests into the host's world and the pre-approval (033_GAME_COOP_TRANSFER);
the domain team the players form at the entrance and entering the dungeon (050's candidate team);
galleries and the minigames a draft or match starts (051_WORLD_PLAY; the activity minigames
themselves are stub-only per the human); the card duel a card game match creates (074, hosted by
037).

## Depends on

- 020, 021, 030: `Plugin`, `Registrar::{on_notify, on_request, on_intent, on_event, on_player}`,
  `HandlerCtx`, `Outbox::respond`, `Recipient::Players`, `PlayerIndex`, `WallClock`, `Timers`,
  `PersistEntry`.
- 037_MULTI_MATCH_MP: assumes from this plan a `MatchState` component and intents `StartMatch`,
  `CancelMatch`, `ConfirmMatch`, `ReportMatchMember`, `SyncMatchUnit`; defines
  `AddMatchUnitReq`, `RemoveMatchUnitReq`, `ConfirmMatchReq`, `MatchMemberNotify`,
  `SyncMatchUnitReq`, `MatchResultNotify` and `RemoveReason`. This plan defines the logic-side
  mirrors below; the game maps them onto 037's messages.
- 036_MULTI_SERVICES: `ServerCalls` (the game executes this plan's intents with it and re-enters
  the world through `WorldHandle::run` into `on_match_reply` and `on_match_event`).
- 032_GAME_SEAM: one new fact writer (below), and a route from 050's `CandidateTeamStarted
  { host }` (emitted after every successful `DungeonCandidateTeamInviteReq`) to
  `match_state::on_team_started(world, host)`, the remove-from-match call this crate exposes.
- 050_WORLD_DUNGEON: the candidate team (`DungeonCandidateTeamInviteReq`), which the host opens
  at the domain entrance once the matched players are in the world.
- 033_GAME_COOP_TRANSFER: executes this plan's intents `PreApproveGuests` and `JoinHostWorld`
  (defined here, below) with `coop::pre_approve` and `CoopReason::MatchJoin`, and switches the
  host's world to multiplayer for `SetWorldMpMode` (official `PlayerWorld::setIsInMpMode` plus a
  jump in place when the world was single); its game-side
  events `PlayerJoinedWorld { host, uid }` and `PlayerLeftWorld { host, uid }` reach this crate
  through 032 routes that call `match_state::on_member_joined(world, host, uid)` and
  `match_state::on_member_left(world, host, uid)`.
- 074_FEATURE_GCG (through the game, not named here): `check_can_match(match_id)` before a card
  game match starts, `on_match_refused` after a confirm refusal or a `MATCH_CONFIRM_TIMEOUT`
  dismissal, `duel::on_match_formed` for the duel.
- 054_PLAYER_BASIC: `PlayerCard(OnlinePlayerInfo)` (020 seam component, read here for the
  profile fields of `MatchPlayer`), `WorldLevel`, `PlayerLevel`, `basic::is_open(&World, Entity,
  OpenStateId) -> bool`, `set_prop(world, player, PlayerProp::MpSettingType, value)`.
- 057_PLAYER_TEAM_PROGRESS: `dungeon_records::can_multi_enter(&World, Entity, DungeonId) ->
  Result<(), Retcode>`.
- 066_FEATURE_SOCIAL is a leaf and may not be named. The game's `StartMatch` executor fills each
  `MatchPlayer.blacklist` from 066's `blacklist(world, player)` before calling multi; this crate
  leaves it empty.
- 003_TYPES: `Uid`, `DungeonId`, `UnixMillis`, `Retcode` (constants spelled as the generated
  proto names, `Retcode::MATCH_ALREADY_IN_MATCH`).

## Design

### Module layout

```
crates/open-shen-feature-match/
  proto/save.proto  MatchCompBin
  src/lib.rs        PLUGIN
  src/match_state.rs  MatchState, MatchTarget, transitions (pure), on_member_joined/left
  src/facts.rs      MatchFacts (cached world facts, written by the seam)
  src/request.rs    start, cancel, confirm handlers; StartMatch, CancelMatch, ConfirmMatch
  src/events.rs     on_match_reply, on_match_event: multi's answers into state and packets
  src/join.rs       host and guest roles: pre-approval, world joins, membership reports
  src/punish.rs     MatchPunish, refresh, ban checks
  src/invite.rs     InviteFlow, the draft's two rounds
  src/draft.rs      draft handlers and exec intent
  src/play.rs       MpPlayRecords, ScenePlayRecords
  src/mp_play.rs    mp play owner check, start and guest reply handlers
  src/persist.rs
```

### Match state (`match_state.rs`, runtime only)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MatchTarget {
    Dungeon(DungeonId),
    General { match_id: u32, param: u32 },      // MatchExcelConfigData id
    MpPlay(u32),                                // MpPlayMatchExcelConfigData id
    Gcg { match_id: u32 },                      // GCGMatchExcelConfigData id
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub enum MatchState {
    #[default]
    Idle,
    /// Answered and sent to multi, its reply pending.
    Starting { target: MatchTarget },
    Queued { target: MatchTarget, begin: UnixMillis, estimate: Duration },
    /// Dungeon and mp play: this world hosts; agreed guests are on their way.
    Hosting { target: MatchTarget, begin: UnixMillis, guests: BTreeSet<Uid> },
    /// A confirm prompt is open: a guest offered to a host, or a general or card game team.
    Confirming { target: MatchTarget, host: Option<Uid>, deadline: UnixMillis,
                 reply: Option<MatchReply> },
}

/// A player's answer to a confirm prompt or an invite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchReply { Agree, Refuse }

/// 032's routes of 033's `PlayerJoinedWorld` and `PlayerLeftWorld`, run in the host's world.
pub fn on_member_joined(world: &mut World, host: Uid, uid: Uid);
pub fn on_member_left(world: &mut World, host: Uid, uid: Uid);
/// Takes `uid` out of its match with `Interrupted`; nothing when `Idle`. 032 routes 050's
/// `CandidateTeamStarted { host }` here for the inviting player.
pub fn on_team_started(world: &mut World, host: Uid);
```

`MatchState` sits on the player who started the match; a guest in the host's world shares the
host's unit (037: a unit is the host plus the guests in its world). A guest's
`PlayerStartMatchReq` is refused with `MATCH_INCORRECT_SCENE`, as the official
`checkMatchAvailability` refuses any player outside its own world. The 7.2 client never sends it
for a domain: it offers a domain entrance in co-op only to the scene owner, so a guest never
opens the domain page that starts the match.

The roles follow the official pools (037). Dungeon and mp play: a unit of two or more players, or
one that asked to host, hosts; a single player is offered to a host as a guest and confirms alone.
General and card game: every player of a formed team confirms. Transitions, each a pure function
returning the packets to send so it is unit-testable:

| From | Input | To | Client sees |
|---|---|---|---|
| `Idle` | start accepted locally | `Starting` | `PlayerStartMatchRsp`, at once |
| `Starting` | multi `Ok(estimate)` | `Queued` | `PlayerMatchInfoNotify` to the unit |
| `Starting` | multi `Err(code)` or timeout | `Idle` | `PlayerMatchStopNotify { MATCH_REASON_FAILED }` |
| `Idle` (stopped while starting) | multi `Ok(estimate)` | same, `CancelMatch` pushed | nothing |
| `Starting` | `Host` or `GuestOffered` (the push beat the add reply) | as from `Queued`, estimate 0, sync timer started | as from `Queued` |
| `Queued`, `Hosting`, `Confirming` | multi `Ok(estimate)` (the late add reply) | same, estimate set | `PlayerMatchInfoNotify` unless `Confirming` |
| `Queued` | `Host` | `Hosting` | `PlayerMatchInfoNotify` |
| `Queued` | `GuestOffered { host, deadline }` | `Confirming` | `PlayerMatchSuccNotify` |
| `Confirming` (guest) | `GuestAgreed` | `Idle` | the join (below), whose executor sends `PlayerMatchAgreedResultNotify` |
| `Confirming` (guest) | `Requeued` (confirm timeout, rematched) | `Queued` | `PlayerMatchInfoNotify` |
| `Hosting` | `GuestAgreed { guest }` | same, `guests` + guest | nothing: `PlayerAllowEnterMpAfterAgreeMatchNotify` has no command id in any version |
| `Queued` (general, card game) | `TeamConfirm { deadline, members }` | `Confirming` | `PlayerMatchSuccNotify` |
| `Confirming` (general, card game) | `Agreed { uids }` | same | `PlayerGeneralMatchConfirmNotify` or `PlayerGCGMatchConfirmNotify` per new agree |
| `Confirming` (general, card game) | `Dismissed { reason }` | `Queued` or `Idle` | for a `Refused`, first the confirm notify with `is_agree: false` per refuser; then `PlayerGeneralMatchDismissNotify` or `PlayerGCGMatchDismissNotify`, except to the member a removal took out, who only gets the stop |
| `Confirming` (general) | `TeamFormed { members }` | `Idle` | `PlayerMatchAgreedResultNotify { REASON_SUCC }`; the first member then starts the play (below) |
| `Confirming` (card game) | `TeamFormed { members }` | `Idle` | `PlayerMatchStopNotify { MATCH_REASON_PLAYER_CONFIRM }` and no agreed result; 074 then takes the player into the duel |
| any but `Idle` | `Removed { reason }` | `Idle` | `PlayerMatchStopNotify { reason }` |

`MatchReason` from 037's `RemoveReason`: `Cancelled` to `PLAYER_CANCEL`, `Logout` to
`INTERRUPTED`, `Interrupted` to `INTERRUPTED`, `Refused` to `PLAYER_CONFIRM`, `ConfirmTimeout`
to `CONFIRM_TIMEOUT`, `Finished` to `FINISH`, `Timeout` to `TIMEOUT`, `Failed` to `FAILED`,
`Transferred` to `MP_UNAVAILABLE` (the reasons the official `notifyMatchUnitRemoved` sends; the
`Transferred` mapping is agent). A team dismiss notify reads `CONFIRM_TIMEOUT` for a
`ConfirmTimeout` and `PLAYER_CANCEL` for every other reason: official `confirmGuestUnit` calls
`onTeamDismiss(MATCH_PLAYER_CANCEL)` on a refusal, and the teams' `removeMatchUnit` does the same
for a member cancelled, interrupted, logged out or transferred mid-confirm. The removed member is
erased from the team before that dismiss, so it hears none and only gets its own stop
(`PLAYER_CANCEL`, `INTERRUPTED` or `MP_UNAVAILABLE`); a refuser hears the dismiss and its stop
keeps `PLAYER_CONFIRM`. Official checks the match timeout and sync loss only on teams still
gathering (`updateMatchTeam`'s `isInMatch`), so neither ends a team confirm (037).

State is not saved: a loaded player is always `Idle`. `PlayerPhase::Leaving` pushes
`CancelMatch` when not `Idle`. While not `Idle` the unit's owner pushes `SyncMatchUnit` every
10 s, as the official `onMatchSyncTimer` does (its period is set where the timer starts, which
hk4e-sources does not show, so 10 s is agent, inside multi's 20 s; 037), and a sync
answered with any error (multi restarted) ends the match with `PlayerMatchStopNotify {
MATCH_REASON_SYSTEM_ERROR }`, as official `onSyncMatchUnitRsp`. A cancel is accepted while
`Starting`; when it stops the match before multi's add reply, a late `Started` pushes `CancelMatch`
again so multi drops the orphan unit.

### Cached world facts (`facts.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchFacts {
    pub world_host: Option<Uid>,     // None while in no world
    pub world_members: Vec<Uid>,     // host first
    pub in_dungeon: bool,
}
```

Mechanism 6 of 001: written only by a seam fact writer from `EnteredScene` and the 033 join and
leave events (to be added to 032's route table; reported, not edited here). The checks below read
it; this crate never reads a world component.

### Starting, cancelling, confirming (`request.rs`)

```rust
pub fn check_start(world: &World, player: Entity, req: &PlayerStartMatchReq)
    -> Result<MatchTarget, MatchRefusal>;
/// A refused start: the retcode and, for a ban or a punishment, its end (`punish_end_time`).
pub struct MatchRefusal { pub retcode: Retcode, pub punish_end: Option<UnixMillis> }
/// Set by the game when 074 is built; none lets a card game start through to the executor.
#[derive(Resource)] pub struct CardGameCheck {
    pub check: Option<fn(&World, Entity, u32) -> Result<(), MatchRefusal>> }

#[derive(Debug)] pub struct StartMatch { pub uid: Uid, pub target: MatchTarget,
                                         pub players: Vec<MatchPlayer> }
#[derive(Debug)] pub struct CancelMatch { pub uid: Uid, pub reason: RemoveReason }
#[derive(Debug)] pub struct ConfirmMatch { pub uid: Uid, pub reply: MatchReply }
impl Intent for StartMatch {}
impl Intent for CancelMatch {}
impl Intent for ConfirmMatch {}

/// Profile fields from `PlayerCard`, enough to rebuild an `OnlinePlayerInfo` for the match
/// notifies' player lists.
pub struct MatchPlayer { pub uid: Uid, pub nickname: String, pub level: u32,
                         pub world_level: u32, pub name_card_id: u32, pub signature: String,
                         pub head_avatar_id: u32, pub head_costume_id: u32,
                         pub blacklist: Vec<Uid> }

/// The host's world membership, for the unit multi keeps (official MatchPlayerJoin/QuitNotify).
#[derive(Debug)] pub struct ReportMatchMember { pub host: Uid, pub uid: Uid, pub joined: bool }
#[derive(Debug)] pub struct SyncMatchUnit { pub uid: Uid, pub players: Vec<MatchPlayer> }
impl Intent for ReportMatchMember {}
impl Intent for SyncMatchUnit {}
```

`check_start`, in official `onPlayerStartMatchReq` order as far as facts exist here: not in the
own world, a guest or in a dungeon (`MATCH_INCORRECT_SCENE`); not `Idle`
(`MATCH_ALREADY_IN_MATCH`); `OPEN_STATE_MULTIPLAYER` (49) closed (`MP_OPEN_STATE_FAIL`); four
players in the world (`MP_WORLD_IS_FULL`). Then by type. `Dungeon`: the row (`FAIL`), official
`isCanMulEnter` from the row's `involveType` and the passed dungeons (`FAIL`), `limitLevel`
(`DUNGEON_ENTER_LEVEL_LIMIT`), the activity dungeon types (`DUNGEON_CHESS`, `DUNGEON_FLEUR_FAIR`,
`DUNGEON_BLITZ_RUSH`, `DUNGEON_SUMMER_V2`: `ACTIVITY_CLOSE`, activities being stub-only;
`DUNGEON_WIND_FIELD`: `FAIL`). `General`, official `checkGeneralMatch`: the
`MatchExcelConfigData` row (`MP_MATCH_PLAY_NOT_OPEN`), its `matchSubType` through the game's
`ActivityMatchCheck` hook (official's switch; without a hook or for a sub type the hook does not
know, `ACTIVITY_CLOSE`: agent for the sub types newer than 3.4), a ban on the match id
(`MP_MATCH_IN_PUNISH`, the response carries `punish_end_time`), more than one player in the world
(`MP_IN_MP_MODE`), the row's max player count (`MP_MATCH_FULL`), and last a limited match whose
limits the player meets none of (`MP_MATCH_LIMIT`). The hook answers an `ActivityMatch`: the
unit's params (official `sendAddMatchUnitReq`'s `match_param_list`) and whether the row limits
them; `MATCH_SUB_TYPE_NONE` sends the client's params, unlimited, as no 7.2 row has a limit list.
The game's hook knows `MATCH_SUB_TYPE_HIDE` (official's case): the opening hide and seek activity
(`ACTIVITY_CLOSE`), no client params (`FAIL`), then as limits the activity's maps whose conds hold
(official `isMeetMatchCond`: a map unlock read in the player's current scene, an unknown cond type
unmet; official `getMeetMatchLimit` over the row's `match_limit_list`, server-only,
[079](079_SERVER_DATA.md#general-match-limit-lists); the activity's `mapList` stands in).
`canStartHideAndSeek` and `isMeetMatchLimit`'s unlocked maps read server-only execs
([079](079_SERVER_DATA.md#hide-and-seek-play-open-and-map-unlock-execs)): the play counts as open
and every map unlocked while the activity is opening. It knows `MATCH_SUB_TYPE_BOUNCE_CONJURING`
(official's case: the opening bounce conjuring activity (`ACTIVITY_CLOSE`), exactly one param
(`FAIL`), an open chapter (`isChapterOpen`, `FAIL`; a chapter with no row reads open time 0, so it
opens with the activity, as official) and `MATCH_SUB_TYPE_CHAR_AMUSEMENT` (official's case: the
opening char amusement activity (`ACTIVITY_CLOSE`), exactly one param (`FAIL`), a stage open by
its day (`isOpenByStageId`, `FAIL`), the player in a scene (`NOT_IN_WORLD_SCENE`) and not in a
dungeon (`MATCH_INCORRECT_SCENE`)); both send the client's params, unlimited, the dispatch living
in the game's `seam/matched_play.rs`. Island party (official: the opening
activity, a scene, one param naming an open stage) is not built: no island party activity kind
exists here. Multi keeps a general team to units sharing a param and draws one at its confirm
(official `GeneralMatchTeam::addMatchUnit` and `onMatchSucc`); the draw comes back on
`MatchEvent::TeamConfirm` and replaces the target's param. The unit's params stay on the
`Starting`, `Queued` and `Confirming` states, and `PlayerMatchInfoNotify.match_param_list` lists
them (official `match_param_vec`, from multi's start notify), the draw never.
`MATCH_TYPE_MP_PLAY` and unknown
types answer `FAIL`, as official, which only matches mp plays from their invite. Not built for
want of a fact: the mp block end (1226), mp availability (1204), an apply in flight (1564), the
allowed-guest count (1213) and other players pre-entering (1216). A `Gcg` target's own checks (open state, bans, the match row, a valid
deck) are 074's `check_can_match(match_id)`, run inside `check_start` through the game's
`CardGameCheck` hook, since this crate may not name another leaf, as official
`onPlayerStartMatchReq` calls `checkCanMatch` before its answer: a refusal answers
`PlayerStartMatchRsp` with 074's retcode and, for `GCG_BAN_MATCH` and `GCG_MATCH_IN_PUNISH`, the
ban or punishment end as `punish_end_time`, and no unit is added. The executor still runs
`check_can_match` for the seat it sends multi. `MATCH_TYPE_GCG` is accepted and never answered
`MP_MATCH_PLAY_NOT_OPEN`: once `check_can_match` passes, the player alone is added as a one-player
unit to 037's card game pool. `MATCH_TYPE_MECHANICUS` answers `MP_MATCH_PLAY_NOT_OPEN`: it starts
an activity, and activities are stub-only.

The co-op setting follows the official `startMatch` and `clearMatchInfo`: a start of any type but
`Gcg` sets `PlayerProp::MpSettingType` to `MP_SETTING_ENTER_FREELY` (054's `set_prop`), so matched
guests can enter; a card game start leaves it unchanged. Every match end (`Removed`, a stop after
`Failed`, the logout cancel) sets it to `MP_SETTING_ENTER_AFTER_APPLY`, whatever the type, and so
do an agreed guest leaving for its host and a formed general team, which end without a stop.

General matching is offered: every 7.2 general match starts an activity minigame. Hide and seek
(match 1001) starts its play on the drawn map and char amusement (1004) enters the drawn stage
(official `onGeneralMatchSucc`, below); bounce conjuring (1002) starts nothing, as official's
default case, the team playing a run in the host's world as any other; the other sub types are
refused at the start, as no activity kind here opens their play.

`PlayerStartMatchReq` is registered with `on_notify` and answered at once, as official
`onPlayerStartMatchReq` answers before `startMatch` calls multi: the response echoes the request's
match type, dungeon id, mp play id, mechanicus level and match id with the retcode. On success the
state goes `Starting` and `StartMatch` is pushed with every world member as a `MatchPlayer` (host
first); a `Gcg` start carries the player alone. The game executes it with
`ServerCalls::call(R.multi.match.unit.add, ...)` and calls back:

```rust
pub fn on_match_reply(world: &mut World, uid: Uid, reply: MultiReply);
pub enum MultiReply {
    Started { estimate: Duration },
    Failed(Retcode),                       // the start: a FAILED stop
    Cancelled(Result<(), Retcode>),        // Err: multi held no unit, the match stops here
    Confirmed(Result<(), Retcode>),
    Synced(Result<(), Retcode>),           // Err: SYSTEM_ERROR stop
}
```

A broker timeout arrives as `Failed(Retcode::FAIL)`. Official `onAddMatchUnitRsp` only logs; here
a failed add stops the match (`PlayerMatchStopNotify { MATCH_REASON_FAILED }`, the co-op setting
back), so the client does not wait on a unit multi never held (agent). `PlayerCancelMatchReq` and `PlayerConfirmMatchReq` are `on_request` and answered at once, as
official `onPlayerCancelMatchReq` and `onPlayerConfirmMatchReq` do (not in the own world: `FAIL`;
`Idle`: `MATCH_NOT_IN_MATCH`; another match type: `FAIL`), then push their intent; a client cancel
is `RemoveReason::Cancelled`, and the stop follows multi's `Removed` push (037 pushes one for a
remove). Cancelling while `Idle` answers `MATCH_NOT_IN_MATCH` without a call.

### Multi pushes (`events.rs`)

```rust
pub enum MatchEvent {
    Host,
    GuestOffered { host: Uid, deadline: UnixMillis },
    GuestAgreed { host: Uid, guest: Uid },
    TeamConfirm { deadline: UnixMillis, members: Vec<MatchPlayer>, param: u32 },
    Agreed { agreed: Vec<Uid> },
    Dismissed { reason: RemoveReason, uids: Vec<Uid>, requeued: bool },  // uids: did not agree
    TeamFormed { members: Vec<Uid> },
    Removed { reason: RemoveReason },
    Requeued,
}
pub fn on_match_event(world: &mut World, uid: Uid, event: MatchEvent);
```

The game turns each `MatchResultNotify` into one call. An event for a uid not in this world, or
one that does not fit the current state (a `GuestOffered` while `Idle`), is dropped at `debug!`;
multi's confirm timeout then cleans up (037).

Card game confirm, as the official `GCGMatchTeam`: `TeamConfirm` sends `PlayerMatchSuccNotify {
match_type: MATCH_TYPE_GCG, host_uid, confirm_end_time, gcg_match_info }` whose `player_list`
holds one `MatchPlayerInfo { player_info, is_agreed: false }` per member, `player_info` rebuilt
from the `MatchPlayer` fields, and for a team with the AI seat (multi's `ai_seat`) one more last,
`player_info` with uid 0 and `is_agreed: false`, as official `notifyMatchSuccToAll` appends
`ai_info_`. Its `nickname` is a random public-server row of the optional
`Server/Gcg/MatchName.json` (official `getMatchAIRandomName`; agent pick: the public rows, as
this server stands for the global one) and its `profile_picture.avatar_id` a random entry of the
match row's `aiProfilePictrueList`; without them it goes out nameless with
`FALLBACK_AI_PICTURE` (10000007, agent pick). Official 3.4 data holds the names and match 1's
pictures; only post-3.4 rows lack pictures (079 "GCG Heated Battle Mode rules"). The 7.2
client's confirm page reads the prompt only once its seat list holds exactly two uids (static),
so without the AI entry the lone player's accept never went out; each `Agreed` relays
`PlayerGCGMatchConfirmNotify { is_agree: true, uid, match_id }` for the new agree; `Dismissed`
sends `PlayerGCGMatchDismissNotify { uid_list, match_id, reason }`, after a
`PlayerGCGMatchConfirmNotify { is_agree: false }` per refuser when the reason is `Refused`. General
teams send the same through `PlayerGeneralMatchConfirmNotify` and
`PlayerGeneralMatchDismissNotify`. Official 3.4 sends these confirm notifies only from the
general and card game pools' `confirmGuestUnit`, to every team member: a domain match has no
team confirm and never sends one (its guest gets `PlayerMatchSuccNotify`, then
`PlayerMatchAgreedResultNotify`). On a `Removed` or `Dismissed` with `Refused` or `ConfirmTimeout` for this
player in a `Gcg` match, the game glue calls 074's `on_match_refused`.

### Roles after a match (`join.rs`)

The official flow (`PlayerMatchComp::onHostUnitMatchSucc`,
`onPlayerApplyEnterMpAfterMatchAgreedNotify`, multi's `MatchUnitBase::removeExpiredSlotUid` and
`isMatchFinish`): matching ends when the host's world is full, never on a timer that sends the
host in alone.

- Host, on `Host` for a dungeon: pushes `SetWorldMpMode { host }` (033), so the world turns
  multiplayer and guests can arrive, only when the host's world already holds official
  `getMatchMinPlayers` (2 for a dungeon) players, as official `onMatchIdentityNotify`; a lone
  host's world turns multiplayer when it lets its first matched guest in (033's `host_answers`,
  official `onPlayerApplyEnterMpAfterMatchAgreedNotify`), so a cancelled lone match leaves it
  single and its next start is not forced to host; for mp play and scene play, the play's own `onMatchSucc`
  (051 through `StartMatchedPlay`, below). An mp play host pushes `StartMatchedPlay`
  only once its world holds the row's `minPlayers` (017's `MpPlayMatchRow`, 2 on every 7.2 row;
  1 without a row, as official), and again with the members, the guest among them, each time a
  matched guest (one in `Hosting.guests`) joins while it hosts (official repeats
  `onHostUnitMatchSucc` from `onPlayerApplyEnterMpAfterMatchAgreedNotify`, which only matched
  guests send; a friend joining through a plain co-op apply starts nothing; agent: on the join,
  so the start names the guest). The seam's executor runs official
  `PlayerScenePlayComp::onMatchSucc` for an mp play target (051: an open scene play of the host
  with no battle enabled gets a Match battle; a play not open is only logged), after the mp play
  itself: `PlayerMpPlayComp::onMatchSucc` is `on_match_succ` in the seam's `mp_play_battle.rs`,
  whose `jump` treats a repeat as official `jumpMpPlay` does (a play already under way changes
  nothing); the owner check and invites are this crate's `mp_play.rs`.
- Host, on each `GuestAgreed { guest }`: notes the guest on its way (`Hosting.guests`) and pushes
  nothing; official has no host step here, the host's answer to the guest's join (below) lets it
  in.
- Guest, on `GuestAgreed`: pushes `JoinHostWorld { uid, host, match_type }` (033,
  `CoopReason::MatchJoin`). 033's executor checks the guest as official
  `onGuestUnitAgreedResultNotify` does (`REASON_SELF_MP_UNAVAILABLE` through `join::agreed_result`
  when it may not leave; it stays home), then asks the host's world over `mp.match_join`, the
  official `PlayerApplyEnterMpAfterMatchAgreedNotify`. The host answers after its own checks
  (`onPlayerApplyEnterMpAfterMatchAgreedNotify`: in its own world, in a match of that type, the
  world enterable, free slots, world level), writing the guest's allowance on a success, and the
  guest gets that answer through `join::agreed_result`: `REASON_SUCC` before the move,
  `REASON_TARGET_SCENE_CANNOT_ENTER` on a refusal (033 has the details). Since the allowance comes
  with the answer, multi pushing `GuestAgreed` to both worlds at once races nothing. The guest's
  world task then extracts it (021); its runtime `MatchState` is gone with it, which is fine: the
  host's unit tracks it.
- Host, on `match_state::on_member_joined` and `on_member_left` (032's routes of 033's events):
  pushes `ReportMatchMember`, so multi counts the guest in the host's unit and frees its slot.
  A guest that has not arrived within the 360 s slot loses it in multi, which keeps matching to
  fill the place.
- The match ends with `Removed { Finished }` once the host's world holds the pool's player cap
  (4, or 2 for a chess dungeon), or `Removed { Timeout }` after 3600 s with no guest on the way
  (037).
- Entering the domain is the players' choice, through 050's candidate team at the entrance, as
  for any co-op world. A player whose candidate team invite succeeds while it is still matching
  is interrupted: `on_team_started` pushes `CancelMatch` with `Interrupted` (official
  `DungeonHandler::onDungeonCandidateTeamInviteReq` sends `MATCH_UNIT_REMOVE_OP_INTERRUPTED` for
  the sender, not the invitees).
- General and card game, on `TeamFormed`: 037 pushes it to every member, and only the first
  member (the `TeamConfirm` host) acts, as official sends `GeneralMatchFinishNotify` to one
  player: it pushes `PreApproveGuests` for the other members, then `StartMatchedPlay { host,
  target, members }`, executed by the seam; the others only get the result notify. Official
  `onGeneralMatchSucc` starts the play of the row's `matchSubType`, and only logs when the row is
  missing or the activity is not open, sending nothing; the executor starts hide and seek's play
  and char amusement's dungeon, does nothing for bounce conjuring (official's default case) and
  only logs the rest, with no stop notify. A card game team needs nothing here: multi creates the duel, and the game
  glue hands it to 074's `duel::on_match_formed`, which takes the players to the table (037).

### Punishment (`punish.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct MatchPunish {
    pub entries: BTreeMap<u32, PunishEntry>,   // match id (dungeon matches use 0)
    pub last_refresh: UnixMillis,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PunishEntry { pub times: u32, pub end: UnixMillis }

pub fn punish(p: &mut MatchPunish, rows: &[MatchPunishRow], match_id: u32, now: UnixMillis);
pub fn force_quit(world: &mut World, player: Entity, match_id: u32);
pub fn ban_end(p: &MatchPunish, match_id: u32, now: UnixMillis) -> Option<UnixMillis>;
pub fn refresh(p: &mut MatchPunish, now: UnixMillis, day_start: impl Fn(UnixMillis) -> UnixMillis);
```

Official `PlayerMatchComp` never bans: `matchPunish` is called by the plays when a player force
quits after the match, so a confirm refusal or timeout brings no ban here. `force_quit` is that
hook on a player (the `MatchPunish` inserted if missing, the world's clock and daily rules); the
game calls it for each official caller built here:

- hide and seek, `HideAndSeekMultistagePlay::tryPunishQuitPlayer` from `onPlayerLeaveWorld`:
  051's `quit_punish` answers whom an entered player's leave bans in a play that records its
  score (`is_record_score_`, here a play with a match id: only `startHideAndSeekByMatch` passes
  it true, no GM start here asks for it): the leaver for `LOGOUT` and `BACK_MY_WORLD`, the scene
  owner for `KICK_BY_OWNER`, each uid once a play (`punish_uid_set_`), and nobody once the owner
  is banned, the owner marked only once `findOnlinePlayer` finds it. The game's `leave_world`
  calls the seam's `punish_leaver` before the save and before a host's dissolve sends its guests
  home, mapping as official `getLeaveWorldReason`: a logout, an expired grace, a disconnect
  without a grace and a server kick (no destination) to `LOGOUT`, the host's kick (`Target::Own`
  with `TeamKick`) to `KICK_BY_OWNER`, a return to the own world (`backMyWorld`'s `TEAM_BACK`:
  `Target::Player` naming the leaver, or `Target::Own` with `TeamBack`) to `BACK_MY_WORLD`, and
  any other transfer out (a home, another world) to none. A guest sent home by its host's dissolve
  leaves as `LOGOUT`, as official `kickAllPlayerOnOwnerLeave` takes it out of its scene with no
  destination; a host banned first bans no guest after it. A shutdown and a lost save are no
  player's quit, and neither is a guest's leave in a dissolve such a host leave started (agent
  pick, laxer than official, whose stop logs every player out and so bans as a logout). The play's info now shows
  `is_record_score` from the same flag;
- bounce conjuring, `BounceConjuringGallery::onPlayerLeaveScene`: a running gallery started for
  more than one player bans its leaver while another player stays in the scene (agent pick:
  official's `getPlayerCount` read with the leaver already out), from the first match row of
  `MATCH_SUB_TYPE_BOUNCE_CONJURING` (7.2's 1002), which official `onStart` takes;
- char amusement, `CharAmusementMultistagePlay::onLeaveScene`'s `doMatchPunish`: a play with a
  match id bans its leaver while its team keeps another uid. The match id comes from the dungeon
  context, which only `onGeneralMatchSucc`'s char amusement case fills (see "Matched char
  amusement" below); a draft or GM entry keeps 0 and bans nobody.

The two scene leaves are world-scene `player_leaving` hooks in the game seam, as the chess punish,
so a logout's ban lands before the save snapshot. A host's dissolve keeps official `onLogout`'s
order (the host leaves its scene, its galleries stop on the owner's leave, then its guests go): the
dissolve runs the host's bounce conjuring ban while its guests still stand in the scene, marks the
world `Dissolving` with the host's reason, and a guest leaving a scene the host stands in is not
banned by bounce conjuring, as official's gallery has stopped by then. A shutdown or lost-save host
leave skips the host's ban too. Char amusement and chess run in dungeon worlds, which no dissolve
ends. The scene hooks cannot see the leave reason: a player's own shutdown or lost-save leave
outside a dissolve still bans there (only a dungeon world stops its players one by one; a lost save
keeps no ban). Known gap, as the chess punish: a ban lands before the snapshot, so a leave whose
snapshot fails and that re-enters the player (`LeaveAborted`) keeps the ban, and a stopping world's
retried extract runs the scene hooks twice, so bounce conjuring can ban twice; both need a failed
save. Not built: the island party galleries (down hill, raft, sail) and
`IslandPartyMatchGallerySceneTransferAwaiter`. Official's galleries ban a leaver only in a
gallery whose start source is `GALLERY_START_BY_MATCH`, while another player stays, by the
`ActivityIslandPartyStageExcelConfigData` row's `matchId`; only that transfer awaiter sets the
source, and it waits on an island party activity kind and the server-only transfer columns
([079](079_SERVER_DATA.md#gallery-transfer-points-and-timeout)), so the hook would have no
caller. `SceneTransferGuardComp::tryPunishQuitPlayer` neither: the guard starts only in plays
not built here (033, MP-7).

Hide and seek's settle ban, official `doPlayerDisappearPunish`, is built. A matched play
(`is_record_score_`) keeps official's `seek_start_time_` (set as the seek stage starts),
`player_disconnect_map_` (a play player's disconnect time, the game's `on_disconnect` calling
world-play's `hide_and_seek::on_disconnect`) and `player_disappear_map_` (official
`updatePlayerDisappear` at each re-entry: the seconds since the later of the disconnect and the
seek start, nothing before the seek, the disconnect cleared either way). The seek stage's
successful end (official `settleHideAndSeek(..., true)`) emits `HideAndSeekDisappeared` with each
play player standing in the play's scene and not yet banned: `Disconnected` when still
disconnected, else `Away { secs }` when it missed any seek time. The game seam bans a disconnected
player once; for one away it adds the seconds to its own activity's saved rest
(`HideAndSeekDetailBin.disappear_time`, official `HideAndSeekScheduleBin.disappear_time`) and
bans once each time the total passes `firstPunishDisappearTime`, taking `repeatPunishDisappearTime`
off after each, at most four times (then the rest is forgotten), and saves what is left. Only an
activity with `isPunishDisappear` bans: the 7.2 rows lack the three server-only columns, so the
official 3.4 rows stand in as feature-activity's `DISAPPEAR_RULES` code table (5111: 180 s and
120 s; 5023: off; a pack overlay takes over only if a later activity's rows differ), the gap kept
in [079](079_SERVER_DATA.md#hide-and-seek-disappear-punish). Not built: official's
`leave_uid_set_` skip, so a player who left the world and came back to a running play still
counts a leftover disconnect; the leave itself bans or is forgiven, and the settle skips anyone
banned or off the play's scene, so the difference is negligible. As official, a held player
banned as disconnected at the settle is banned again when its reconnect grace runs out during the
settle stage (`doPlayerDisappearPunish` adds nobody to `punish_uid_set_`), and the missed time is
wall-clock seconds, so an admin clock shift forward during a seek counts as missed time. `punish`, below
`force_quit`: `refresh` first, `times += 1`, `end = max(end, now) + punishTime` of the row with
`times`, or of the last row when `times` is past the table. `refresh`, official
`refreshMatchPunish`: each daily reset crossed since `last_refresh` (054's boundary) forgives
`DAILY_RECOVER` force quits, and an entry at 0 whose ban has run out is dropped. Official reads the
count from `CONST_VALUE_MATCH_PUNISH_DAILY_RECOVER`, which the 7.2 client lacks
([079](079_SERVER_DATA.md#match-punish-daily-recover)), so `DAILY_RECOVER` is `u32::MAX` (every
force quit forgiven at the reset, the earlier agent pick) until it is recovered. A running ban
still refuses a general start (`MP_MATCH_IN_PUNISH`, with `punish_end_time`).
`PlayerGetForceQuitBanInfoReq`, official `onPlayerGetForceQuitBanInfoReq`, reads the match id of
the scene owner's running hide and seek play and answers `expire_time` as the ban the next force
quit would earn (`punishTime` of `times + 1`, the last row past the table, the count read without a
refresh), empty with no such play or a play without a match (match id 0). The match id comes
through the `HideAndSeekMatch` resource the game sets: the world owner's running play (062's
`findCurrentHideAndSeekPlay`, the seam's `running_play`), its `HideAndSeekPlay::match_id`. Only
official `startHideAndSeekByMatch` gives a play a match id, built as the game's matched start
(FEA-382) and its GM twin `hideandseek match <map_id> <match_id>` (ours: the world's players as the
team); the GM and draft starts give 0. The 7.2 command id of the request is unknown (FEA-331), so
no 7.2 client reaches it yet.

### Invite flows (`invite.rs`)

Draft, mp play and scene play all run "owner asks, guests in the same world reply, all must
agree before a deadline". One plain struct serves the draft (no trait); the mp play keeps
official's own `InviteInfo` counting in `mp_play.rs` (no deadline timer, the owner counted as
agreed, the start and the result settled apart):

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteFlow {
    pub owner: Uid,
    pub guests: BTreeMap<Uid, Option<MatchReply>>,   // None: not answered yet
    pub deadline: UnixMillis,
    pub timer: TimerId,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteOutcome { Pending, AllAgreed, Refused(Uid), TimedOut }

impl InviteFlow {
    pub fn reply(&mut self, guest: Uid, reply: MatchReply) -> Result<InviteOutcome, Retcode>;
    pub fn expire(&self) -> InviteOutcome;
}
```

Flows live on the owner's entity as `ActiveInvite { id: u32, stage: Stage, flow: InviteFlow }`
with `Stage::{Invite, TwiceConfirm}`; only drafts use it (below, mp play and scene play), so it has
no kind. `timer` is an `Option<TimerId>`. As official `onGuestReplyDraftInvite` counts, a flow
settles once every guest answered (`AllAgreed`, or `Refused` naming the first refuser) or at its
deadline (`TimedOut`); the owner agrees implicitly. A guest's reply resolves the owner through
`MatchFacts::world_host` and `PlayerIndex`. A guest leaving the world (`on_member_left`) counts as
a refusal, whatever it answered before (agent).

### Draft (`draft.rs`)

1. `DraftOwnerStartInviteReq { draft_id }`, official `startDraftProgress` order: a draft running
   (`DRAFT_HAS_ACTIVE_DRAFT`); the row (`FAIL`); official `checkDraftExec`, an activity exec
   refused as `ACTIVITY_CLOSE` (stub-only activities, an `execSubType` of
   `DRAFT_EXEC_SUB_ISLAND_PARTY` included), and an autostart gallery refused with `FAIL` (agent
   pick: official runs it, so no code of its own refuses it, but its executor needs gallery
   columns only the official server holds, and a `SUCC` with nothing run leaves the client
   waiting); owner not the world host
   (`DRAFT_NOT_IN_MY_WORLD`); in a world of two or more, fewer than `minPlayerCount` players (`DRAFT_PLAYER_NOT_ENOUGH`); the
   owner in a dungeon (`DRAFT_INCORRECT_SCENE`); the first guest in a dungeon
   (`DRAFT_GUEST_NOT_IN_DRAFT_SCENE` with `wrong_uid`, official `checkGuestDraftStart`). With
   guests it starts `InviteFlow` with `confirmCountDown` seconds and sends `DraftOwnerInviteNotify`
   to the world. A lone owner takes official `checkSinglePlayerDraftStart`'s path: no
   `minPlayerCount`, no invite notifies, `RunDraftExec` for the owner alone at once. Not built: the
   start limit type and other-player pre-enter checks.
2. `DraftGuestReplyInviteReq`: `DraftGuestReplyInviteNotify` to the world; on `AllAgreed`,
   `DraftInviteResultNotify { is_all_agree: true }`, then, for a row with the twice confirm flag,
   the second round with `twiceConfirmCountDown` (`DraftOwnerTwiceConfirmNotify`, replies,
   `DraftTwiceConfirmResultNotify`), as official `onGuestReplyDraftInvite` reads
   `is_need_twice_confirm`; a row without it runs the exec at once. A refusal or timeout ends the
   draft with `is_all_agree: false`. The flag is scrambled in 7.2: `MMAEHAEJPDE`, true on the
   galleries 1001, 1003 to 1005 and 2001 to 2004 only, is read as it (agent, client recovery in
   018).
3. The invite all-agreed, before the second round (a lone owner: at the start, before the exec),
   as official `transferPlayerToDraftPos`: push `MoveToDraftPositions` for a `Gallery` exec only
   (official skips the autostart galleries and the activity execs, which place their players).
4. Both rounds agreed: push

```rust
#[derive(Debug)]
pub struct RunDraftExec { pub host: Uid, pub draft_id: u32, pub exec: DraftExec, pub param: u32,
                          pub players: Vec<Uid> }
impl Intent for RunDraftExec {}
#[derive(Debug)]
pub struct MoveToDraftPositions { pub host: Uid, pub draft_id: u32, pub players: Vec<Uid>,
                                  pub positions: Vec<DraftPosition> }  // group, config
impl Intent for MoveToDraftPositions {}
```

`DraftExec` is `Gallery`, `AutostartGallery` or `Activity`, read from the row's `exec` string (34
values in 7.2; the row keeps the string) and `execSubType` (the six 7.2 autostart galleries are
island party ones, so `Activity`). `players`, in both intents, is the host then the guests still
in the world (agent: official walks its world's player map, an unordered map, so its order is
not reproducible). The seam moves each player in turn to the next `transferConfig` position that
resolves (official `findDraftPos`: a `points` entry of the group's script, by group id alone) in
the host's current scene: as official, it first sets the player's location there
(`Scene::setPlayerLocation`, world-scene's `place_player`; a player in another scene is placed on
arrival instead, since one location is kept per player), then jumps with
`ENTER_REASON_DRAFT_TRANSFER`; a position that does not resolve or a refused jump passes to the
next player, as official's index only advances on a jump. The points are server Lua
(`079#server-group-block-and-scene-lua`). The seam executes `Gallery` through 051, as official
`onDraftProgressFinish`: `initGallery` with every player of the host's scene, then
`startGallery` of the row's `param` (051's `gallery::start`), a refusal logged. `AutostartGallery`
is refused at the start as above and has no executor: official moves each player to the next
point of the gallery row's transfer group and config list (`transferPlayerToAutoStartGalleryPos`,
in uid order) and starts a `DraftGallerySceneTransferAwaiter`, which loads the row's pre-register
groups, sends `GalleryWillStartCountdownNotify` to each arriving player, and at the row's transfer
timeout starts the gallery with the arrived players, or fails it with one or none. Those four
gallery columns are server-only ([079](079_SERVER_DATA.md#gallery-transfer-points-and-timeout)),
and no draft row reaches the path: every autostart gallery draft, in 3.4 as in 7.2, is an island
party one, refused as an activity. Every other value belongs
to an activity, which is stub-only (human ruling), and is refused at the start as above. The guest
replies (`DraftGuestReplyInviteReq`, base command 1783, 7.2 2104; `DraftGuestReplyTwiceConfirmReq`,
1784, 7.2 23440) are registered as `on_guest_reply_invite` and `on_guest_reply_twice_confirm`,
which run `draft::guest_reply` and answer with the matching `Rsp` echoing the draft and the answer.

### Mp play and scene play (`play.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct PlayRecords {
    pub mp_plays: BTreeMap<u32, PlayRecord>,      // mp play id
    pub scene_plays: BTreeMap<u32, PlayRecord>,   // scene play id
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayRecord { pub entry_id: u32, pub play_type: u32, pub closed: bool,
                        pub phase: u32, pub reward_remaining: Vec<Uid> }
```

Built: the records, their save part and `play::on_play_opened` and `on_play_closed` for the seam.
Scene play records are opened and closed by the seam's scene play code (051's GM
`sceneplay`). Mp play records follow official 3.4 `PlayerMpPlayComp` (FEA-380):

```rust
pub enum MpPlayRefusal { TypeStillOpen(u32), NoSuchPlay }
pub fn open_mp_play(world: &mut World, player: Entity, play_id: u32, record: PlayRecord)
    -> Result<(), MpPlayRefusal>;
/// The closed play's entry, `None` when it was closed already.
pub fn close_mp_play(world: &mut World, player: Entity, play_id: u32)
    -> Result<Option<u32>, MpPlayRefusal>;
```

- `open_mp_play`, official `openMpPlay`: a play of the record's `play_type` that is not closed
  refuses it (`TypeStillOpen` with that play's id, the same id included); a closed one of the
  type is dropped (its owed rewards with it), then the record goes in.
- `close_mp_play`, official `closeMpPlay` and `BaseMpPlay::close`: no record is `NoSuchPlay`; a
  closed one answers `Ok(None)`; otherwise it is marked closed, its owed rewards are dropped
  (official `BaseMpPlay::clear`; no world levels are kept to clear) and, when the player's match
  targets this mp play id (official `getMatchMpPlayId`), the match is cancelled
  (`CancelMatch` with `Cancelled`, official `cancelMatch`'s `PLAYER_CANCEL`).
- The seam (`seam/mp_play.rs`) builds the record from the play's `MpPlayMatchExcelConfigData`
  row (`play_type`) and its first `MpPlayGroupExcelConfigData` entry (official
  `randomOneMpConfigId`), loads the entry's `group_list` with its `revise_id` on the main world
  at an open and unloads them at a close (official `loadDynamicGroup` and `BaseMpPlay::close`),
  loads them again at a login that is not a relogin (official `BaseMpPlay::onLogin`), and
  installs world-gadget's `MpPlayRead`: the world owner's open play, `prepare_end_time` 0.
- Callers: feature-activity's `ToggleMpPlay` intent from a cond's `OPEN_MP_PLAY` or
  `CLOSE_MP_PLAY` exec (official `BaseActivity::execAction`; the 7.2 rows have one, Crucible
  5001's cond 500102 on mp play 1), and the GM `mpplay open|close <play_id>` (official GM
  `MPPLAY OPEN` and `CLOSE`). Aster 2001, Dragonspine 3001, 5020 and 2009 open scene plays 2, 3,
  4 and 5 through the scene mp play execs below, not mp plays.
- Outside the own world (a guest, or a guest's transfer login) the record still changes but no
  group loads or unloads: official loads on the player's own main world scene, and the next
  own-world login loads an open play's groups again.
- The play itself (`jumpMpPlay`, `prepareMpPlay`, the battle, the reward gadget and
  `takeReward`) and the GM's `CLEAR` and `MATCH` are below, "Mp play battle".

Scene play records also follow official 3.4 `PlayerScenePlayComp` and `BaseScenePlay` (FEA-384),
opened by an activity cond's scene mp play execs:

```rust
// feature-activity mp_play.rs
pub struct ToggleScenePlay { pub uid: Uid, pub play_id: u32, pub change: ScenePlayChange,
    pub activity_id: u32 }
pub enum ScenePlayChange { Activate, Open, Close }
// the seam's answer to an open that went through, none to a refused one
pub struct ScenePlayOpened { pub uid: Uid, pub activity_id: u32, pub play_id: u32 }
// game seam/scene_play.rs, each Err only logged by the exec, answered by the GM
pub(crate) fn activate(world: &mut World, player: Entity, play_id: u32) -> Result<(), String>;
pub(crate) fn open(world: &mut World, player: Entity, play_id: u32) -> Result<(), String>;
pub(crate) fn close(world: &mut World, player: Entity, play_id: u32) -> Result<(), String>;
```

- feature-activity reads `NEW_ACTIVITY_ACTION_ACTIVATE_SCENE_MP_PLAY`, `OPEN_SCENE_MP_PLAY` and
  `CLOSE_SCENE_MP_PLAY` (`param[0]` the scene play id, no param or an unreadable one refused as
  official `execAction`) and asks the seam with `ToggleScenePlay`. 7.2 rows: Aster 2001 (2001114
  activates 2, 2001303 opens it, 2001304 and 2001303's expiry close it), Dragonspine 3001 (3001204
  activates 3, 3001203 opens it, 3001105 and 3001203's expiry close it), 5020 (5020001 activates
  4, 5020010 opens it, 5020001's expiry closes it) and Winter Camp 2009 (2009007 activates and
  opens 5, its expiry closes it).
- `activate`, official `createAndInitScenePlay` then `activateScenePlay`: a record not closed
  refuses it (`scene play already exist`); otherwise a fresh record (`play_type` from the
  `MpPlayMatchExcelConfigData` row, the first entry as `randomOneMpConfigId`) in phase
  `Activated`, the entry's `activate_group_list` loaded with its `revise_id`.
- `open`, official `openScenePlay`: only an `Activated` record opens (a missing, closed or open
  one is refused); phase `Open`, the entry's `group_list` loaded, then `EVENT_SCENE_MP_PLAY_OPEN`
  (`param1` the play type, `param2` the play, the player's uid) to each activate group, as
  `notifyScenePlayOpenEvent`. Official always has the main world scene; before it exists here
  (an open in the login hooks, or the player in a dungeon or home) the event waits on the player
  and is raised on its next `SceneInitFinished` in scene 3, once per still-open play.
- `close`, official `closeScenePlay`: no record or a closed one is refused; the play's battle is
  interrupted, the activate groups unloaded and, for an open play, the open groups too, then the
  record is marked closed.
- Each change that went through sends `ScenePlayInfoListNotify`, official `notifyAllData` at the
  end of `activateScenePlay`, `openScenePlay` and `closeScenePlay`.
- Own world rule, as the mp play's: outside the own world only the record and the list change;
  no group loads or unloads, no open event and no battle interrupt (official works on the
  player's own main world scene; the next own-world login loads the groups again).
- The GM `sceneplay open` runs `activate` then `open` (official GM `CREATE`, `ACTIVATE`, `OPEN`),
  `sceneplay close` runs `close`, both refused outside the own world as before; an open whose
  event waits for the main world scene says so.
- Official `WaterSpiritActivity::execAction` holds the scene play its open exec opened
  (`WaterSpiritDetailBin.scene_play_id`, field 2): on the seam's `ScenePlayOpened` it closes the
  one held before (not for the same play, as its region search) and holds the new one, so a
  refused open keeps the old one; it forgets it on a close exec of it and closes it in `onClear`
  (settle and drop here, as its region search play).
- `NEW_ACTIVITY_COND_SCENE_MP_PLAY_ACTIVATED` reads these records through the seam: it holds while
  the player's play of `param[0]` is in phase `Activated` (official `checkCondIsMeet`), so
  3001203 and 5020010 meet once plays 3 and 4 are activated and open them; the pass after the
  open expires them, closing play 3 through 3001203's expire exec (062 "Scene mp play activated
  cond").
- 7.2's day execs (`Server/NewActivityExec.json`: 2001 and 3001 close on day 15, 5020 activates
  on day 1) need no reader: each is a meet exec of a `DAYS_GREAT_EQUAL` cond (2001304, 3001105,
  5020001) the cond pass already runs on that day (062 "7.2 day execs").
- Tests: the three execs read their play id and refuse a missing one; each asks the seam; the
  water spirit holds, replaces and closes its scene play; the seam's activate, open and close
  move the phase, load and unload the two group lists, refuse out of order and only record
  outside the own world; an open before the main world scene raises its event once the scene
  is up; the water spirit swaps its held play only on the seam's answer.

Scene play: `ScenePlayOwnerCheckReq` (7.2 21411), `ScenePlayOwnerStartInviteReq` (22320) and
`ScenePlayGuestReplyInviteReq` (25808) are answered in `scene_play.rs`, official
`ScenePlayHandler` over `PlayerScenePlayComp`'s `checkInviteFlowCond`, `startInviteFlow`,
`onInviteFlowEnd` and `onGuestReplyInvite`. No 7.2 scene play opens outside an activity action,
so the check answers `MP_PLAY_NOT_ACTIVE` in practice.

```rust
/// Official `PlayerScenePlayComp::InviteInfo`, counted as the mp play's.
#[derive(Component)] pub struct ScenePlayInvite(pub MpPlayInvite);
pub fn check_invite(world: &World, player: Entity, play_id: u32, is_skip_match: bool)
    -> Result<(), StartRefusal>;
```

- A play is open when its record's phase is `Open` (official `isScenePlayOpen`).
- `check_invite`, official order: in no world (`FAIL`; a home is a world here, as official
  `getCurWorld`, so it runs the checks below and the match check refuses it); the owner's, then each world player's play
  not open (`MP_PLAY_NOT_ACTIVE` naming the player; the host-first walk is agent, as the mp
  play's); official's battle check (the owner's battle of the play already enabled, `FAIL`
  naming the owner), from `MatchFacts::scene_play_battles`, which the seam writes from 051's
  battles and refreshes on each `ScenePlayBattleToggled`; then `check_skip_match` for a skip, its refusal naming nobody (official returns
  `wrong_uid` 0 there), else `check_availability` naming the owner. No feature switch.
- `ScenePlayOwnerCheckReq`: the answer echoes `play_id` and `is_skip_match`, `check_invite`'s
  refusal and `wrong_uid`, then a reward still owed to the owner (`MP_PLAY_REMAIN_REWARDS`,
  naming the owner); `param_list` stays empty (the checks here carry no params).
- `ScenePlayOwnerStartInviteReq`: the answer echoes both fields with `check_invite`'s retcode;
  in no world `FAIL`; a lone owner ends the invite flow at once (official `onInviteFlowEnd`): a
  skip pushes `EnableDirectBattle { owner, play_id }`, which the seam runs as 051's direct
  battle (the answer stays `SUCC` whatever it does, as official's), otherwise `check_availability` and the match starts as an mp play
  match of the play id (official `startMatch(MATCH_TYPE_MP_PLAY, play_id)`), a refusal only
  logged. With guests, official sends each player `ScenePlayOwnerInviteNotify { invite_cd,
  is_remain_reward }` and keeps the invite until `now + cd + 5` s; until the countdown is
  recovered ([079](079_SERVER_DATA.md#mp-play-and-scene-play-invite-countdown)) the start
  answers `FAIL` and opens no invite, as the mp play's.
- `ScenePlayGuestReplyInviteReq`, official order: in no world, or the guest the world's host
  (`FAIL`); the host's play not open, its invite missing, for another play or past its deadline,
  or no `MpPlayMatchExcelConfigData` row (`FAIL`). Then `ScenePlayGuestReplyNotify` to the world
  but the guest, the reply counted, `ScenePlayInviteResultNotify { is_all_agree }` to the world
  once every player answered, and the flow's end (above) once every player agreed, which drops
  the invite. The answer echoes `play_id` and `is_agree` with the retcode.

Tests: the open check naming its player, the skip and match refusals, a home against no world,
the owed reward, the echo, a lone owner's start and skip, the start with guests, the reply's
notifies and start, a refusal, the late and stray replies, a play no longer open.

### Mp play owner check, invite and guest reply (`mp_play.rs`)

Official `MpHandler::onMpPlayOwnerCheckReq`, `onMpPlayOwnerStartInviteReq` and
`onMpPlayGuestReplyInviteReq` over `PlayerMpPlayComp`'s `checkInviteFlowCond`, `startInviteFlow`
and `onGuestReply`. `MpPlayOwnerCheckReq` (7.2 29037), `MpPlayOwnerStartInviteReq` (8549) and
`MpPlayGuestReplyInviteReq` (21206) are registered with `on_request`.

```rust
/// Official `PlayerMatchComp::checkMatchAvailability`, shared with `check_start` (request.rs).
pub(crate) fn check_availability(world: &World, player: Entity) -> Result<(), Retcode>;
/// Official `checkSkipMatchAvailability`.
pub fn check_skip_match(world: &World, player: Entity, play_id: u32) -> Result<(), Retcode>;
/// Official `checkInviteFlowCond`; the refusal names the player (`wrong_uid`).
pub fn check_invite(world: &World, player: Entity, play_id: u32, is_skip_match: bool)
    -> Result<(), StartRefusal>;

/// Official `PlayerMpPlayComp::InviteInfo`, on the owner; runtime only, replaced by each start.
#[derive(Component)]
pub struct MpPlayInvite { pub play_id: u32, pub agreed: Vec<Uid>, pub refused: Vec<Uid>,
                          pub deadline: UnixMillis, pub is_skip_match: bool }
pub struct ReplyEffect { pub start: bool, pub all_agree: Option<bool> }
impl MpPlayInvite {
    /// Official `onGuestReply`'s counting over the world's player count.
    pub fn reply(&mut self, guest: Uid, reply: MatchReply, players: usize) -> ReplyEffect;
}
```

- `check_availability`, in official order: not in the own world or in a dungeon
  (`MATCH_INCORRECT_SCENE`), not `Idle` (`MATCH_ALREADY_IN_MATCH`), `OPEN_STATE_MULTIPLAYER`
  closed (`MP_OPEN_STATE_FAIL`). `check_start` runs it before its own checks. Not built for want
  of a fact, as in `check_start`: the client data version ban (a server config switch official
  ships off), mp availability (`MP_MODE_NOT_AVAILABLE`), an apply in flight
  (`MATCH_APPLYING_ENTER_MP`), the owner entering another world (`MP_TARGET_ENTERING_OTHER`).
- `check_skip_match`: not `Idle` (`MATCH_ALREADY_IN_MATCH`); no `MpPlayMatchExcelConfigData` row,
  or a row with `isMatchNecessary` (`FAIL`); in no world, or a world of other than one player
  (`FAIL`). Not built, as above: the apply in flight, mp availability, entering another world, and
  another player pre-entering (`MP_IN_MPING_MODE`). `isMatchNecessary` is scrambled in 7.2 and read
  from `NOEINEGEMMC`, true on row 1 only, as 3.4's flag (agent, client recovery in 018).
- `check_invite`: every player of the world, host first, holds the play's record open, else
  `MP_PLAY_NOT_ACTIVE` naming the first that does not (official walks its unordered player map, so
  the host-first order is agent); then `check_skip_match` or `check_availability`, a refusal
  naming the owner. Official's feature switch (`FEATURE_CLOSED`) has no counterpart here; every
  play is switched on.
- `MpPlayOwnerCheckReq`: the answer echoes `mp_play_id` and `is_skip_match`; `check_invite`'s
  refusal with its `wrong_uid`; then the owner's own record missing or closed
  (`MP_PLAY_NOT_ACTIVE`) or holding a reward for the owner (`MP_PLAY_REMAIN_REWARDS`), each
  naming the owner.
- `MpPlayOwnerStartInviteReq`: the answer echoes both fields, with `check_invite`'s retcode (it has
  no `wrong_uid`); then the owner's record missing or closed (`FAIL`). Alone in the world: a skip
  pushes `JumpMpPlay { host, play_id, members }` (official `jumpMpPlay`, which runs the mp play
  itself and never a scene play's `onMatchSucc`; the seam only logs it, no mp play being built),
  otherwise official `startMpPlayMatch`: `check_availability` again,
  then the match starts as `PlayerStartMatchReq`'s does, without its answer. Official's play
  state check (a play past its idle state) has no counterpart: no play runs here. With guests,
  official sends each player `MpPlayOwnerInviteNotify { cd, is_remain_reward }` and keeps the
  invite until `now + cd + 5` s, `cd` being `getInviteValidTimeSec`, a server-only const
  ([079](079_SERVER_DATA.md#mp-play-and-scene-play-invite-countdown)). Until it is recovered the
  start with guests answers `FAIL` and opens no invite (agent: a `SUCC` with no prompt leaves the
  owner waiting).
- `MpPlayGuestReplyInviteReq`, official order: in no world, or the guest the world's host
  (`FAIL`); the host's invite missing or for another play, or past its deadline (`FAIL`; official
  sets no timer, so a late reply is the only timeout); no row, or the host's record missing or
  closed (`FAIL`). Then `MpPlayGuestReplyNotify` to the world but the guest, the reply counted (a
  guest's repeat answer is not counted twice; agree and refuse lists are kept apart, as official),
  and once the agreed, owner included, reach the world's player count, the play starts as a lone
  owner's would (a match, or `JumpMpPlay` for a skip), a failure only logged; once agreed
  and refused together reach it, `MpPlayInviteResultNotify { all_agree }` (no refusal) to the
  whole world. The answer carries the retcode only, as official's.

Tests: the availability checks, the skip-match checks, the record check naming its player, both
owner handlers' answers and starts, the reply counting and its notifies, the late reply. The
start with guests, the prompt and the result on the client are in-game checks waiting on an mp
play that opens.

### Mp play battle (`mp_play_battle.rs`)

Official 3.4 `BaseMpPlay` (`jumpMpPlay`, `onPlayerCountTimer`, `prepareMpPlay`, `onStartTimer`,
`battleMpPlay`, `onBattleStart`, `onBattleStop`, `interruptPrepareState`, `clear`,
`tryRevertMiddleState`, `forcePlayerBackBornPos`, `createRewardGadget`, `checkTakeReward`,
`takeReward`, `findPlayerDropId`) and `PlayerMpPlayComp` (`onMatchSucc`, `jumpMpPlay`,
`transferPlayersToBornPos`, `onMatchCancel`, `clearByGm`, `forceMatchByGm`). The record is the
play: `PlayRecord` gains the runtime `battle` (not saved, as official `MpPlayBin` has no state)
and the saved `reward_world_levels` (official `uid_world_level_map_`).

```rust
pub enum MpPlayState { None, Jump, Prepare, Battle }        // official BaseMpPlay::State
pub struct MpPlayBattle { pub state: MpPlayState, pub prepare_end_time: u32,
    pub battle_started: bool, pub count_timer: Option<TimerId>,
    pub start_timer: Option<TimerId>, pub reward_gadget: Option<Entity> }
pub struct Cleared { pub timers: Vec<TimerId>, pub reward_gadget: Option<Entity> }
pub enum CountStep { Wait, Prepare, Interrupt, PullBack }
pub enum PrepareStep { Countdown, Battle }

impl PlayRecord {
    pub fn clear(&mut self) -> Cleared;                     // official clear
    pub fn jump(&mut self) -> Cleared;                      // clear, then Jump
    pub fn count_step(&self, inside: u32, min_players: u32, in_mp_mode: bool) -> CountStep;
    pub fn prepare(&mut self, now_s: u32, prepare_secs: u32) -> PrepareStep;
    pub fn battle(&mut self);                               // official battleMpPlay
    pub fn settle(&mut self, won: bool, world_levels: &[(Uid, u32)]) -> Cleared;
    pub fn revert_middle_state(&mut self, now_s: u32) -> Option<TimerId>;
    pub fn check_take_reward(&self, uid: Uid, drop: Option<DropId>, resin_short: bool)
        -> Result<(), Retcode>;
    pub fn take_reward(&mut self, uid: Uid) -> bool;
}
pub fn revert_middle_state(world: &mut World, player: Entity, play_id: u32);
pub fn clear_by_gm(world: &mut World, player: Entity);
pub fn force_match_by_gm(world: &mut World, player: Entity, play_id: u32) -> Retcode;
```

- `clear`: state `None`, prepare end 0, battle not started, owed rewards and world levels
  dropped; the count and start timers and the reward gadget come back for the seam to cancel and
  destroy.
- `jump`, official `BaseMpPlay::jumpMpPlay`: `clear` then `Jump`; the seam starts the 5 s
  repeating count timer. `count_step`, official `onPlayerCountTimer` after counting the world's
  players inside the entry's `centerRadius` of `centerPosList`: in `Jump`, `Prepare` once the
  inside count reaches the match row's `minPlayers`; in `Prepare` with the world no longer
  multiplayer, `Interrupt`; in `Prepare` or `Battle` otherwise, `PullBack` (the outside players
  that are connected, not in a transfer and have an avatar jump to the born point); else `Wait`.
- `prepare`, official `prepareMpPlay`: `Prepare`, `prepare_end_time = now + prepareTime`; a
  nonzero time is a `Countdown` (the seam starts the one-shot start timer, whose end runs
  `battle` only while still in `Prepare`, official `onStartTimer`), 0 goes straight to `Battle`.
  The seam sends `MpPlayPrepareNotify { mp_play_id, prepare_end_time }` to the world and raises
  `EVENT_MP_PLAY_PREPARE` (`param1` the play id) on the entry's notify groups, then
  `EVENT_MP_PLAY_BATTLE` the same way at `battle`. Each notify group is found as official
  `notifyGroupEvent` finds it, through `Scene::findGroup` (world-group's `find_or_load_group`):
  a group not loaded yet is loaded first, a dynamic group nobody registered is not.
- An interrupt (official `interruptPrepareState`) is `clear`, `MpPlayPrepareInterruptNotify` to
  the world and `EVENT_MP_PLAY_PREPARE_INTERRUPT`; a close in `Prepare` interrupts first, as
  official `close`.
- The head group. Official 3.4 `BaseMpPlay::open` and `onLogin` register only the entry's
  `groupList` (`loadDynamicGroup`, unregistered by `close`). The born, reborn and reward groups
  are read for their points from the group script alone (`findBornScenePosRot`,
  `findRewardPosRot`), and otherwise reached only by `notifyGroupEvent`'s `Scene::findGroup`,
  which refuses a dynamic group nobody registered (the 3.4 server's
  `forbid_find_unregister_group`, on by default). Mp play 1's head group 305001001 sits in 3.4
  activity 5001's block with `dynamic_load = true`; cond 500101's
  `NEW_ACTIVITY_ACTION_ACTIVE_GROUP` names it, but official `isGroupValid` skips activity conds
  for a dynamic group, and nothing registers it. So official 3.4 never loads it and its crucible
  gadget never spawns. Built on open question 2's assumed answer: with `[game.groups]
  mp_play_head_groups` on (off by default), the seam's `mp_play::play_groups` adds the entry's
  nonzero born, reborn and reward groups to its `groupList`, so an open and an owner's login
  register them and a close unregisters them; the pack's copy in scene 3's block 3003 then loads
  by distance like any registered dynamic group.
- The battle itself is the crucible gadget's play (051's `GadgetPlay`, official
  `GadgetCruciblePlay`): its start marks `battle_started` (official `onBattleStart`), its stop
  calls `settle` (official `onBattleStop`): `clear`, then on a win every world player owes a
  reward at its own world's level (official reads the player's own world, 0 when that fails); a
  reward still owed makes the seam spawn the reward gadget; a match still targeting the play is
  cancelled.
- Battle scores, official `GadgetCruciblePlay::getBattleScore` and `calculateBattleInfo` in
  world-gadget's `play.rs`, with `CrucibleScoring` from `CONST_VALUE_CRUCIBLE_CONFIG` (7.2: a
  900 s budget, `Fire,Water,Grass,Electric,Ice,Frozen,Wind,Rock,AntiFire`). The team score is
  the budget less the cost time, 0 past it. A player's element score sums its uid values under
  the element names; the first player with the highest nonzero score is the top scorer. Each
  nonzero `<element>_ball` value of a name that reads as an `ElementType` is a ball submit;
  the first player with the most balls is the top submitter. The game's
  `MpPlayBattleHooks::scored` feeds `CrucibleMaxScore`, then each `CrucibleBallSubmitted`, then
  `CrucibleMaxBall` to their players' watchers, then hands out titles (`assign_titles`): each
  of the play's battle watchers (`MpPlayWatcherConfigData`, highest priority first) goes to the
  first world player without a title who finished it. `GadgetPlayStopNotify` carries the team
  score, and each uid info its title's watcher id and score: the top score for a
  `TRIGGER_CRUCIBLE_MAX_SCORE` title held by the top scorer, the most balls for a
  `TRIGGER_CRUCIBLE_MAX_BALL` one held by the top submitter, else 0 (official
  `fillPlayerInfo`).
- The settle event, official `MpPlayBattleSettleEvent`: after the reward gadget and before the
  match cancel, each world player gets `MpPlayBattleSettled` with the play type, the outcome,
  its own element score (0 without one), the team score and the world owner's world level.
  Player-watcher's `TRIGGER_CRUCIBLE_ELEMENT_SCORE` adds the score of a Crucible battle (play
  type 1), won or lost; `TRIGGER_CRUCIBLE_WORLD_LEVEL_SCORE` counts a win whose team score
  reaches `param[0]` in a world at the player's own world level; `_MAX_SCORE`, `_MAX_BALL` and
  `_SUBMIT_BALL` (`param[0]` the element type, 0 for any) count their events. As official,
  `TRIGGER_MP_PLAY_BATTLE_WIN` hears only the scene play settle, so the Crucible's win rows do
  not move on an mp play battle.
- The battle watchers, official `onPlayerJoin` and `onPlayerExit`: the battle start drops and
  re-adds each world player's battle watchers (051's `BattleWatchers`), the stop deletes them
  after the settle.
- Halfway joins and leaves, official `GadgetCruciblePlay::onWorldPlayerChangeEvent`, while the
  crucible play is started: a player spawning into the world joins it halfway (its battle
  watchers dropped and re-added); a player leaving the world loses its uid values (official
  also drops its score and title, which only the stop fills here) and its battle watchers.
  World-gadget's `play.rs` runs them from `PlayerPhase::Spawned` and `Leaving` through two more
  `MpPlayBattleHooks`, `join` and `exit`, which the game points at `BattleWatchers`.
- Official `onWorldMpModeChangeEvent`: a started crucible play in a world no longer multiplayer
  stops as a loss (`GadgetPlayBase::stop(false)`, the settle above). World-gadget's
  `play::on_quit_mp_mode`, called by co-op's `quit_now` after the world turns single.
- The Crucible activity's best battle, official `CrucibleActivity` (feature-activity's
  `crucible.rs`, kind `NEW_ACTIVITY_CRUCIBLE`): the game hands every opening Crucible activity of
  each world player, as official observes each, the settle as official `MpPlayBattleSettleEvent`
  sees it (`CrucibleSettle`: play type, outcome, cost time, the world owner's world level and every
  world player's uid). In each of them, a won Crucible battle (play type 1) with a nonzero cost
  time replaces the record when none is kept, its world level is higher, or at the same level its
  cost time is lower; the record keeps the cost time, the world level and each world player's uid,
  nickname and head image (`CrucibleDetailBin`, official `CrucibleScheduleBin`). Its detail
  (`CrucibleActivityDetailInfo`) carries them with the `targetPosList` of the player's Crucible
  play (official `findMpPlayPtrByType` and `findTargetPos`: the first mp play record of play type
  1, open or closed, through the seam's `MpPlayReads`). As official, no notify follows a new
  record. The uids go in uid order (official walks the world's players in its own order). Not
  built: official's `onSettle` group unload (no activity block groups here), its
  `SocialDetialEvent` name refresh and the PSN online id (none here, sent empty).
- `revert_middle_state`, official `tryRevertMiddleState` from `onMatchCancel` (a match stop
  that is not `FINISH` for a match with an mp play id, in the own world): `Jump` goes back to
  `None`; a `Battle` whose gadget never started, 30 s past its prepare end, goes back to `None`
  with its count timer cancelled.
- `check_take_reward`, official `checkTakeReward`: no world level kept for the uid is
  `MP_PLAY_REWARD_NO_QUALIFICATION`, none owed `MP_PLAY_REWARD_HAS_TAKEN`, no drop for the world
  level (`rewardVec[world_level]`, official `findPlayerDropId`) `MP_PLAY_NO_REWARD`, a nonzero
  `resinCost` the player cannot pay `RESIN_NOT_ENOUGH`. `take_reward` drops the uid from the owed
  list; the seam rolls the drop, spends the resin and grants the items as official `takeReward`.
- `clear_by_gm`, official `clearByGm`: every mp play record and the invite go; as official,
  nothing is unloaded or cancelled (a stray timer finds no record). `force_match_by_gm`, official
  `forceMatchByGm`: an open play, then official `startInviteFlow` without the invite checks.
- No force quit hook: official `BaseMpPlay` never calls `matchPunish`; the plays that do are the
  hide and seek play, the island party galleries, bounce conjuring, char amusement and the scene
  transfer guard (see Punishment).

Tests (unit, `mp_play_battle.rs` and `persist.rs`): every transition above, `clear`'s leftovers,
the settle's owed rewards, the four take refusals and the take, the revert's 30 s rule, the GM
clear and match, the saved world levels round trip; world-gadget's scoring, titles and stop
notify, the game's event order and settle event, player-watcher's five Crucible triggers.
In-game: the jump, prepare countdown, battle, interrupt, reward gadget and take, the settle's
scores and titles (catalogue FEA-386 and FEA-387).

### Game glue (`open-shen-game`)

`open_shen_feature_match::PLUGIN` joins `stock_plugins` behind the game's `feature-match` Cargo
feature, in the facade's `all-logic`; the crate links either way, since the seam and co-op use
its types. While it is registered, the seam adds
`multi/matching.rs`, which executes the intents against 037's match service on the region
partition (every `match` subject is partition 0) through `ServerCalls::request_region`, and
re-enters the world with `on_match_reply`:

```rust
fn wants_host(world: &World, target: MatchTarget) -> bool;
fn add_request(target: MatchTarget, wants_host: bool, players: &[MatchPlayer]) -> AddMatchUnitReq;
fn sync_request(world: &World, uid: Uid, players: Vec<MatchPlayer>) -> SyncMatchUnitReq;
fn added(answer: Result<AddMatchUnitRsp, String>) -> MultiReply;     // Started or Failed
fn removed(answer: Result<RemoveMatchUnitRsp, String>) -> MultiReply; // Cancelled
fn confirmed(answer: Result<ConfirmMatchRsp, String>) -> MultiReply; // Confirmed
fn synced(answer: Result<SyncMatchUnitRsp, String>) -> MultiReply;   // Synced
fn remove_reason(reason: RemoveReason) -> MatchRemoveReason;
fn match_event(notify: MatchResultNotify) -> Option<(Uid, MatchEvent)>;
```

- `StartMatch`: each player of this world gets its blacklist (066 through the co-op directory's
  `blacklist`), then `match.unit.add` with the target's kind and id (`Dungeon` and `MpPlay` their
  id, `General` and `Gcg` the match id) and the players host first. `wants_host` is official
  `startMatch`'s `MATCH_IDENTITY_HOST`: set when, for any kind but `General`, the world is
  multiplayer, for `General` when it holds more than one player, or for any kind when a guest's
  pre-enter slot is open (033's `has_pre_entered`, official `isHasOtherPlayerPreEnter`). A refusal is `Failed(retcode)`, a broker error `Failed(FAIL)`, success
  `Started` with `estimate_ms`. A `Gcg` target runs 074's `check_can_match` again for the seat
  (`GcgMatchDeck`); its refusal, which `check_start` already answered, is `Failed(retcode)`. A game
  built without `feature-gcg` sets no `CardGameCheck` and answers a `Gcg` target `Failed(FAIL)`.
- `CancelMatch`: `match.unit.remove` with the reason, `Cancelled`; `ConfirmMatch`:
  `match.unit.confirm` with `agree`, `Confirmed`; `SyncMatchUnit`: `match.unit.sync`, its
  players' blacklists refilled first, as official `updateMatchPlayer` does, since multi replaces
  the players it holds; `Synced`. A broker error is `Err(FAIL)` in each, so a cancel multi never answered stops the
  match here and multi's 20 s sync timeout drops the unit.
- `ReportMatchMember`: published on `match.unit.member`; a failed publish is logged.
- Multi's `match.result` pushes reach the uid's world through the game's push subscriptions and
  become one `on_match_event` call each, run one at a time by a single forwarding task, so a
  world sees them in the order multi sent them. `Started` is never pushed (037 answers it in the add) and
  is dropped with a push carrying no event or a `NONE` reason; a card game team's `duel` is left
  for 074's `duel::on_match_formed`, not in the game.
- Routes: 033's `PlayerJoinedWorld` and `PlayerLeftWorld` to `on_member_joined` and
  `on_member_left`, 050's `CandidateTeamStarted` to `on_team_started`.
- `MatchFacts` is written beside `WorldFacts` by the seam's fact refresh, on the same triggers:
  `world_host` is the owner of a big world and `None` in a home (official `isInMyPlayerWorld`),
  `world_members` the world's players host first then by uid, `in_dungeon` the player's scene.
- `MoveToDraftPositions`: `seam/draft.rs`, with feature-match registered, moves the players as
  `draft.rs` step 3 above says, through world-scene's `begin_transfer` with
  `TransferReason::DraftTransfer`.
- Login burst: `ScenePlayInfoListNotify` at `RANK_SCENE_PLAY` (4200, official
  `PlayerScenePlayComp`'s construction index 42), from `play.rs`: official `notifyAllData` sends
  it even empty and lists the activated and open plays, `fillScenePlayInfo`'s `is_open` set only
  for an open one. A record not `closed` is listed when its saved `phase` is activated or open
  (`PlayPhase`, official `ScenePlayPhase` codes in declared order, none 0 to closed 3).

Not built, as official 3.4 does not: moving matched players into the dungeon. Official
`onHostUnitMatchSucc` only turns the host's world multiplayer (with a jump in place), the agreed
guest transfers into it (033), and the players enter through 050's candidate team at the entrance,
which the host opens; that invite ends the host's match (`on_team_started`). Only the offered
single player gets `PlayerMatchSuccNotify` and confirms; a host sees the matching banner. A card
game team goes to 074's table, never through `StartMatchedPlay`.

- `StartMatchedPlay`: `seam/matched_play.rs` runs official `PlayerScenePlayComp::onMatchSucc` for
  an mp play target (051's "Scene play battles": an open scene play of a host in its own world
  with no battle gets a Match battle). For an mp play target it first runs official
  `PlayerMpPlayComp::onMatchSucc` (the jump below), as official `onHostUnitMatchSucc` calls both.
  `JumpMpPlay` runs `seam/mp_play_battle.rs`'s jump. A general match runs official
  `onGeneralMatchSucc`: first the host's `checkMpModeAvailability` (coop's `mp_mode_available`;
  a refusal only logs and starts nothing), then its hide and seek case for
  `MATCH_SUB_TYPE_HIDE`: `startHideAndSeekByMatch` on the host with the drawn
  param as the map and the team's profiles (`StartMatchedPlay::players`, kept from the confirm)
  for the hider counts: the world owner (`MP_NOT_IN_MY_WORLD`), the map's conds, a map unlock
  read in the map's own scene (`getMapMatchLimitIndexVec`, `HIDE_AND_SEEK_PLAY_MAP_NOT_OPEN`),
  the hunter the first member with the most hider plays, then `initHideAndSeekPlay` on the team,
  `HideAndSeekStart::match_id` kept on the play. Official `onGeneralMatchSucc`'s char amusement
  case for `MATCH_SUB_TYPE_CHAR_AMUSEMENT` ("Matched char amusement" below), nothing for
  `MATCH_SUB_TYPE_BOUNCE_CONJURING` (official's default case). Anything else only logs, as
  official does for a play that is not open.
- Matched char amusement, official `onGeneralMatchSucc`'s char amusement case: on the host, the
  stage's dungeon by 062's `start_char_amusement` (official `createActivityDungeon`'s checks), the
  world turned multiplayer without a jump (official `setIsInMpMode`), then the host alone enters
  from where it stands (point 0, so leaving returns there; official `setQuitPosRot`) with the
  matched uids as the new instance's `DungeonScene::team` (official `setTeamUidSet`), so the
  context's trial avatar slots cover the whole team, and the context keeps the match id.
  Official builds the context and assigns its trial avatars before the mp switch and stops on a
  failure; here the context is built at the entry, but `start_char_amusement` already refuses
  every row it needs (the stage, its first level, that level's trial avatars), so only the entry
  itself can fail after the switch, as official. Each
  matched guest then joins through official `joinPlayerScene`'s char amusement branch in
  `coop/admit.rs`: a host in or bound for a dungeon holding a `CharAmusementContext` takes a
  listed guest inside it (`TransferDest::Dungeon` at the dungeon's own start, agent pick) and
  refuses anyone else with `MP_CUR_WORLD_NOT_ENTERABLE`. Official's match join check
  (`checkMpSceneEnterable(0)`) still refuses a guest once the stage's play runs, as official. The game's executor fills each `MatchPlayer`'s
  `hide_and_seek_hider_count` (official `fillMatchPlayer`) on a start and a sync.
- `JumpMpPlay` and the mp play battle (`seam/mp_play_battle.rs`, "Mp play battle" above): the
  jump, the 5 s count timer and the prepare countdown on the owner, the notifies and group
  events, the born point jumps (`TransferReason::MpPlay`, `ENTER_REASON_MP_PLAY`), world-gadget's
  `MpPlayBattleHooks` from the crucible play's start and stop, the reward gadget
  (`MpPlayRewardPoint`, its appear content) and its take in `seam/interact.rs`; `MpPlayRead`
  answers the record's prepare end. Under the `world-play` feature only; without it
  `JumpMpPlay` has no executor and is dropped with a log.
- `RunDraftExec`'s `AutostartGallery`: not built (`draft.rs` step 1 above). A `Gallery` draft
  starts its gallery (`seam/draft.rs`).

Tests in `multi/matching.rs`: `a_start_becomes_a_unit_of_its_target_with_the_host_first`,
`each_target_maps_to_its_match_kind_and_id`, `every_remove_reason_maps_to_its_bin`,
`an_added_unit_starts_with_its_estimate`, `a_refused_add_fails_with_multis_retcode`,
`a_broker_error_is_a_failure_in_every_reply`,
`a_cancel_multi_held_no_unit_for_answers_its_retcode`, `a_successful_confirm_is_confirmed`, one
test per pushed event kind (`a_host_push_is_the_host_event` to
`a_requeue_push_is_the_requeued_event`), `a_push_without_an_event_is_dropped`,
`a_started_push_is_dropped`, `a_removal_without_a_reason_is_dropped`,
`a_dungeon_start_in_a_multiplayer_world_asks_to_host`,
`a_start_with_a_guest_on_its_way_in_asks_to_host`, `a_sync_carries_each_players_blacklist`
(with `feature-social`); in `seam/facts.rs`:
`match_facts_list_the_host_first_then_by_uid`, `a_home_has_no_match_host`.

## Persistence

Tag `feature-match/match`, scope `Player`, schema 1:

```proto
message MatchCompBin {
  repeated PunishBin punishes = 1;
  uint64 last_punish_refresh_ms = 2;
  repeated PlayRecordBin mp_plays = 3;
  repeated PlayRecordBin scene_plays = 4;
}
message PunishBin { uint32 match_id = 1; uint32 times = 2; uint64 end_ms = 3; }
message PlayRecordBin { uint32 id = 1; uint32 entry_id = 2; uint32 play_type = 3; bool closed = 4;
                        uint32 phase = 5; repeated uint32 reward_remaining_uids = 6; }
```

Official counterparts: `PlayerMatchCompBin` (51), `PlayerMpPlayCompBin` (27),
`PlayerScenePlayCompBin` (36), merged into one tag (agent). `MatchCompBin` is in 010's lock file
with the other save messages. `MatchState`, `MatchFacts` and `ActiveInvite` are runtime.

## Events and intents

- Published intents, all defined in this crate: `StartMatch`, `CancelMatch`, `ConfirmMatch`,
  `ReportMatchMember`, `SyncMatchUnit` (game, `ServerCalls` to multi); `PreApproveGuests`,
  `JoinHostWorld`, `SetWorldMpMode` (executed by 033); `StartMatchedPlay`, `RunDraftExec` (game,
  051 or a log); `MoveToDraftPositions` (game, the seam's transfer).
- Re-entry calls from the game: `on_match_reply`, `on_match_event`,
  `match_state::on_member_joined` and `on_member_left` (032 routes of 033's world events),
  `match_state::on_team_started` (032 route of 050's `CandidateTeamStarted`).
- Called by the seam: `on_play_opened`, `on_play_closed` (scene plays), `open_mp_play`,
  `close_mp_play` (mp plays); `MatchFacts` writes.
- Published events: none. No watcher kind in 061's catalog is a match fact, so this crate
  reports none.

## Packets

Registered with `on_notify` and answered at once with `Outbox::respond`: `PlayerStartMatchReq`.
Registered with `on_request` and answered at once: `PlayerCancelMatchReq`,
`PlayerConfirmMatchReq`, `PlayerGetForceQuitBanInfoReq`, `DraftOwnerStartInviteReq`,
`DraftGuestReplyInviteReq`, `DraftGuestReplyTwiceConfirmReq`, `MpPlayOwnerCheckReq`,
`MpPlayOwnerStartInviteReq`, `MpPlayGuestReplyInviteReq`, `ScenePlayOwnerCheckReq`,
`ScenePlayOwnerStartInviteReq`, `ScenePlayGuestReplyInviteReq`.

Sent: `PlayerMatchInfoNotify`, `PlayerMatchSuccNotify`, `PlayerMatchStopNotify`,
`PlayerGeneralMatchConfirmNotify`, `PlayerGeneralMatchDismissNotify`,
`PlayerGCGMatchConfirmNotify`, `PlayerGCGMatchDismissNotify`,
`PlayerMatchAgreedResultNotify`, the draft notifies, `MpPlayGuestReplyNotify`,
`MpPlayInviteResultNotify`, `ScenePlayInfoListNotify` (login burst). Not sent yet:
`MpPlayOwnerInviteNotify` and `ScenePlayOwnerInviteNotify` (wait on the invite countdown).
`ScenePlayGuestReplyNotify` and `ScenePlayInviteResultNotify` are sent once an invite opens.

Order on start: `PlayerStartMatchRsp` at once, then `PlayerMatchInfoNotify` once multi added the
unit (official `onPlayerStartMatchReq` answers before `startMatch`, `onAddMatchUnitRsp` only logs,
and `onMatchStartNotify` broadcasts the info). Not handled:
`ServerTryCancelGeneralMatchNotify` (server-to-server only).

## Data

| Table | Use | 7.2 status |
|---|---|---|
| `MatchExcelConfigData` | general match rows, `confirmTime`, `matchSubType` | player counts scrambled, named by value and loaded by 037 (`MatchSizes`); 018's entries table holds them to confirm on the 7.2 client |
| `GCGMatchExcelConfigData` | card game match rows | present, three rows, fields beyond `id` empty in the dump |
| `MatchPunishExcelConfigData` | `times`, `punishTime` | present; `MatchPunishRow` on `DungeonTables.match_punishes` (agent: no new area) |
| `MpPlayMatchExcelConfigData` | `minPlayers`, `maxPlayers`, `playType`, `isMatchNecessary` | present, all past activities; `isMatchNecessary` scrambled, read from `NOEINEGEMMC` (row 1 only, as 3.4; agent, client recovery in 018) |
| `DraftExcelConfigData` | `exec`, `execSubType`, `param`, `minPlayerCount`, `confirmCountDown`, `twiceConfirmCountDown`, `transferConfig`, `isNeedTwiceConfirm` | present; `DraftRow` on `DungeonTables.drafts`. Its booleans are scrambled (`KBNJFDEMDAD`, true on every row, is likely `enableMp`; `KHNPLODOPCK` matches AstaPS-Resource's `isNeedAllAgree` row for row; `MMAEHAEJPDE` is read as `isNeedTwiceConfirm`, agent); the single player path reads none of them; client recovery in 018 |
| `DungeonExcelConfigData` | multi-enter flag and player cap, through player-core | present |
| `OpenStateConfigData` | match open states | present |

## Tests

Unit tests:

- `match_state.rs`: `removed_maps_every_remove_reason_to_its_match_reason`,
  `a_target_fills_its_own_id_field_of_the_info_notify`,
  `a_stop_tells_the_world_and_sets_enter_after_apply`.
- `request.rs`: `a_dungeon_start_sends_every_world_member_host_first`,
  `a_guest_in_another_world_cannot_start_a_match`, `a_player_in_a_dungeon_cannot_start_a_match`,
  `a_closed_multiplayer_open_state_refuses_the_start`,
  `a_dungeon_without_multiplayer_or_above_the_level_is_refused`,
  `a_mechanicus_match_is_not_open`, `a_general_match_needs_its_row_and_a_single_player_world`,
  `a_general_match_of_an_activity_is_closed_before_the_ban_check`,
  `a_card_game_start_is_a_one_player_unit`,
  `a_dungeon_start_sets_enter_freely_and_a_card_game_start_leaves_the_setting`,
  `a_banned_player_is_told_the_ban_end`, `starting_twice_is_refused_as_already_in_match`,
  `a_multi_reply_moves_starting_to_queued_and_broadcasts_the_info`,
  `a_failed_start_stops_the_match_and_resets_the_setting`,
  `a_start_multi_accepts_after_the_match_stopped_removes_the_unit_again`,
  `cancelling_while_idle_answers_without_calling_multi`,
  `a_cancel_calls_multi_and_a_cancel_multi_did_not_know_stops_at_once`,
  `a_confirm_of_another_match_type_is_refused`, `a_confirm_is_relayed_and_kept_on_the_prompt`,
  `every_match_end_sets_enter_after_apply`.
- `events.rs`: `a_guest_offer_outside_queued_is_ignored`, `a_guest_offer_opens_the_confirm_prompt`,
  `requeued_returns_a_confirming_guest_to_queued`, `a_host_event_moves_queued_to_hosting`,
  `a_host_push_before_the_add_reply_hosts_and_takes_the_late_estimate`,
  `a_guest_offer_before_the_add_reply_opens_the_prompt_and_takes_the_late_estimate`,
  `a_dungeon_host_turns_its_world_multiplayer`,
  `each_agreed_guest_is_noted_on_its_way_without_a_pre_approval`,
  `a_guest_pushes_a_join_for_its_host`,
  `an_agreed_guest_and_a_formed_general_team_close_the_world_again`,
  `removed_stops_the_match_with_its_reason`,
  `a_card_game_team_confirm_lists_every_member_in_gcg_match_info`,
  `a_card_game_agree_sends_the_gcg_confirm_notify_once_per_member`,
  `a_card_game_dismiss_sends_the_gcg_dismiss_notify`, `a_general_refuser_is_stopped_without_a_ban`,
  `a_general_refusal_tells_the_team_who_said_no_before_the_dismiss`,
  `only_a_refusal_names_who_said_no`, `a_team_refusal_is_dismissed_as_a_player_cancel`,
  `a_formed_general_team_starts_its_play`,
  `a_formed_general_team_member_after_the_first_only_gets_the_result`,
  `a_sync_answered_no_such_unit_stops_the_match`.
- `join.rs`: `a_member_joining_the_host_world_is_reported_to_multi`,
  `a_member_joining_an_idle_host_is_not_reported`,
  `opening_the_candidate_team_while_hosting_interrupts_the_match`,
  `a_queued_unit_syncs_every_period_until_it_stops`,
  `a_lone_mp_play_host_waits_for_its_minimum_players`,
  `an_mp_play_host_with_company_starts_the_play`,
  `a_guest_joining_a_hosted_mp_play_starts_it_with_them`,
  `a_friend_joining_a_hosted_mp_play_without_a_match_starts_no_play`,
  `a_guest_joining_a_hosted_dungeon_starts_no_play`.
- `punish.rs`: `each_force_quit_lengthens_the_ban_by_the_next_row`,
  `a_ban_past_its_end_starts_the_next_from_now`, `force_quits_past_the_table_reuse_the_last_row`,
  `bans_clear_at_the_daily_reset`, `a_ban_still_running_at_the_reset_keeps_its_end`,
  `a_force_quit_bans_the_player_from_its_match_and_a_second_lengthens_it`.
- `invite.rs`: `all_guests_agreeing_completes_the_flow`,
  `one_refusal_fails_the_flow_once_every_guest_answered`,
  `a_reply_from_a_non_guest_or_a_second_reply_is_refused`,
  `a_guest_leaving_after_agreeing_turns_its_answer_into_a_refusal`,
  `the_deadline_times_the_flow_out`, `a_flow_with_no_guests_is_agreed_at_once`.
- `draft.rs`: `a_draft_below_min_players_is_refused`,
  `a_lone_owner_runs_the_draft_at_once_without_invites`, `a_lone_owner_in_a_dungeon_is_refused`,
  `an_activity_exec_is_refused_as_closed`, `a_guest_in_a_dungeon_is_named_in_the_refusal`,
  `a_second_draft_while_one_runs_is_refused`, `two_agreed_rounds_push_one_draft_exec`,
  `a_refused_invite_ends_the_draft_unagreed`,
  `a_reply_past_the_deadline_or_in_the_wrong_round_is_refused`,
  `the_invite_deadline_ends_the_draft_unagreed`, `a_guest_leaving_refuses_its_invite`,
  `an_island_party_autostart_gallery_is_refused_as_closed`,
  `a_draft_without_a_second_round_runs_once_the_invite_is_agreed`,
  `a_draft_exec_leaves_out_a_player_no_longer_in_the_world`, `only_the_gallery_execs_are_run_here`,
  `a_lone_owner_is_moved_to_the_draft_positions`,
  `an_autostart_gallery_is_refused_until_it_has_an_executor`,
  `an_agreed_invite_moves_everyone_before_the_second_round`.
- `mp_play.rs`: `the_owner_check_names_the_first_player_without_the_play_open`,
  `the_owner_check_names_the_owner_for_a_failed_match_check`,
  `the_owner_check_refuses_a_reward_still_owed_to_the_owner`,
  `a_skip_match_check_needs_a_lone_owner_and_a_play_that_may_skip_matching`,
  `a_lone_owner_start_starts_an_mp_play_match_without_a_start_answer`,
  `a_lone_owner_skip_start_jumps_into_the_play`,
  `a_start_with_guests_is_refused_until_the_invite_countdown_is_recovered`,
  `replies_start_the_play_once_everyone_agreed_and_settle_once_everyone_answered`,
  `a_guest_reply_tells_the_others_then_starts_the_match_and_settles_the_invite`,
  `a_reply_past_the_deadline_is_refused`, and the rest listed under FEA-215 in the catalogue.
- `persist.rs`: `punish_and_play_records_round_trip`.
- `play.rs`: `a_closed_play_keeps_its_record_marked_closed`,
  `the_login_list_holds_each_scene_play_not_closed`,
  `a_player_without_scene_plays_still_gets_an_empty_list`.
- `lib.rs`: `the_scene_play_burst_rank_matches_the_game_table`.
- `proto.rs`: `schema_matches_the_lock_file`.
- `tests/pack.rs` (with `OPEN_SHEN_TEST_PACK`):
  `the_7_2_punish_table_bans_a_first_force_quit_for_a_minute`,
  `the_7_2_drafts_run_eleven_galleries_and_the_rest_are_activities`.

In-game checks live in `docs/CATALOGUE.md` (10.17 and 12.9) under the feature each proves:

- Co-op matching: FEA-207, FEA-210, FEA-209, FEA-211, FEA-208.
- Card game matching: FEA-212, GCG-46 (the punishment).
- Drafts: FEA-219 (co-op), FEA-218 (alone).

## References

- hk4e-sources: `gameserver/src/player/match/player_match_comp.cpp` (`checkMatchAvailability`,
  `startMatch` (the co-op setting, skipped for a card game), `clearMatchInfo`, `onLogout`,
  `onPlayerStartMatchReq`, `checkGeneralMatch`, `onAddMatchUnitRsp`, `onGuestUnitMatchSuccNotify`,
  `onGuestUnitAgreedResultNotify`, `onHostUnitMatchSucc`, `matchPunish`, `refreshMatchPunish`),
  `gameserver/src/handler/match_handler.cpp` (`onPlayerGetForceQuitBanInfoReq`),
  `gameserver/src/handler/dungeon_handler.cpp`
  (`onDungeonCandidateTeamInviteReq`: the sender's match is removed with `INTERRUPTED`),
  `multiserver/src/service/match/gcg_match_team.cpp` (`notifyMatchSuccToAll`, `onTeamDismiss`), `gameserver/src/player/draft/player_draft_comp.cpp`
  (`startDraftProgress`, `checkSinglePlayerDraftStart`, `onGuestReplyDraftInvite`,
  `startTwiceConfirmProgress`, `checkDraftExec`),
  `gameserver/src/player/mp_play/player_mp_play_comp.cpp`,
  `gameserver/src/player/scene_play/player_scene_play_comp.cpp`, `hk4e_proto` `bin.server`
  `PlayerMatchCompBin`, `MpPlayBin`, `ScenePlayBin`, `multiserver` match service.
- Grasscutter: no matching; `src/main/java/emu/grasscutter/game/world/World.java` (co-op world
  membership) for the join side.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_match.proto`, `cmd_draft.proto`, `cmd_mp.proto`
  (mp play), `cmd_scene_play.proto`, `retcode.proto`.
- animegamedata2: `ExcelBinOutput/MatchExcelConfigData.json`, `MatchPunish`, `MpPlayMatch`,
  `Draft`.

## Tasks

- [x] Create the crate and its `INDEX.md` entry; add match, punish, mp play and draft rows to
  `open-shen-resources` with row tests.
- [x] `match_state.rs`: transition tests with `todo!()`, then the transitions.
- [x] `punish.rs`: tests, then the component and checks.
- [x] `request.rs` and `events.rs`: tests over a world with `MatchFacts` set by hand, then the
  handlers and re-entry calls; report the needed `MatchFacts` writer and the intent executors to
  the lead for 032 and 036.
- [x] `join.rs`: tests, then the host and guest roles, membership reports and the sync timer.
- [x] Report to the lead: the `on_team_started` route of 050's `CandidateTeamStarted` for 032;
  `SetWorldMpMode` for 033; for 074, that 071 sends the card game match notifies and the duel
  arrives through 037.
- [x] `invite.rs`, `draft.rs`, `play.rs`: tests, then the draft start handler, the draft guest
  reply logic and the play records.
- [x] Register the draft guest replies, and build the mp play owner check, invite and guest
  reply handlers. Built: `mp_play.rs` with official `checkMatchAvailability` and
  `checkSkipMatchAvailability`; a start with guests answers `FAIL` until the invite countdown is
  recovered (079#mp-play-and-scene-play-invite-countdown).
- [x] The scene play owner check, invite and guest reply handlers (FEA-330). Built:
  `scene_play.rs`; a skip's direct battle waits on 051's scene play battles (WLD-352) and a start
  with guests answers `FAIL` until the invite countdown is recovered
  (079#mp-play-and-scene-play-invite-countdown).
- [x] `persist.rs`; record in-game items; full gate.
- [x] Login notifies: `ScenePlayInfoListNotify` needs a burst rank in the game's table. Built:
  `RANK_SCENE_PLAY` (4200) in the game's `login/burst.rs`, `play::notify_scene_plays`.
- [x] Report to 033 and 037: official answers a matched guest's `REASON_SUCC` from the host after
  its checks (`REASON_TARGET_SCENE_CANNOT_ENTER` when `pre_approve` refuses), and a guest's join
  can reach the host before its `PreApproveGuests` runs. Built in 033's `matchjoin.rs`: the host
  answers over `mp.match_join` and a dungeon guest needs no `PreApproveGuests`.
- [x] Draft: move the players to the draft positions at the invite all-agree, before the second
  round, as official `onGuestReplyDraftInvite`'s `transferPlayerToDraftPos`. Built:
  `MoveToDraftPositions` in `draft.rs`, the game's `seam/draft.rs`; in-game, only the lone owner
  path can run while the guest replies wait on the protocol.
- [x] Add the retcodes used here to 003's `retcodes!` list (report to 003's owner).
- [x] Game glue: register the plugin, the `MatchFacts` writer, the match intent executors over
  `ServerCalls`, the `match.result` subscription and the member and candidate team routes.
- [x] Executors for `StartMatchedPlay` and `RunDraftExec`'s `AutostartGallery`, with 051 and 062
  in the game. Built: the `StartMatchedPlay` executor, log-only as official for plays not open.
  Not built: `AutostartGallery` (server data, no row reaches it). The card game start through
  074's `check_can_match` and deck is built.
- [x] `CardGameCheck` and `MatchRefusal`: a card game refusal answers `PlayerStartMatchRsp` with
  its retcode and `punish_end_time`, as official; tests first.
- [x] Integration O review fixes: `RunDraftExec`'s `Gallery` exec starts the gallery, the draft
  move sets the location before the jump, the login scene play list follows the saved phase, and
  the burst rank test compares the crate's constant with the game table.
- [x] Integration P review fixes: an autostart gallery draft is refused at the start with `FAIL`
  until its executor is built, instead of a `SUCC` that runs nothing; tests first.
- [x] Integration Q review fixes: an mp play host starts its play only at the row's `minPlayers`
  and again per joining guest (official `onMatchIdentityNotify`); tests first.

## Open questions

1. `PlayPhase` should carry official's real `ScenePlayPhase` values, not its declaration order.
   The official 3.4 reference decompile names the members (`None`, `Activated`, `Open`,
   `Closed`) but holds no enum body; only `None` = 0 shows, from `BaseScenePlay::activate`
   refusing any nonzero phase. The value never leaves the server (`ScenePlayInfo` carries only
   `is_open`), so neither the 7.2 client nor any packet holds it. Codes stay 0 to 3 until
   a source with the enum body turns up; a change then needs a re-map of saved `phase` values.
2. Load mp play 1's head group 305001001 though official 3.4 never does ("Mp play battle", the
   head group)? Its Lua expects its crucible gadget standing before the prepare (the prepare
   turns its interact off, an interrupt back on), so the Crucible plays only with it loaded.
   One way: register the entry's born, reborn and reward groups with its `groupList` at an open
   and a login, unregister them at a close, behind a switch off by default. Built on this
   assumed answer (`[game.groups] mp_play_head_groups`, 12-03); FEA-386's and FEA-387's battle
   checks keep the human decision blocker.

## Progress

- [11-20-2026] (19:20:16) On `feat/multi-coop-listing-match-tables`: the `MatchExcelConfigData`
  Data row points at 037's loaded counts and 018's entry, no longer blocked.
- [11-21-2026] (03:50:51) On `feat/feature-match`: the crate, the match punish and draft rows, the
  match state, requests and multi's events, the host and guest roles with the sync timer, bans,
  drafts and the play records with their save part, all test-first; 033's match join executors in
  the game. Official 3.4 replaced plan guesses where they differed, each noted in the text above:
  the start checks and retcodes, cancel and confirm answered at once, the sync stop reason, the
  ban end and daily recover, invites settling once all answered, activity drafts refused at the
  start. `Confirming` also keeps the agrees already relayed and the estimate. The 7.2 client has
  no id for `PlayerStartMatchReq`, `PlayerConfirmMatchReq` or `PlayerGetForceQuitBanInfoReq`, so
  their handlers wait on the protocol too.
- [11-21-2026] (04:27:22) On `feat/feature-match`, the review fixes, each against official 3.4:
  `PlayerStartMatchRsp` answered before multi is called and a failed add stopping the match (a
  late add for a stopped match removes the unit); the co-op setting closed again after a matched
  join or team; only a formed team's first member starting its play; no ban on a confirm refusal
  (`punish` stays as 051's force quit hook) and the ban info answered empty while hide and seek is
  stub-only; general matches of an activity sub type refused as closed; island party drafts
  refused, the second draft round only for rows with the `MMAEHAEJPDE` flag (agent), the lone
  owner's draft run at once; a leaving guest's answer turned into a refusal; the matched guest
  answered by 033's join executor. The resources, game `Cargo.toml`, `coop/mod.rs` and fixture
  changes outside the brief's scope are signed off by the lead. Follow-up for 033 and 037: the
  host-side `REASON_TARGET_SCENE_CANNOT_ENTER` answer and `PreApproveGuests` reaching the host
  before the guest's join.
- [11-21-2026] (05:10:26) Review round 2 on `feat/feature-match`: a formed team's agreed result
  names the host in `target_uid`; the draft transfer timing against official is an open task.
- [11-22-2026] (06:07:08) For 051's hide and seek kind (`feat/script-hide-and-seek-bindings`): plays start
  only from 034's `hideandseek start` (official GM), which records no match id, so
  `PlayerGetForceQuitBanInfoReq` stays answered empty and no draft or match starts one.
- [11-22-2026] (16:01:37) On `feat/game-match-button`: designed the game glue (above) against
  official 3.4: the dungeon match ends with the guest in the host's world, and the players enter
  through the candidate team, so the server moves no one into the dungeon.
- [11-22-2026] (16:42:03) On `fix/proto-v72-match-requests` (009): the 7.2 client sends
  `PlayerStartMatchReq` on 20106 and `PlayerConfirmMatchReq` on 8928, both mapped with their
  fields. `PlayerGetForceQuitBanInfoReq` stays unrecovered (two candidate classes, 009 Progress).
  The in-game checks above now wait only on the game executing the match intents.
- [11-22-2026] (17:08:17) On `feat/game-match-button`: the game glue, test-first: the plugin in
  `stock_plugins`, `MatchFacts` from the seam's fact refresh, the five match intents over
  `ServerCalls` on the region partition, `match.result` into `on_match_event` and the member and
  candidate team routes. A card game start was refused until 074 was in the game (built on
  `feat/feature-gcg-tavern-matching`; its refusal reaches the start answer since
  `feat/m8-small-leftovers`). The match in-game checks are no longer blocked.
- [11-22-2026] (17:47:03) Review fixes on `fix/game-match-review`, against official 3.4:
  `wants_host` as `startMatch`'s host identity, blacklists refilled on each unit sync, the
  `match.result` pushes run in order by one forwarding task, a `Host` or `GuestOffered` push that
  beats the add reply accepted from `Starting` (the late reply only sets the estimate), and the
  plugin behind a `feature-match` Cargo feature.
- [11-22-2026] (19:27:38) From 057 (`feat/player-core-can-multi-enter`): `can_multi_enter` is built
  as official `isCanMulEnter`, returning `bool`; official `onPlayerStartMatchReq` answers `FAIL`
  when it is false, so the dependency line above reads `-> bool`.
- [11-22-2026] (23:57:39) On `fix/game-coop-matched-join-answer`: the report to 033 and 037 is
  built in 033's `matchjoin.rs`. The host answers a matched guest after its own checks over
  `mp.match_join`, and `GuestAgreed` on a dungeon or mp play host only notes the guest
  (`each_agreed_guest_is_noted_on_its_way_without_a_pre_approval`, seen failing first).
- [11-23-2026] (05:42:19) M7 exit run: official 3.4 `onHostUnitMatchSucc` does jump a dungeon
  match host in place when its world turns multiplayer, as built, and nothing times that jump out
  or cancels it. The refused start it caused is fixed on the dungeon side (050, 041): a dungeon
  entry replaces a jump the client has not answered. No change here.
- [11-23-2026] (08:59:01) On `feat/game-match-m6-m7-closure-gaps`: `ScenePlayInfoListNotify`
  in the login burst at rank 4200 (official `PlayerScenePlayComp`), sent even empty, each record
  not closed listed open. Tests seen failing first; the gate passed (fmt, workspace clippy, the
  touched crates' tests). In-game check recorded, not run.
- [11-23-2026] (08:59:30) On `feat/game-match-m6-m7-closure-gaps`: the draft moves
  (`MoveToDraftPositions`, executed by the game's `seam/draft.rs`) at the invite all-agree and at
  a lone owner's start, as official `transferPlayerToDraftPos`; `RunDraftExec` no longer carries
  the positions. Tests seen failing first; the gate passed (fmt, workspace clippy, the touched
  crates' tests). In-game checks recorded, not run; the invite path waits on the guest replies.
- [11-23-2026] (10:07:25) Integration O review fixes on `fix/game-integration-o-review`: the game
  seam executes `RunDraftExec` for a `Gallery` exec (official `onDraftProgressFinish`'s
  `initGallery` and `startGallery` on the host's scene), and the draft move places each player of
  the host's scene at its draft point before the jump, as official `setPlayerLocation`. The login
  `ScenePlayInfoListNotify` lists activated and open records by phase, `is_open` for open only, as
  official `notifyAllData` and `fillScenePlayInfo` (no drop limit field: official's fill has none).
  The burst rank test builds its line from the crate's constant. The draft move order stays host
  first: official iterates an unordered map. New test:
  `the_login_list_holds_the_activated_and_open_scene_plays_open_only_when_open`. Each seen failing
  against the old behaviour first; gate: fmt, workspace clippy with `-D warnings` and workspace
  tests pass. In-game checks recorded, not run.
- [11-23-2026] (11:44:36) Integration P review fixes on `fix/feature-shop-integration-p-review`: an
  autostart gallery draft answered `SUCC` and ran nothing; it is refused with `FAIL` at the start
  until its executor is built (official runs it, so it has no refusal code of its own). No 7.2 row
  is a non-island-party autostart gallery, so there is no in-game check. `PlayPhase` is listed in
  the crate index and the burst rank test lost a blank line. The new test,
  `an_autostart_gallery_is_refused_until_it_has_an_executor`, was seen failing first. Gate: fmt,
  workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (12:03:30) On `fix/world-dungeon-tester5-findings` (tester 5: after a co-op run
  two further matches for one dungeon never paired, the guest hosting too): a lone dungeon host
  turned its world multiplayer at once, and a multiplayer world always hosts its next match
  (`wants_host`, official `startMatch`), so the guest whose lone match was cancelled became a
  second host. `join::on_host` now follows official `onMatchIdentityNotify`: the world turns
  multiplayer only with two players in it. Tests `a_lone_dungeon_host_keeps_its_world_single`
  and `a_dungeon_host_with_company_turns_its_world_multiplayer`. The mp play arm still starts
  at once; official gates it on the row's `minPlayers`, which `MpPlayMatchRow` does not load.
  In-game check added on `join.rs`, the matched entry check on `events.rs` unticked, not run.
- [11-23-2026] (13:56:49) Review fixes on `fix/game-integration-q-review`: `MpPlayMatchRow` loads
  `minPlayers`, and a host's mp play starts only once that many players are in (official
  `onMatchIdentityNotify`), retried as each guest joins. Tests seen failing on a stub first. The
  in-game check on `join.rs` is recorded, not run.
  Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (12:53:28) Looked for official's real `ScenePlayPhase` values to replace the
  declaration-order codes in `play.rs`: the official 3.4 reference has the member names only
  (`None` = 0 from `activate`'s nonzero check), and the value is server-only and never sent, so
  there is nothing to record or read from the 7.2 client. Nothing changed in code; open question
  1 records it.
- [11-23-2026] (14:15:39) On `fix/proto-v72-client-recovered-ids-7` (client recovery batch 7,
  009): base gives the guest replies commands 1783 and 1784, and the 7.2 client sends them as 2104
  (`draft_id` 1, `is_agree` 2) and 23440 (`is_agree` 12, `draft_id` 15), both from the invite
  popup. Both are registered and answered through `guest_reply` (wiring, no new unit test). Still
  open: the result notifies' `is_all_agree` is unmapped, so a 7.2 client reads every result as a
  refusal; the dump names it at 9 (`DraftInviteResultNotify`) and 3
  (`DraftTwiceConfirmResultNotify`), but the client reader was not checked. In-game checks on
  `draft.rs`, not run.
- [11-23-2026] (16:12:55) Integration R review fixes on `fix/game-integration-r-review`: an mp play host
  repeats `StartMatchedPlay` only for a joiner it was hosting as a matched guest, not for a friend
  joining through a co-op apply; nothing executes `StartMatchedPlay` yet, so no mp play starts
  in-game (no executor added here). Tests written before the code; failed first and passed the gate.
- [11-23-2026] (23:45:00) On `feat/m8-small-leftovers` (from 074's stage 2 report): a card game
  start's refusal answered `PlayerStartMatchRsp` SUCC first and then stopped the match, without
  `punish_end_time`. `check_start` now runs 074's `check_can_match` through the game's
  `CardGameCheck` hook before the answer, as official `onPlayerStartMatchReq` does, and returns a
  `MatchRefusal` whose `punish_end` fills `punish_end_time` (the general ban's end too, replacing
  the separate lookup). Tests `a_card_game_refusal_answers_the_start_with_its_retcode_and_punish_end`
  and `a_card_game_start_the_check_passes_is_answered_and_sent_to_multi`, seen failing on a
  `todo!()` first. The card game in-game check is no longer blocked; a refusal check is added, not
  run.
- [11-25-2026] (04:45:39) On `fix/player-core-daily-roll-future-stamp`: a force quit `last_refresh`
  on a later day (034's admin clock went back) counts as one reset through 054's `boundaries_since`.
  Test seen failing first. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-25-2026] (22:56:56) On `feat/feature-match-matched-play-executors`: `seam/matched_play.rs`
  executes `StartMatchedPlay` and only logs, as official `onHostUnitMatchSucc` (mp play and
  scene play `onMatchSucc`) and `onGeneralMatchSucc` do for a play that is not open; the
  plan's `PlayerMatchStopNotify { MATCH_REASON_FAILED }` was a guess official does not send.
  `AutostartGallery` is not built: its gallery transfer columns are server-only
  (079#gallery-transfer-points-and-timeout) and every 3.4 and 7.2 autostart draft is an island
  party one. Log-only, so no unit test; the autostart in-game check under FEA-220 is blocked on
  a 7.2 row. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-25-2026] (23:16:45) on `fix/player-core-daily-reset-later-clock`: the later clock rule replaces the 04:45:39
  stale rule (054, q151, never grant twice): `punish::refresh` counts with 054's
  `boundaries_crossed`, so a force quit `last_refresh` on a later day forgives nothing until a
  reset passes it. Test `a_refresh_at_a_later_clock_holds_until_a_reset_passes_it` replaces the
  stale one, seen failing first.
- [11-26-2026] (18:55:13) Fix on `fix/game-general-match-confirm-notify` (PRO-261): official 3.4
  sends `PlayerGeneralMatchConfirmNotify` only in a general match's team confirm, so the domain
  match run never could; a team refusal now first tells every member who said no
  (`is_agree: false`), and its dismiss notify reads `PLAYER_CANCEL`, as official
  `confirmGuestUnit`. The card game confirm does the same.
- [11-26-2026] (20:04:19) Fix on `fix/feature-match-cancel-during-confirm` (FEA-212, FEA-213):
  a member cancelled, interrupted, logged out or transferred mid-confirm dismisses the team with
  `PLAYER_CANCEL`, as official `removeMatchUnit`, where the removal's own reason was sent; the
  removed member hears no dismiss, only its stop. Multi no longer times out or drops a confirming
  team's members for sync loss (037). Tests seen failing first.
- [11-26-2026] (23:34:33) On `feat/feature-match-mp-play-owner-invite` (FEA-215), against official
  3.4: `MpPlayOwnerCheckReq`, `MpPlayOwnerStartInviteReq` and `MpPlayGuestReplyInviteReq` are
  answered in `mp_play.rs` (design above), `check_availability` pulled out of `check_start` and
  shared. The invite countdown (`getInviteValidTimeSec`) is server-only, not client recovery as
  this plan read it (079 entry added), so a start with guests answers `FAIL`; the guest reply
  and its notifies are built against the invite it will open. `MpPlayInviteResultNotify.all_agree`
  is mapped at 2 (009) and `isMatchNecessary` read from `NOEINEGEMMC`. Tests seen failing on
  `todo!()` first. In-game checks recorded, not run: they wait on a 7.2 mp play that opens.
- [11-27-2026] (00:00:22) In-game fail L19-7 (MP-37): the second host for one domain was multi's
  official world level rule, not the game's start or sync (037, 11-27 entry); the game sends each
  player's own world level, as official.
- [11-27-2026] (02:55:37) Client recovery on `fix/proto-v72-undecided-cmd-ids` (009):
  `PlayerGetForceQuitBanInfoReq` is still unmapped. The senders of 375, 26756 and 7857 do not fit
  its reply's handler, and the class Starlight-Protocol's 7.0 tree gives the name is the
  `ChangeWorldToSingleModeReq` lineage. FEA-331 stays blocked.
- [11-28-2026] (09:12:59) Coverage sweep of the 10 open items against main
  (`docs/plan-sweep-031-025-038-067-060-071-037`). No GAP, so no code changed.
  - BLOCKED, kept open: the scene play owner check, invite and guest reply handlers (client
    recovery of the scene play invite and owner messages, WLD-352, and 079 "Mp play and scene
    play invite countdown"; FEA-330).
  - STALE, the 9 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-207 to FEA-219 and GCG-46, where their state lives (the domain matching ones
    are ticked there, the card game and draft ones open; the draft items' stub-only notes are
    superseded by FEA-218 and FEA-219; none was run in this task). The list now names the
    catalogue features.
- [11-29-2026] (01:36:00) FEA-331 on `docs/proto-v72-recovery-batch-11-29`: official 3.4
  `onPlayerGetForceQuitBanInfoReq` (hk4e-sources `match_handler.cpp`) reads the match of the
  scene owner's current hide and seek multistage play, so the request belongs to that play's leave
  flow, not to the co-op menu or the matching page the earlier sweeps searched. 7.2 schedules no
  hide and seek, so no 7.2 session reaches the sender. Static search not finished: the 7.2
  multistage play module's senders were not swept for an unmapped empty request. Live trace
  wanted once a matched multistage play opens: hook the client's network send (0x15121ADF0) and
  press the play's leave button; the unmapped empty request sent just before `BackMyWorldReq`
  (28289) or the 26490 reply is this one.
- [11-29-2026] (21:55:00) L33-1 on `fix/multi-gcg-match-accept`: a formed card game team sent
  each member `PlayerMatchAgreedResultNotify` naming the first member, and the 7.2 client answers
  that notify with `JoinPlayerSceneReq`, which moved both players out of the duel scene. Official
  3.4 sends a card game team none: `GCGMatchTeam::notifyMatchFinish` only tells the games to
  enter the duel, and the pool then removes both units with the team's status reason
  (`getMatchReasonByStatus`, `MATCH_PLAYER_CONFIRM` for a finished team), which
  `clearMatchInfo` sends as `PlayerMatchStopNotify` and follows with the co-op setting reset. The
  card game row of the table above now does the same; the general row is unchanged. Test
  `a_formed_card_game_team_stops_the_match_without_an_agreed_result`, seen failing first.
  In-game: GCG-45, not run.
- [11-29-2026] (22:25:21) rv854 fixes on `fix/multi-gcg-match-accept`: the formed card game test
  now also asserts the co-op setting reset ("enter after apply"), which a formed card game team
  used to skip; seen failing against a stop without the reset. FEA-208 reworded to say a formed
  card game team resets the setting too and only a card game start leaves it; its in-game check
  is unchanged. `formed`'s doc comment names both branches.
- [11-30-2026] (05:52:33) FEA-330 on `feat/activity-requests-misc`, against official 3.4
  `ScenePlayHandler` and `PlayerScenePlayComp`: the scene play owner check, start and guest reply
  in `scene_play.rs`, as "Mp play and scene play" now describes. Where official differs from the
  mp play's: a skip refusal names nobody, the result notify goes out before the start, the start
  drops the invite, and a lone owner's match refusal is only logged. Tests seen failing on stubs
  first. In-game checks recorded under FEA-330, not run.
- [11-30-2026] (05:56:47) FEA-331 on `feat/activity-requests-misc`, against official 3.4
  `onPlayerGetForceQuitBanInfoReq`: the ban info answers the running hide and seek play's match
  and the next ban's length, as "Punishment" now says; the match id comes through
  `HideAndSeekMatch`, set by the game to the world owner's running play (051's new
  `HideAndSeekPlay::match_id`, 0 for every start built here). Tests seen failing on a stub first.
  The request still has no 7.2 command id, so the in-game check is blocked on client recovery.
- [11-30-2026] (06:27:28) FEA-330 review fix on `feat/activity-requests-misc`: `check_invite`'s
  no-world test reads an empty member list instead of a missing host, so a home runs the checks
  and the match check refuses it (`MATCH_INCORRECT_SCENE`), as official `getCurWorld` finds a
  home. Test seen failing first. No in-game check: no 7.2 scene play opens in a home.
- [11-30-2026] WLD-352 on `feat/world-play-scene-play-battles`: the scene play invite now ends in
  051's battles, official 3.4 `PlayerScenePlayComp`: a skipped match pushes `EnableDirectBattle`,
  the matched play's `StartMatchedPlay` gives an open scene play its Match battle
  (`onMatchSucc`), and `check_invite` refuses a play whose battle the owner already runs, from
  the new `MatchFacts::scene_play_battles`. `notify_scene_plays` is public for the seam's GM
  opener. Tests `the_owner_check_refuses_a_play_whose_battle_the_owner_already_runs` and
  `a_lone_owner_start_starts_an_mp_play_match_and_a_skip_a_direct_battle`, seen failing first;
  in-game checks under WLD-352, not run.
- [11-30-2026] WLD-352 review fix on `feat/world-play-scene-play-battles`: an mp play's skip
  pushes `JumpMpPlay` (official `jumpMpPlay`), which the seam only logs, instead of
  `StartMatchedPlay`, so it never gives an open scene play of the same id a Match battle; the
  seam's `onMatchSucc` needs the host in its own world. Tests
  `a_lone_owner_skip_start_jumps_into_the_play` and
  `an_agreed_skip_invite_jumps_into_the_play_with_the_world` updated.
- [12-01-2026] The mp play tables this plan's feature-match never read: `MpPlayAbilityGroup` and
  `MpPlayWatcher` are read at a scene play battle's joins in world-play and the game seam, not
  here (051 "Scene play battle joins", WLD-413); `MpPlayStatistic` is not loaded, as official 3.4
  reads none of what it computes.
- [12-02-2026] FEA-380 on `feat/feature-match-mp-play-open`, against official 3.4
  `PlayerMpPlayComp::openMpPlay` and `closeMpPlay`, `BaseMpPlay::open`, `close` and `onLogin`,
  `BaseActivity::execAction` and GM `MPPLAY`: mp play records now open and close as "Mp play and
  scene play" describes, from a cond's `OPEN_MP_PLAY` and `CLOSE_MP_PLAY` (feature-activity's
  `ToggleMpPlay`) and the GM `mpplay open|close <play_id>`, with the entry's groups, the login
  reload and world-gadget's `MpPlayRead` in the seam. Tests seen failing on `todo!()` stubs
  first. The play itself, the GM's `CLEAR` and `MATCH` and the scene play execs Aster and
  Dragonspine use are not built. In-game checks recorded under FEA-380, FEA-215 and PRO-81, not
  run.
- [12-02-2026] (04:12:11) On `feat/feature-match-general-match-start` (FEA-382, FEA-383), against
  official 3.4: general match activity checks through the game's `ActivityMatchCheck`
  (`checkGeneralMatch`; hide and seek built, island party not, no island party activity kind),
  `MP_MATCH_LIMIT` last, the unit's params to multi, multi's shared param drawn at the team
  confirm (`addMatchUnit`, `onMatchSucc`), the hider counts on each `MatchPlayer`, and the matched
  hide and seek start (`onGeneralMatchSucc`, `startHideAndSeekByMatch`) keeping the match id on
  the play, so FEA-331 answers it; GM twin `hideandseek match`. Limit lists and the play open and
  map unlock execs are server-only (079). Ranked match 2050 is not a general match (its levels
  enter dungeons), so nothing is built for it. Tests seen failing first. In-game checks recorded,
  not run.
- [12-02-2026] (05:00:00) Review fixes on `feat/feature-match-general-match-start` (FEA-382,
  FEA-383): multi's general pool forms several teams per pass, a unit joining the first it fits
  or starting its own (official `processSingleMatchUnit`); the info notify lists the unit's params
  kept on the match state; an unknown cond type is unmet and a map unlock reads the current scene
  at the match start, the map's at the matched start (`isMeetMatchCond`,
  `getMapMatchLimitIndexVec`); the matched start's match id rides on `HideAndSeekStart`; unused
  retcode 9160 dropped. Tests seen failing first.
- [12-02-2026] (01:02:55) FEA-384 on `feat/feature-activity-scene-mp-play-execs`, against official
  3.4 `BaseActivity::execAction`, `WaterSpiritActivity::execAction` and `onClear`,
  `PlayerScenePlayComp::createAndInitScenePlay`, `activateScenePlay`, `openScenePlay` and
  `closeScenePlay` and `BaseScenePlay`: the three scene mp play execs run as "Mp play and scene
  play" describes, through feature-activity's `ToggleScenePlay` and the seam's `activate`, `open`
  and `close`, which the GM `sceneplay open|close` now reuses (official GM `CREATE`, `ACTIVATE`
  and `OPEN`; each step resends the list as official `notifyAllData`). Endora's 5020 keeps its
  scene play in `WaterSpiritDetailBin` field 2. Agent pick, as its region search: the held play
  moves when the open is asked, a refused open included. Tests seen failing on `todo!()` stubs
  first. Not built: the `SCENE_MP_PLAY_ACTIVATED` cond (Dragonspine's and 5020's opens wait on
  it) and the 7.2 day execs. In-game checks recorded under FEA-384, not run.
- [12-02-2026] (02:23:01) Review fixes on `feat/feature-activity-scene-mp-play-execs` (FEA-384):
  an open before the main world scene exists keeps its `EVENT_SCENE_MP_PLAY_OPEN` on the player
  and raises it on the owner's next `SceneInitFinished` in scene 3, and the GM `sceneplay open`
  says when it waits; the water spirit takes the new scene play only on the seam's
  `ScenePlayOpened`, so a refused open keeps the held one, as official (the earlier agent pick is
  dropped for scene plays; its region search keeps it). Tests seen failing on `todo!()` stubs
  first.
- [12-02-2026] (09:02:30) `SCENE_MP_PLAY_ACTIVATED` on `feat/feature-activity-scene-mp-play-cond`
  (FEA-384): feature-activity's cond reads the scene play records through the seam's
  `ScenePlayReads` (phase `Activated` only, official `checkCondIsMeet`), so Dragonspine's and
  5020's opens run; 062 "Scene mp play activated cond" holds the expire path. Tests seen failing
  on `todo!()` stubs first. In-game checks under FEA-384, not run.
- [12-02-2026] (08:53:41) On `feat/feature-match-mp-play-battle`: the mp play battle as
  official 3.4 `BaseMpPlay` and `PlayerMpPlayComp` ("Mp play battle" above, FEA-386 and
  FEA-387): the jump, count, prepare, battle, interrupt, pull back and revert on `PlayRecord`,
  the settle and reward take with the owed world levels saved, the GM `mpplay clear` and
  `match`, executed by the game's `seam/mp_play_battle.rs` with world-gadget's crucible hooks.
  No force quit hook: official `BaseMpPlay` never calls `matchPunish` (FEA-216 and FEA-328 now
  wait on hide and seek's). Tests seen failing on `todo!()` stubs first.
- [12-02-2026] FEA-388, FEA-389 and FEA-390 on `feat/feature-match-force-quit-callers`, against
  official 3.4 `PlayerMatchComp::matchPunish` and its callers `HideAndSeekMultistagePlay::`
  `tryPunishQuitPlayer`, `BounceConjuringGallery::onPlayerLeaveScene` and
  `CharAmusementMultistagePlay::doMatchPunish`: FEA-216's hook runs as "Punishment" now says,
  through `force_quit`. Not built: the island party galleries' and transfer awaiter's calls, the
  transfer guard's, and hide and seek's settle ban (no save field for its running away time).
  FEA-216's and FEA-328's checks now run on hide and seek's force quit. Tests seen failing on
  `todo!()` stubs first. In-game checks recorded under FEA-216, FEA-328, FEA-388 to FEA-390, not
  run.
- [12-02-2026] Force quit review fixes on the same branch, against official 3.4
  `PlayerSceneComp::onLogout`, `PlayerWorld::kickAllPlayerOnOwnerLeave` and
  `PlayerSceneComp::getLeaveWorldReason`: a host's dissolve bans the host's bounce conjuring run
  first and no guest it sends home, a shutdown or lost-save host leave bans no guest, a dissolve's
  guest counts as a logout for hide and seek, and only `TEAM_BACK` maps to `BACK_MY_WORLD`.
  Tests seen failing first. In-game checks added under FEA-388 and FEA-389, not run.
- [12-02-2026] On `feat/feature-match-mp-play-head-group`, against official 3.4
  `BaseMpPlay::open`, `onLogin`, `loadDynamicGroup`, `notifyGroupEvent`,
  `SceneBlockGroupComp::findGroup` and `isGroupValid`: the mp play's group events reach a notify
  group not loaded yet through `find_or_load_group`, as official `Scene::findGroup`. Official
  never registers the head group 305001001 ("Mp play battle", the head group), so the pack's copy
  stays unloaded and the Crucible's gadget waits on open question 2 (FEA-386, FEA-387). Test seen
  failing first.
- [12-02-2026] FEA-388 to FEA-390, FEA-393 and FEA-394 on `feat/feature-match-matched-starts`,
  against official 3.4 `PlayerMatchComp::checkGeneralMatch` and `onGeneralMatchSucc`,
  `PlayerSceneComp::joinPlayerScene`, `BounceConjuringActivity::isChapterOpen`,
  `CharAmusementActivity::isOpenByStageId` and `HideAndSeekMultistagePlay::onPlayerDisconnect`,
  `updatePlayerDisappear` and `doPlayerDisappearPunish`: the bounce conjuring and char amusement
  general match checks, the matched char amusement entry and its teammates' join, and the hide
  and seek settle ban, as the text above now says. Official `onGeneralMatchSucc` has no bounce
  conjuring case: its success starts nothing, and the run's gallery takes the match row as before,
  so FEA-389 bans once the start passes. The settle ban's columns are server-only; the official
  3.4 rows stand in ([079](079_SERVER_DATA.md#hide-and-seek-disappear-punish)). Tests seen
  failing on `todo!()` stubs first. In-game checks recorded under FEA-388, FEA-393 and FEA-394,
  FEA-389's and FEA-390's unblocked; none run.
- [12-02-2026] Review fixes on `feat/feature-match-matched-starts`: official `onGeneralMatchSucc`'s
  `checkMpModeAvailability` before every general match start (hide and seek and char amusement
  alike), tests for the bounce conjuring and char amusement match check branches and the matched
  char amusement entry, and the notes on the context order, the leave skip and the settle's wall
  clock above. The mp check's test seen failing first.
- [12-02-2026] On `feat/feature-match-battle-settle`, against official 3.4
  `GadgetPlayBase::stop`, `GadgetCruciblePlay::getBattleScore`, `calculateBattleInfo`,
  `fillPlayerInfo`, `onBattleStart`, `onBattleStop`, `onPlayerJoin`, `onPlayerExit`,
  `BaseMpPlay::onBattleStop` and the five Crucible watchers: the battle scores, titles, settle
  event and battle watchers, as "Mp play battle" now says (FEA-386). FEA-216's last two callers
  stay unbuilt: the island party galleries ban only a match-started gallery, which only their
  unbuilt transfer awaiter starts, and the transfer guard starts in no play here ("Punishment").
  Tests seen failing on `todo!()` stubs first. In-game check recorded under FEA-386, not run.
- [12-02-2026] On `feat/feature-activity-crucible`, against official 3.4
  `GadgetCruciblePlay::onWorldPlayerChangeEvent`, `onWorldMpModeChangeEvent`, `onPlayerJoin`,
  `onPlayerExit`, `BaseMpPlay::onBattleStop`, `findTargetPos` and `CrucibleActivity`: the halfway
  joins and leaves, the stop out of multiplayer and the Crucible activity's best battle, as "Mp
  play battle" now says (FEA-386). Not built: the activity's settle group unload, its name
  refresh and the online id. The head group stays unregistered (open question 2). Tests seen
  failing on `todo!()` stubs first. In-game checks recorded under FEA-386, not run.
- [12-03-2026] (00:08:08) Stale lines on `docs/stale-plan-lines-a21`, docs only: an mp play target's
  match success runs the mp play itself (the seam's `mp_play_battle::on_match_succ`, a repeat
  changing nothing) before the scene play's battle.
- [12-03-2026] (12:20:00) On `fix/proto-v72-cmd-id-recovery`, static reading of the 7.2 client
  (009 12-03): `PlayerGetForceQuitBanInfoReq` is still not placed. No hide and seek page sends an
  unmapped request, and the match module's two empty ones were ruled out, so FEA-331 waits on a
  runtime read of what a running hide and seek play's leave flow sends.
- [12-03-2026] (12:07:54) On `feat/game-waiting-builds-b`, against official 3.4
  `BaseMpPlay::open`, `close` and `onLogin`: the head group, built on open question 2's assumed
  answer behind `[game.groups] mp_play_head_groups` (off by default), as "Mp play battle" now
  says (FEA-386, FEA-387). Tests `the_head_group_loads_and_unloads_with_the_play_only_when_switched_on`
  and `a_switched_on_login_reloads_the_head_group_of_an_open_play` seen failing on a `todo!()`
  stub first. In-game check recorded under FEA-386, not run.
