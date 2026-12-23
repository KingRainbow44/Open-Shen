# Human - Social

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"Chat commands, Stdin console, A separate admin CLI built for compose use"

"World / player / features"

"Pure logic, outbox + events"

- Live presence in friend lists: "Client requests and takes a snapshot. It re-requests information
  every few seconds/minutes. This is confirmed behavior."
- Showcase and remark limits: "Avatars = 12, Name Cards = 16, Remark is verify in-game and choose
  20 for now"

---

# Agent - Social

## Scope

Builds `crates/open-shen-feature-social` (plugin `feature-social`): the per-player cache of
friend and blacklist sets that multi holds, friend requests, deleting and blocking, remarks, the
showcase (characters and name cards shown on the profile) and its storage, publishing the
player's brief, profiles of other players (friend list, social detail, showcases), private chat
sent and received through multi, online state in friend lists, and the built-in server contact
that 034's chat commands talk through, with its reserved uid.

Left to other plans: the records, briefs, chat history and their rules (`036_MULTI_SERVICES`);
the broker calls (036's game glue); command parsing, permissions and replies (`034_GAME_COMMANDS`);
the player's own profile: nickname, signature, head image, name card and its unlocks, birthday,
with their requests (`054_PLAYER_BASIC`); co-op permission checks that
read this cache (`033_GAME_COOP_TRANSFER`, `037_MULTI_MATCH_MP`); world chat channels and emoji
collections (not planned; their requests get empty answers here).

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE: `Plugin`, `Registrar` (`on_notify`, `on_request`,
  `on_event`, `on_player`, `persist`), `HandlerCtx`, `Outbox::respond`, `Intent`, `Event`,
  `request`, `emit`, `WallClock`, `PlayerPhase::Spawned`, `PersistEntry`,
  `changed_on_root`.
- 036_MULTI_SERVICES: `R.multi.social.*` subjects, `PlayerBrief`, `ShowAvatar`, `SocialError`
  and its retcode mapping (the mapping is this plan's, table below), `SocialPushNotify`
  (`FriendAsked`, `FriendAdded`, `FriendRemoved`, `ChatReceived`), `ChatKey`, `ChatBody`; the
  cache name `feature_social::SocialCache` is 036's.
- 014_DATA_STORAGE uid allocation: uids below `dbgate.first_uid` (100000000) are reserved.
- 003_TYPES: `Uid`, `AvatarId`, `ItemId`, `UnixMillis`, `Retcode`.
- Base messages: `FriendBrief`, `SocialDetail`, `ChatInfo`, `SocialShowAvatarInfo`,
  `FriendOnlineState`, `DealAddFriendResultType` (Starlight-Protocol `cmd_social.proto`,
  `cmd_chat.proto`).
- 054_PLAYER_BASIC: the `Profile` component (nickname, signature, head image, name card,
  birthday, unlocked `name_cards`), `PlayerLevel` and `WorldLevel` (020), event
  `PlayerEventKind::ProfileChanged { field }`. 054 handles the profile requests and
  `UnlockNameCardNotify`; this crate only reads `Profile`.
- 056_PLAYER_AVATAR: `avatar::by_id(&World, Entity, AvatarId) -> Option<Entity>`.
- 034_GAME_COMMANDS: intent executor for `ContactMessage` (below), its use of `contact::reply`,
  and filling `ContactProfile` from `[game.console]`.

Crate dependencies: `open-shen-player-core`, `open-shen-ecs`, `open-shen-proto`, `bevy_ecs`,
`thiserror`, `tracing`.

## Design

### Module layout

```
crates/open-shen-feature-social/
  build.rs           InternalBuild over proto/ into open_shen.feature_social
  proto/save.proto   ShowcaseCompBin, pinned by proto/schema.lock
  src/lib.rs         PLUGIN
  src/contact.rs     SERVER_CONTACT_UID, ContactProfile, ContactChat, ContactMessage, reply
  src/cache.rs       SocialCache, is_friend, is_blocked, blacklist, the spawn fetch
  src/call.rs        SocialCall, SocialRequest, SocialReply, SocialPush, on_social_reply,
                     on_social_push
  src/showcase.rs    Showcase, validation, show list handlers, ShowcaseChanged
  src/profile.rs     brief, briefs to FriendBrief and SocialDetail, the social detail handler
  src/friends.rs     friend list, request, blacklist and remark handlers and their replies
  src/chat.rs        private chat handlers, replies and pushes, emoji collection answers
  src/save.rs        SHOWCASE PersistEntry
  src/proto.rs       generated save messages, lock test
```

### The server contact

```rust
/// Below dbgate.first_uid, so no player can hold it; 034's commands talk through it.
pub const SERVER_CONTACT_UID: Uid = Uid(99);

#[derive(Resource, Clone, Debug)]
pub struct ContactProfile {            // the game fills it from [game.console], 034
    pub nickname: String,              // "Server"
    pub signature: String,
    pub head_avatar_id: AvatarId,
    pub name_card_id: u32,
}

/// Runtime only; the contact's history dies with the session.
#[derive(Component, Debug, Default)]
pub struct ContactChat { messages: VecDeque<ChatInfo>, next_seq: u32 }

#[derive(Clone, Debug)]
pub struct ContactMessage { pub uid: Uid, pub text: String }   // Intent, executed by 034

/// 034 calls this for every line of a command's answer.
pub fn reply(world: &mut World, player: Entity, text: &str);
```

99 is Grasscutter's `SERVER_CONSOLE_UID`, below `dbgate.first_uid`, so no player can hold it; the
nickname is configurable and defaults to "Server" (034 fills it). The contact is always first in
the friend list, always online, never deletable or blockable (`CANNOT_ADD_TARGET_FRIEND` for ask,
block or delete on it), and has no showcase. A `PrivateChatReq` to it never reaches multi:

1. Text only; an icon gets `PRIVATE_CHAT_CONTENT_NOT_SUPPORTED`. The text is trimmed and checked
   as the official 3.4 `onPrivateChatReq` does for every target (common's `check_chat_text`,
   below under Private chat). A refused line is neither kept nor pushed.
2. Append the player's line to `ContactChat`, send `PrivateChatNotify` echoing it, respond
   `PrivateChatRsp`, then push `ContactMessage { uid, text }`.
3. 034 runs the command in the same settle and calls `reply`, which appends and sends
   `PrivateChatNotify` from the contact. So the player sees the echo, the response, then the
   answer lines.

`PullPrivateChatReq` and `PullRecentChatReq` include the contact's history from `ContactChat`
(kept to the last 100 lines, agent). It is never saved: command output is ephemeral and is gone
after a relog.

### M2 contact slice

Human decision (2026-11-19): a minimal contact slice ships in M2, ahead of the rest of this plan,
so 034's chat commands work before multi's social services exist. Built:

- The crate with `PLUGIN` (`feature-social`), `contact.rs` (`SERVER_CONTACT_UID`,
  `ContactProfile`, `ContactChat`, `ContactMessage`, `reply`), `friends.rs` and `chat.rs`.
- `GetPlayerFriendListReq`: `GetPlayerFriendListRsp` with the contact's `FriendBrief` only (uid,
  nickname, signature, `profile_picture.avatar_id`, name card, online, `is_game_source`, the
  fields the official brief fill sets that the profile has); no ask list.
- `PrivateChatReq` from a player under a chat ban (player-core's `ChatBlock` end still ahead,
  033's MP-75): 798 (`CHAT_FORBIDDEN`) with `chat_forbidden_endtime`, before any other check and
  for every target, the contact included, as official `onPrivateChatReq`.
- `PrivateChatReq` to the contact: the three steps above, with step 1's checks. To any other uid,
  `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`, since the contact is the only friend until the cache
  exists (agent).
- `PullPrivateChatReq` for the contact: its last `pull_num` lines (at most 100), oldest first,
  as the official multi's `getLastNPrivateChatWithTarget` ignores `from_sequence`; any other uid
  is `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`, as its friend check answers.
  `PullRecentChatReq`: the contact's last line, if any.
- `ReadPrivateChatReq`: `SUCC` for the contact at once (no `ReadChat` without multi); any other
  uid is `PRIVATE_CHAT_READ_NOT_FRIEND`, as the official multi's friend check answers.
- `ContactChat` time is the world's `WallClock` in seconds; sequences start at 1.
- Tests: `the_contact_uid_is_below_the_first_player_uid`,
  `a_chat_to_the_contact_is_echoed_answered_then_pushed` (no `SocialCall` exists yet),
  `an_icon_to_the_contact_is_not_supported`, `a_blank_line_to_the_contact_is_refused`,
  `a_line_past_80_characters_is_too_long_after_the_trim`,
  `reading_the_contacts_chat_succeeds_and_another_uid_is_not_a_friend`,
  `a_chat_to_another_uid_is_not_a_friend`,
  `contact_replies_follow_the_echo_and_the_response`, `contact_history_keeps_the_last_100_lines`,
  `the_friend_list_holds_the_online_contact_first`, `pulling_the_contact_returns_its_last_lines`,
  `the_recent_list_carries_the_contacts_last_line`.

Not built in M2, built since (Tasks): the cache, showcase, briefs, friend requests, the
blacklist, remarks, social detail (also for the contact), chat with players, emoji collections
and the save part, in `cache.rs`, `friends.rs`, `showcase.rs`, `profile.rs`, `chat.rs` and
`save.rs`, against multi's social service.

### The cache

```rust
#[derive(Component, Debug, Default)]
pub struct SocialCache {
    state: CacheState,
    generation: u64,              // bumped by each local edit and push
    friends: BTreeSet<Uid>,
    asks: BTreeSet<Uid>,          // who asked this player
    blacklist: BTreeSet<Uid>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheState { #[default] Empty, Loading, Ready, Failed }

pub fn is_friend(world: &World, player: Entity, other: Uid) -> bool;   // the contact counts
pub fn is_blocked(world: &World, player: Entity, other: Uid) -> bool;
/// Read by 032 to hand 071 the blacklist; empty until the cache is `Ready`.
pub fn blacklist(world: &World, player: Entity) -> Vec<Uid>;
```

`PlayerPhase::Spawned` inserts an empty cache, sets `Loading` and pushes `SocialCall { FetchRecord {
generation } }`; the reply fills the sets and sets `Ready` (`Failed` on an error, while a `Ready`
cache stays `Ready`). Pushes and replies keep it current (below), each bumping `generation`; a
record fetched at an older generation is dropped and fetched again, so a fetch in flight cannot undo
a block or delete (agent). A `Failed` cache is fetched again on the player's next social request
that calls multi (agent). It is never saved: co-op, match and chat checks read it, and briefs are
always fetched per request (036). The ask set replaces the planned `pending_asks` count (agent): the
friend list needs the askers' uids for their briefs, and nothing reads a count. Local checks refuse
only on a `Ready` cache; otherwise the request goes to multi, which checks the same things.

### The showcase

```rust
#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub struct Showcase {
    pub avatars: Vec<AvatarId>,
    pub avatar_details: Visibility,
    pub name_cards: Vec<ItemId>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility { Shown, #[default] Hidden }

pub const MAX_SHOW_AVATARS: usize = 12;
pub const MAX_SHOW_NAME_CARDS: usize = 16;

pub(crate) fn check_show_avatars(ids: &[AvatarId], owned: impl Fn(AvatarId) -> bool)
    -> Result<(), Retcode>;
pub(crate) fn check_show_name_cards(ids: &[ItemId], unlocked: &BTreeSet<ItemId>)
    -> Result<(), Retcode>;

/// Published by the show list handlers; the game republishes the brief.
pub struct ShowcaseChanged { pub uid: Uid }   // Event
```

The official `PlayerSocialCompBin` holds these lists next to the signature and name card; here
054 owns the profile fields and this crate only the lists (agent, per 054's scope).

Requests, each `on_request`, each emitting `ShowcaseChanged { uid }` on success. The checks and
their order are official 3.4's `onUpdatePlayerShowAvatarList` and
`onUpdatePlayerShowNameCardList`:

- `UpdatePlayerShowAvatarListReq { show_avatar_id_list, is_show_avatar }`: more than
  `MAX_SHOW_AVATARS` is `FAIL`; then per id, an avatar the player does not own (056
  `avatar::by_id`) is `CAN_NOT_FIND_AVATAR` and a repeat is `FAIL`.
- `UpdatePlayerShowNameCardListReq { show_name_card_id_list }`: more than
  `MAX_SHOW_NAME_CARDS` is `FAIL`; then per id, a repeat is
  `SOCIAL_UPDATE_SHOW_LIST_REPEAT_ID` and a card not in 054's `Profile.name_cards` is
  `NAME_CARD_NOT_UNLOCKED`.

The response echoes the stored lists.

### The brief

`profile::brief(world, player) -> PlayerBrief` (036's, from `open-shen-common`) is built from
054's `Profile` (nickname, signature, name card, head avatar and costume, birthday),
`PlayerLevel`, `WorldLevel`, `PlayerCard`'s `mp_setting_type`, the world's `WallClock` as
`last_active_ms`, and `Showcase`: each shown avatar with its 056 `AvatarCore.level` and the
costume of its `AvatarSceneInfo`, in display order; `stats` holds the one kind built, 1
(`SHOW_AVATAR_DETAILS`, below).
`head_picture_id` carries the worn 7.2 profile picture (054's `HeadImage.picture`); briefs fill
`ProfilePicture` with the avatar, costume and picture ids.

`PlayerBrief.mp_available` (field 16, human answer: an additive field) is official
`fillMpBriefData`'s `is_mp_avaliable`: the game's glue sets it at each publish from
`coop::judge::mp_mode_available`, official 3.4 `Player::checkMpModeAvailability` as far as built.
Official asks each player component by type id (Avatar 2, Quest 4, Dungeon 8, Scene 9, Activity
24), the first refusal winning, and none of them looks at the world's player count, whose
world the player stands in, an entry under way or `OPEN_STATE_MULTIPLAYER`: a host with guests, a
guest in another world and a player with no scene yet (login) are all available, so it is not the
applicant check `guest_can_apply`. Built: `PlayerQuestComp`'s co-op blocking quests (033), and
`PlayerDungeonComp`'s refusal in a `DUNGEON_PLOT` or `DUNGEON_DREAMLAND` dungeon and in a dungeon
official `isBanMpModeDungeon` bans (its type mask `0x2004040000`: `DUNGEON_ROGUELIKE`,
`DUNGEON_ROGUE_DIARY`, `DUNGEON_MIST_TRIAL`). Not built, so never refusing yet: the `IsMpOpen`
const switch, the same checks on the destination dungeon, `PlayerSceneComp`'s started gallery and
`SCENE_MP_SINGLE_PLAYER_SINGLE_MODE` scene, `PlayerMpComp`'s MP block (official counts
`MP_IS_BLOCK`, 1226, as available anyway), `PlayerAvatarComp`'s locked team and
`PlayerActivityComp`'s running activity plays. Official refreshes it on the events that can move
it; here 033 keeps it as prop `IS_MP_MODE_AVAILABLE`, refreshed on a scene change and on a quest
book change, and the prop's `PropChanged` marks the brief for the pass's publish, so entering or
leaving a plot dungeon reaches the friend list.

The game publishes it as 036's `UpdatePlayerBriefNotify` on `social.brief.update` of the
player's partition (`ServerCalls::publish`, added with this slice): on `PlayerPhase::Login` and
`Leaving` at once, and after each `ShowcaseChanged` and 054's `ProfileChanged`, `LevelUp`,
`WorldLevelChanged` and `PropChanged` of `MpSettingType`, once per react pass through a runtime
marker that pass clears, so one pass's facts go out in one brief. A settle can run several react
passes, so each publish stamps `last_active_ms` at least 1 ms past the session's previous publish
(`LastPublished`, runtime only), and multi drops a brief whose `last_active_ms` is older than the
stored one, so two publishes in one tick cannot leave the older stored. A shown avatar's level
reaches the brief at the next of these.

### Calls to multi

One intent type carries every social request, so the game needs one executor (agent). Shapes
follow 036 slice C as merged:

```rust
#[derive(Clone, Debug)]
pub struct SocialCall { pub uid: Uid, pub ctx: Option<HandlerCtx>, pub request: SocialRequest }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocialRequest {
    FetchRecord { generation: u64 },                  // social.friend.list, own partition
    Ask { to: Uid },                                  // social.friend.ask, lower uid
    Deal { from: Uid, deal: Deal },                   // social.friend.deal, lower uid
    Delete { other: Uid },                            // social.friend.delete, lower uid
    Block { other: Uid },                             // social.block.add, lower uid
    Unblock { other: Uid },                           // social.block.remove, own
    Remark { other: Uid, remark: String },            // social.friend.remark, own
    Briefs { uids: Vec<Uid>, purpose: BriefPurpose }, // social.brief.get, own
    SendChat { to: Uid, body: ChatBody },             // social.chat.send, lower uid
    PullChat { peer: Uid, count: u32 },               // social.chat.pull, lower uid
    PullRecent,                                       // social.chat.recent, own
    ReadChat { peer: Uid },                           // social.chat.read topic, lower uid
}
pub enum Deal { Accept, Reject }
pub enum BriefPurpose { FriendList, Blacklist, Detail, Blocked, Online { reason: u32 } }
pub enum ChatBody { Text(String), Icon(u32) }

pub enum SocialReply {
    Done,
    Record(FriendRecord),                 // friends, asks and blacklist uids
    Briefs(Vec<BriefEntry>),              // 036's `PlayerBriefEntry`, unknown uids left out
    ChatSent { seq: u32, at: UnixMillis },
    Chat(Vec<ChatMessageBin>),            // oldest first
    Recent(Vec<RecentChat>),              // peer, last line, unread count
}
pub struct BriefEntry { pub brief: PlayerBrief, pub online: bool, pub friend: bool,
    pub blocked: bool, pub remark: String }
pub enum SocialPush { Asked { from: Uid, brief: Option<PlayerBrief> },
    Added { uid: Uid, brief: Option<PlayerBrief> }, Removed { uid: Uid }, Chat(ChatMessageBin) }

pub fn on_social_reply(world: &mut World, player: Entity, ctx: Option<HandlerCtx>,
    request: SocialRequest, reply: Result<SocialReply, Retcode>);
pub fn on_social_push(world: &mut World, player: Entity, push: SocialPush);
```

The game glue (`src/open-shen-game/src/multi/social.rs`) executes `SocialCall` through
`ServerCalls`, addressing each call as the comments above say, hands the request back with the reply
so the feature knows what was answered, and turns `PlayerBriefEntry`, `GetFriendsRsp` and
`RecentChat` into the shapes above. `Briefs` goes out in chunks of 100 uids, multi's cap. `ReadChat`
is published and answers nothing. Pair calls go to the lower uid's partition but carry the caller's
uid as their trace context (`ServerCalls::request_as`). The briefs reach the feature as 036's
`PlayerBrief`; this crate turns them into `FriendBrief` and `SocialDetail` (`profile.rs`), since
`SocialDetail` needs fields `FriendBrief` lacks (agent). A push resolves its player through 031's
`PlayerLocator` and `PlayerIndex` and goes to `on_social_push` when the player has a `SocialCache`.

Retcodes: multi answers each refusal with its own retcode (036's `SocialError::retcode`, the
table below as built there), so the glue passes a non-`SUCC` retcode through as is and answers
`SVR_ERROR` for a broker or node failure. No `retcode.rs` here.

| `SocialError` | Retcode |
|---|---|
| `SelfTarget` | `CANNOT_ADD_SELF_FRIEND` |
| `NoSuchPlayer` | `PLAYER_NOT_EXIST` |
| `AlreadyFriends` | `PLAYER_ALREADY_IS_FRIEND` |
| `TargetBlocked` | `BLACKLIST_PLAYER_CANNOT_ADD_FRIEND` |
| `BlockedByTarget` | `IN_TARGET_BLACKLIST` |
| `AlreadyAsked` | `ALREADY_SENT_ADD_REQUEST` |
| `OwnListFull` | `FRIEND_COUNT_EXCEEDED` |
| `TargetListFull` | `TARGET_FRIEND_COUNT_EXCEED` |
| `TargetAsksFull` | `ASK_FRIEND_LIST_FULL` |
| `NoRequest` | `PLAYER_NOT_ASK_FRIEND` |
| `NotFriends` | `NOT_FRIEND` |
| `BlacklistFull` | `PLAYER_BLACKLIST_FULL` |
| `AlreadyBlocked` | `ALREADY_IN_BLACKLIST` |

### Friends, requests, blacklist

All `on_notify`, answered from `on_social_reply` with `Outbox::respond`; local checks run first
and answer at once.

- `GetPlayerFriendListReq`: `FetchRecord`, whose reply refreshes the cache, then `Briefs {
  FriendList }` over friends and askers; `GetPlayerFriendListRsp { friend_list, ask_friend_list
  }` with the contact first, each brief's `online_state` from the reply's `online`, `remark_name`
  from its `remark`, and for an offline player `param` the local midnights since its
  `last_active_ms`, at most 31, as official `fillFriendBriefData` and `getPlayerOnlineStatus` set
  it (official counts from the brief's `last_login_time`, which `fillBasicBriefData` sets to now
  on every brief publish, as `last_active_ms` is here). `is_mp_mode_available` is the brief's
  `mp_available`, as official `fillFriendBriefData` reads `PlayerMpBriefData.is_mp_avaliable`.
  The client polls this list, so each poll also
  heals a cache a missed push left behind (agent). A failed fetch over a `Ready` cache still lists
  the cached friends and askers; without multi at all (a cache never filled, or a failed briefs
  call) the answer is `SUCC` with the contact alone, so the console keeps working where no multi
  runs (agent).
- `GetPlayerAskFriendListReq` (7.2 21795): the `Ready` cache's askers go to `Briefs`
  (`BriefPurpose::AskList`), and `GetPlayerAskFriendListRsp` (7.2 6971) lists those still asking
  when the reply lands, or carries multi's retcode, as official `clientRequestAskFriendList` and
  `onServerGetAskFriendBrief` do; no askers answers empty without multi. A cache not `Ready` is
  `SVR_ERROR` with a refetch, as `GetPlayerBlacklistReq` (agent). Official 3.4 fills only
  `add_friend_list` in `onGetPlayerFriendList`; the friend list still carries the askers in
  `ask_friend_list` as well (agent pick from before 21795 was mapped), and whether the 7.2 client
  reads that field is an in-game check.
- `AskAddFriendReq { target_uid }`: local: not self (`CANNOT_ADD_SELF_FRIEND`), not the contact
  (`CANNOT_ADD_TARGET_FRIEND`), not already a friend (`PLAYER_ALREADY_IS_FRIEND`), not in own
  blacklist (`BLACKLIST_PLAYER_CANNOT_ADD_FRIEND`); then `Ask`. `AskAddFriendRsp { retcode,
  target_uid }`.
- `DealAddFriendReq { target_uid, deal_add_friend_result }`: `Deal`. The reply drops the ask
  (and on an accept adds the friend), then `DealAddFriendRsp` alone, as official
  `onServerDealAddFriend` answers the accepter; only the asker hears `AddFriendNotify`, which
  multi pushes (official `notifyAddFriendToOther`).
- `DeleteFriendReq { target_uid }`: the contact is `CANNOT_ADD_TARGET_FRIEND`; `Delete`; the reply
  removes the friend, then `DeleteFriendRsp { target_uid }`.
- `AddBlacklistReq`: the contact is `CANNOT_ADD_TARGET_FRIEND`; `Block`; the reply moves the uid
  from friends and asks to the blacklist, then `Briefs { Blocked }` fills `AddBlacklistRsp {
  target_friend_brief }`. `RemoveBlacklistReq`: `Unblock`; the reply edits the blacklist, then
  `RemoveBlacklistRsp { target_uid }`.
- `GetPlayerBlacklistReq`: `Briefs { Blacklist }` over the cached blacklist, which only this
  player's own requests change. A cache not `Ready` answers `SVR_ERROR` (and a `Failed` one is
  fetched again) rather than an empty list multi may not agree with (agent).
- `SetFriendRemarkNameReq { uid, remark_name }`: checked in official `onSetFriendRemarkNameReq`'s
  order, on the remark trimmed of ASCII whitespace as private chat's text: own uid is `FAIL`, a
  remark holding a control character or a four byte character `REMARK_UTF8_ERROR` (7030) or past
  `MAX_REMARK_CHARS` characters `REMARK_TOO_LONG`, whichever official `checkStrUtf8Len` meets
  first (common's `check_utf8_len`, which `check_chat_text` runs too), then a
  `Ready` cache without that friend `NOT_FRIEND`; `Remark`. `SetFriendRemarkNameRsp { uid,
  remark_name, is_clear_remark }`, the last set for an empty remark, as official
  `setFriendRemarkName` does. Not built: official's `REMARK_IS_EMPTY` for clearing a remark that
  was never set (the cache holds no remarks and multi does not check it) and the word filter.
- `GetBeyondPlayerInfoReq { player_uid_list, reason }` (7.2 only; the open friends list sends
  reason 2 every 2 s): `Briefs { Online { reason } }` over the uids as sent;
  `GetBeyondPlayerInfoRsp { reason, player_info_list }` in request order, the contact `ONLINE`, a
  player multi knows `ONLINE` or `OFFLINE` from the entry's `online`, a uid multi leaves out left
  out (the client keeps its own), `world_type` `TEYVAT` and no Miliastra Wonderland detail; without
  multi, the contact alone. Served for every `reason` (agent).

Pushes: `Asked` adds the asker and sends `AskAddFriendNotify`; `Added` inserts the friend, drops
the ask and sends `AddFriendNotify`; `Removed` removes the friend and sends `DeleteFriendNotify`.
A pushed brief shows online, since its player just acted.

Online state is a snapshot taken when a list is fetched (multi's `locate` in `brief.get`). The
7.2 client does not re-request an open friend list; it polls `GetBeyondPlayerInfoReq` instead,
whose reply copies each uid's state onto its friend, so the state stays current without any
presence push or node subscription (official 3.4 has none either). The open list shows that state
only when it rebuilds its rows (11-27-2026 entry).

### Profiles of others

- `GetPlayerSocialDetailReq { uid }`: own uid answers from `brief(world, player)`, online, with
  `is_mp_mode_available` from player-core's `IsMpModeAvailable` prop; the
  contact from `ContactProfile`, online and a friend, at level 60 and world level 8, with the
  picture of its head avatar (the `ProfilePicture` row unlocked by that avatar, 0 without one);
  otherwise `Briefs { Detail }` and
  `SocialDetail` filled from the entry (nickname, levels, signature, name card, head image,
  birthday, the shown avatars and name cards, `is_show_avatar`, `is_friend`, `is_in_blacklist`,
  `remark_name`, online state, and offline the days offline in `param` as the friend list counts
  them, as official `onServerGetSocialDetailReq` sets it). `is_mp_mode_available` is the brief's
  `mp_available`, as that function reads it. No entry is `PLAYER_NOT_EXIST`. `is_show_avatar` rides in the
  brief as a `BriefStat` of kind 1 (`SHOW_AVATAR_DETAILS`, value 1 when shown, agent), so
  multi's schema stays as built. Kinds 2 to 4 (`LEY_LINE_DIFFICULTY`, `LEY_LINE_BEST_TIME_S`,
  `LEY_LINE_SCHEDULE_ID`) are the Stygian Onslaught record the game adds at publish (083), filled
  into `SocialDetail` 37 to 39, 0 when absent.
- `GetFriendShowAvatarInfoReq` (7.2 5651), official `onGetFriendShowAvatarInfoReq`: the own uid
  answers from this world, each showcase avatar in order through `showcase::show_avatar_info`
  (official `Avatar::toShowAvatarInfo`: `avatar_info`'s avatar id, props, talents, fight props,
  depot, proud skills, skill and extra levels and costume, plus `MAX_STAMINA` (10010) from the
  player's prop, and each worn relic then the weapon as a `ShowEquip`). Its `fetter_info` carries
  only `exp_level`, as official `FetterComp::toShowAvatarInfo`. A shown avatar that cannot be
  filled stops the list with `FAIL`, as official. `excel_info` is official
  `Avatar::fillAvatarExcelInfo`: the avatar's `AvatarRow` prefab, prefab remote, controller,
  controller remote and combat config hashes, through the pure `showcase::excel_info(&AvatarRow)
  -> AvatarExcelInfo` (unit tested, each field distinct); an avatar with no row still carries an
  empty `excel_info`, as official always sets the field. 017's `AvatarRow` gains
  `prefab_path_hash`, `prefab_path_remote_hash`, `controller_path_hash` and
  `controller_path_remote_hash` (`PathHash`), pinned on Ayaka by the real pack test. Another
  uid, as official: no friendship check; a request sooner than the pack's
  `CONST_VALUE_REQ_FRIEND_AVATAR_TIME_LIMIT` (500 in 7.2) after the last one is
  `REQ_FRIEND_AVATAR_FREQUENTLY` (7042, no uid set); otherwise the time is stored (runtime only,
  official `last_req_friend_avatar_time_` is a member, not saved) and `SocialCall`
  `ShowAvatars { of }` goes to the shown player's partition (`social.brief.avatars`). Multi
  answers `PLAYER_NOT_EXIST` without a stored brief, `PLAYER_NOT_SHOW_AVATAR` (7034) when its
  `SHOW_AVATAR_DETAILS` stat is 0, else the `ShowAvatarInfo` list stored beside the brief, and
  the reply becomes `GetFriendShowAvatarInfoRsp { retcode, uid, show_avatar_info_list }` (official
  `onServerGetFriendShowAvatarInfoRsp`); a broker failure is `SVR_ERROR`. The handler moves from
  `on_request` to `on_notify`, the own uid still answered at once. The limit is compared in
  milliseconds against the clock, as official compares it with `getNowMs` (agent: the getter's
  body is not in the sources, so it is read as the row's raw value); a pack without the row has
  no limit.
  The list multi stores is official `notifyShowAvatarInfo`: `showcase::show_avatar_info_list`
  gives each shown avatar's `show_avatar_info` in showcase order: an avatar not owned is left out
  (official skips a missing formal avatar), and an owned one whose `AvatarInfo` cannot be built is
  kept with only its `avatar_id`, as official appends the entry before `toShowAvatarInfo` fails
  part way (fix review); either logs at `debug!`, since it would repeat on every publish. The game
  glue sends the list, each encoded in base encoding, as `UpdatePlayerBriefNotify.show_avatars`
  (a common `ShowAvatarBlobs` message, so a publish from a game before the details reads as
  absent) with every brief publish (official sends it only at login, logout and the PS-only co-op
  toggle; every publish is a superset, agent). Multi stores it as `BriefBin.show_avatars` and
  never decodes it; a publish without the field keeps the stored list, and a row stored before
  the field (no list at all) answers `FAIL` (-1), official's answer when its show avatar read
  fails, rather than an empty list (fix review). The glue decodes the reply, and a blob that does
  not decode answers `FAIL`.

  Types: `SocialRequest::ShowAvatars { of: Uid }`, `SocialReply::ShowAvatars(Vec<ShowAvatarInfo>)`,
  `showcase::asked_too_soon(last: UnixMillis, now: UnixMillis, limit_ms: u64) -> bool` (official
  `now < limit + last`), `showcase::show_avatar_info_list(&World, Entity) -> Vec<ShowAvatarInfo>`,
  `showcase::on_show_avatars(world, ctx, of, reply)`; common gains `SHOW_AVATAR_DETAILS` and
  `shows_avatar_details(&PlayerBrief)` (moved from `profile.rs`, so multi reads the same stat);
  multi's `brief::StoredBrief { brief, show_avatars }` and `brief::show_avatars(Option<StoredBrief>)
  -> Result<Vec<Vec<u8>>, Retcode>`; transport's `GetShowAvatarsReq { uid }` and
  `GetShowAvatarsRsp { retcode, show_avatars }`. Unit tests: the limit, the published list, the
  handler's ask and refusal, the reply's answer, multi's pure answer and its service on the
  in-process bus, the glue's decode and partition. The client's view of the details is an
  in-game check.
- `GetFriendShowNameCardInfoReq`: not built; the base protocol gives it no command, so no
  handler can register.

### Private chat

- `PrivateChatReq { target_uid, text | icon }`: the contact path above; otherwise local checks, the
  content first as official `onPrivateChatReq` does: the text is trimmed of ASCII whitespace only
  (official `StringUtils::trim` strips a fixed set the sources don't show; agent: ASCII, so
  `U+3000` and `U+00A0` stay), then
  `open_shen_common::check_chat_text`, official `checkStrUtf8Len` with `MpChatTextMaxLen`, which
  multi's `chat_send` repeats (human answer: the two agree): empty is
  `RPIVATE_CHAT_INVALID_CONTENT_TYPE`, a control character (`U+001F` or below) or one of four
  UTF-8 bytes (an emoji) `PRIVATE_CHAT_CONTENT_NOT_SUPPORTED`, past `CHAT_TEXT_MAX_CHARS` (80)
  characters `PRIVATE_CHAT_CONTENT_TOO_LONG`; then a `Ready` cache without that
  friend is `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND` (a friend is never blocked, 036); then `SendChat`.
  Before the text checks, official `onPrivateChatReq`'s own flood check (common's `ChatPace`, the
  `CONST_VALUE_MP_CHAT_PARAM` slots the world channel uses, but a count of its own as official
  keeps it on `SocialHandler`): a line within 1 s of the last is `CHAT_FREQUENTLY` (800), one in
  the 60 s cooldown `CHAT_CD` (799); a line that passes the text checks counts, before the
  friendship check as official counts it before multi answers, and the ninth inside 8 s starts the
  cooldown with `PlayerChatCDNotify`. Runtime only (`PrivateChatPace`); a backward `time shift`
  moves its stamps back with the wall clock. Between the flood check and the text checks, a line to
  the sender's own uid is `FAIL` (-1) and does not count, as official. Lines to the contact are
  not paced (agent: official has no contact, and the console answers in order anyway).
  The reply sends `PrivateChatNotify` with the stored line (sequence and time from multi) to the
  sender, then `PrivateChatRsp`.
- Push `Chat { message }`: `PrivateChatNotify` to the recipient.
- `PullPrivateChatReq { target_uid, from_sequence, pull_num }`: `PullChat`, `pull_num` capped at
  100 and `from_sequence` ignored, as for the contact (multi pages back from the newest).
- `PullRecentChatReq`: `PullRecent` (multi takes no count); the answer is the contact's last line
  then each conversation's last line, `is_read` set when its unread count is 0. A failed call
  answers the contact's line alone.
- `ReadPrivateChatReq { target_uid }`: a `Ready` cache without that friend is
  `PRIVATE_CHAT_READ_NOT_FRIEND`; otherwise `ReadChat` (topic, fire and forget) and an immediate
  `SUCC`.

Pulled lines carry no `is_read` (multi's page has no read marks). Chat answers that read multi
time out with 036's 5 s request timeout; the glue answers `SVR_ERROR`.

### Requests answered empty

`GetRecentMpPlayerListReq` (empty), `PlayerReportReq` (`SUCC`, logged at `info!` with both uids
and the reason, agent). `GetBeyondPlayerInfoReq` answers the players' online states (above), still
with no Miliastra Wonderland data (human answer 2026-11-21: a dull response). The chat emoji
favourites are stored as official (Progress 11-25-2026 20:12:55; human, 11-28-2026: store them,
as official).

## Persistence

`feature-social/showcase`, scope `Player`, schema 1, `changed_on_root::<Showcase>`.

```proto
// package open_shen.feature_social
message ShowcaseCompBin {
  repeated uint32 avatars = 1;               // display order
  bool show_avatar_details = 2;
  repeated uint32 name_cards = 3;            // display order
}
```

`ShowcaseCompBin` is pinned by the crate's own `proto/schema.lock`, as the other feature crates'
save messages are.

Signature, name card, unlocks and birthday are saved by 054 (`player-core/basic`).

Friends, asks, blacklist, remarks and chat are multi's (036); `SocialCache` and `ContactChat`
are runtime only.

## Events and intents

Published: `ShowcaseChanged { uid }` (the game publishes the brief). Pushed: `SocialCall` (game
executes through `ServerCalls`, 036), `ContactMessage` (034 executes). Consumed:
`PlayerPhase::Spawned` (the cache fetch). The game consumes `PlayerEventKind::ProfileChanged`,
`LevelUp`, `WorldLevelChanged` and `PropChanged` of `MpSettingType` (054) and `ShowcaseChanged` for
the brief publish. Called by the game: `on_social_reply`, `on_social_push`, `contact::reply`,
`profile::brief`.

## Packets

Handled: `GetPlayerFriendListReq`, `AskAddFriendReq`, `DealAddFriendReq`, `DeleteFriendReq`,
`AddBlacklistReq`, `RemoveBlacklistReq`, `GetPlayerBlacklistReq`, `SetFriendRemarkNameReq`,
`GetPlayerSocialDetailReq`, `UpdatePlayerShowAvatarListReq`, `UpdatePlayerShowNameCardListReq`,
`PrivateChatReq`, `PullPrivateChatReq`, `PullRecentChatReq`, `ReadPrivateChatReq`,
`GetFriendShowAvatarInfoReq` (the own uid at once, another through multi),
`GetPlayerAskFriendListReq`, and the five answered empty.
The profile requests (signature, name card, birthday, unlocked name cards) are 054's. Not
handled: `GetFriendShowNameCardInfoReq` (above). The 7.2 protocol maps no command id for
`AskAddFriendReq`, `DeleteFriendReq`, `AddBlacklistReq`, `RemoveBlacklistReq`,
`GetPlayerBlacklistReq`, `UpdatePlayerShowAvatarListReq`, `GetChatEmojiCollectionReq`,
`GetRecentMpPlayerListReq` and `PlayerReportReq`, so a 7.2 client reaches their handlers only
once the protocol repository recovers those ids.

Sent: the responses, `AskAddFriendNotify`, `AddFriendNotify`, `DeleteFriendNotify`,
`PrivateChatNotify`.

Orderings: a sent chat line reaches the sender as `PrivateChatNotify` before `PrivateChatRsp`
(the official `internalSendPrivateChat` notifies first). A command to the contact gives echo,
response, then the answer lines. An accepted request gives the accepter `DealAddFriendRsp` alone
and the asker `AddFriendNotify` (official `onServerDealAddFriend`, `notifyAddFriendToOther`).

## Data

Showcase validation goes through 056 (owned avatars) and 054 (unlocked name cards). Another
player's show avatar details are limited by the pack's `CONST_VALUE_REQ_FRIEND_AVATAR_TIME_LIMIT`
(slot 0, 500 in 7.2, compared in milliseconds). Friend, request and blacklist caps are multi's (036: slots 0 to 2 of the pack's
`CONST_VALUE_SOCIAL_CONFIG`, overridable in `[multi.social]`). The chat length is
`CHAT_TEXT_MAX_CHARS` in `open-shen-common` (80, slot 1 of the 7.2 `CONST_VALUE_MP_CHAT_PARAM`
row, pinned by multi's real-pack test).

## Tests

Unit tests:

- `contact.rs`: `the_contact_uid_is_below_the_first_player_uid`,
  `contact_replies_follow_the_echo_and_the_response`, `contact_history_keeps_the_last_100_lines`.
- `cache.rs`: `spawning_fetches_the_record_and_the_reply_fills_the_cache`,
  `the_contact_is_a_friend_and_a_failed_cache_blocks_nobody`,
  `a_failed_spawn_fetch_is_retried_on_the_next_social_request`.
- `showcase.rs`: `show_avatars_reject_unowned_avatars_then_repeats`,
  `show_avatars_over_the_limit_are_refused`, `a_seventeenth_name_card_is_refused`,
  `a_repeated_or_locked_name_card_cannot_be_shown`,
  `a_stored_showcase_is_echoed_and_announced`,
  `a_show_avatar_info_carries_the_avatar_its_weapon_and_the_max_stamina`,
  `excel_info_copies_each_hash_into_its_own_field`,
  `a_show_avatar_info_carries_the_avatars_excel_hashes`,
  `the_own_showcase_details_list_the_shown_avatars_in_order`,
  `a_shown_avatar_that_cannot_be_filled_fails_the_own_details`,
  `the_published_show_avatars_leave_out_one_not_owned`,
  `the_published_show_avatars_keep_one_that_cannot_be_filled_partly_filled`,
  `a_friend_avatar_ask_is_too_soon_until_the_limit_has_passed`,
  `another_players_details_ask_multi_then_refuse_a_second_ask_within_the_limit`,
  `multis_answer_becomes_the_details_or_its_refusal`.
- `profile.rs`: `the_brief_carries_the_showcase_in_display_order`,
  `a_detail_is_filled_from_the_brief_and_the_viewers_relation`,
  `the_contacts_detail_comes_from_its_profile`,
  `the_contacts_picture_is_zero_when_its_avatar_has_none`, `an_unknown_uid_has_no_detail`,
  `days_offline_count_local_midnights_up_to_31`,
  `only_an_offline_friend_brief_carries_its_days_offline`,
  `friends_and_profile_cards_show_the_worn_picture_and_costume`,
  `a_friend_brief_and_a_detail_carry_the_published_co_op_availability`.
- `friends.rs` (in-process world, intents captured): `asking_yourself_answers_at_once`,
  `the_contact_cannot_be_asked_deleted_or_blocked`,
  `a_remark_over_twenty_characters_is_refused`,
  `a_remark_is_checked_for_self_then_length_then_friendship`,
  `asking_a_friend_answers_already_friends_without_calling_multi`,
  `the_friend_list_holds_the_contact_then_friends_and_askers`,
  `a_friend_list_without_multi_holds_the_contact_alone`,
  `an_accept_reply_adds_the_friend_and_answers_alone`,
  `a_failed_refetch_over_a_ready_cache_still_lists_the_cached_friends`,
  `a_record_fetched_before_a_block_is_fetched_again`,
  `the_blacklist_waits_for_a_filled_cache_and_a_failed_one_is_fetched_again`,
  `the_ask_list_holds_the_cached_askers_briefs_without_one_dealt_meanwhile`,
  `an_empty_ask_list_answers_without_calling_multi`, `the_ask_list_forwards_multis_retcode`,
  `the_ask_list_waits_for_a_filled_cache_and_a_failed_one_is_fetched_again`,
  `a_block_reply_removes_the_friend_from_the_cache`,
  `pushes_keep_the_cache_current_and_reach_the_client`.
- `chat.rs`: `a_chat_to_the_contact_pushes_a_contact_message_and_no_social_call`,
  `chat_to_a_non_friend_is_refused_locally`,
  `a_blank_line_to_a_non_friend_is_refused_for_its_text_first`,
  `chat_text_over_80_characters_or_with_an_emoji_is_refused`,
  `a_sent_line_is_echoed_before_the_response`, `a_pushed_line_reaches_the_recipient`,
  `the_recent_list_holds_the_contact_then_each_conversation`, and the M2 contact tests.
- `save.rs`: `showcase_round_trips`, `showcase_matches_golden_bytes`,
  `a_save_without_the_part_loads_an_empty_hidden_showcase`.
- Game glue (`multi/social.rs`): `a_pair_call_goes_to_the_lower_uids_partition`,
  `show_avatar_details_go_to_the_shown_players_partition`,
  `published_show_avatars_decode_and_a_broken_one_fails`,
  `brief_entries_and_recent_chats_reach_the_feature_shape`,
  `a_login_brief_before_any_scene_and_a_hosts_with_guests_are_available`,
  `only_a_published_availability_that_no_longer_holds_has_moved`.
- Game co-op (`coop/judge.rs`):
  `mp_mode_stays_available_before_a_scene_in_co_op_and_in_another_world`,
  `a_plot_dreamland_or_banned_dungeon_makes_mp_mode_unavailable`.
- `open-shen-common`: `a_chat_line_counts_characters_up_to_the_cap`,
  `control_and_four_byte_characters_are_not_supported`.

In-game checks live in `docs/CATALOGUE.md` (10.6, friends, profiles and private chat) under the
feature each proves:

- `contact.rs`, `friends.rs`: FEA-78, FEA-95 (the server contact), FEA-80 (requests), FEA-81
  (online state), FEA-84 (remarks).
- `showcase.rs`: FEA-90 (the showcase), FEA-91 (showcased character details).
- `profile.rs`: FEA-89 (profile changes reaching friends).
- `chat.rs`: FEA-93.

## References

- hk4e-sources: `gameserver/src/player/social/player_social_comp.cpp` (`onAskAddFriend`,
  `onGetPlayerFriendList`, `fillSocialDetail`, `fillSocialBriefData`,
  `onUpdatePlayerShowAvatarList`, `onUpdatePlayerShowNameCardList`, `internalSendPrivateChat`,
  `isPlayerInBlacklist`, `setFriendRemarkName`), `PlayerSocialCompBin` in
  `hk4e_proto/src/server_only/bin.server.pb.cc`, `multiserver/src/handler/social_handler.cpp`.
- Grasscutter: `src/main/java/emu/grasscutter/game/friends/FriendsList.java`,
  `PlayerProfile.java`, `src/main/java/emu/grasscutter/game/chat/ChatSystem.java` (server
  console contact, `SERVER_CONSOLE_UID` in `GameConstants.java`).
- AstaPS: `src/main/java/emu/grasscutter/game/friends/`,
  `src/test/java/emu/grasscutter/game/friends/FriendsListTest.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_social.proto`, `cmd_chat.proto`,
  `retcode.proto`.

## Tasks

- [x] Report to the lead: `brief` and the brief publish on `ShowcaseChanged` and `ProfileChanged`
  for 032; the glue's `SocialCall` executor and error table for 036.
- [x] `contact.rs` with its tests first, so 034 can build on it early.
- [x] M2 contact slice: the crate, `friends.rs` and `chat.rs` for the contact only, the 7.2
  `GetPlayerFriendListReq` cmd id and pull response fields, `INDEX.md` with its in-game items.
- [x] `showcase.rs`: validation tests with `todo!()` bodies, then handlers and `brief`.
- [x] `save.proto`, `save.rs`, golden tests.
- [x] `cache.rs`, `call.rs` (no `retcode.rs`: multi maps its errors); friend handler tests, then
  `friends.rs`.
- [x] Social detail handlers; `chat.rs` tests, then implementation.
- [x] Create `crates/open-shen-feature-social/INDEX.md` with the in-game items; full gate.
- [x] `GetFriendShowAvatarInfoReq` for the own uid, with the `ShowAvatarInfo` carrier
  `showcase::show_avatar_info`.
- [x] `GetFriendShowAvatarInfoReq` for another uid: the show avatar blob beside multi's brief
  (published with the brief by the game glue, a transport catalogue call to fetch it, multi's
  store and answer), the 7042 rate limit and the 7034 hidden-details refusal.
- [x] `GetFriendShowNameCardInfoReq`: retired on the assumed answer to open question 1 (FEA-92):
  the 7.2 client never sends it (009, 11-28 entry), so nothing is built; the human confirms.
- [x] `ShowAvatarInfo.excel_info`: read `prefabPathHash`, `prefabPathRemoteHash`,
  `controllerPathHash` and `controllerPathRemoteHash` into 017's `AvatarRow`, then fill it in
  `showcase::show_avatar_info`.
- [x] The 7.2 command ids of `AskAddFriendReq`, `DeleteFriendReq`, `AddBlacklistReq`,
  `RemoveBlacklistReq`, `GetPlayerBlacklistReq`, `UpdatePlayerShowAvatarListReq`,
  `GetChatEmojiCollectionReq`, `GetRecentMpPlayerListReq` and `PlayerReportReq`, in the
  protocol repository. Built: each carries its `cmd_id` in
  `crates/open-shen-proto/v72/proto/cmd_social.proto`.
- [x] A head picture id in 036's `PlayerBrief`, so a 7.2 profile picture reaches other players.
- [x] `FriendBrief.is_mp_mode_available` and `SocialDetail.is_mp_mode_available` of other
  players: from `PlayerBrief.mp_available` (`fillMpBriefData`, `onServerGetSocialDetailReq`).
- [x] `SocialDetail.is_mp_mode_available` of the player's own profile: official reads
  `getMpModeAvailabilty() == 0` on the game; this crate cannot reach `mp_mode_available`, but
  player-core's `prop(.., PlayerProp::IsMpModeAvailable)` now holds it (033), so the own detail
  can read that.

## Open questions

1. FEA-92: the 7.2 client sends no `GetFriendShowNameCardInfoReq` and handles no reply 211
   (009, 11-28 entry); the friend profile reads the name cards from `SocialDetail`. Retire FEA-92,
   or keep it open for a client that sends the request? Recommended: retire it. Built on the
   assumed answer (2026-11-30): FEA-92 is retired and nothing is built; the human confirms.

## Progress

- [11-19-2026] (00:52:00) M2 contact slice designed (above), with 034's chat frontend.
- [11-19-2026] (01:14:31) M2 contact slice built as designed: `crates/open-shen-feature-social`
  (`PLUGIN`, `contact.rs`, `friends.rs`, `chat.rs`), `Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`
  and `PRIVATE_CHAT_CONTENT_NOT_SUPPORTED` in 003's table, and in the protocol repository
  `GetPlayerFriendListReq` on 20856 (read from the 7.2 client's cmd id getter) and the
  `chat_info` lists of `PullPrivateChatRsp` (15) and `PullRecentChatRsp` (5), which the dump
  names `chat_infos`. The plugin is in `stock_plugins` behind the game's `feature-social` Cargo
  feature, which the facade's `full` turns on through `all-logic`. Not built: the 7.2 requests the
  friends page may also send (ask list, blacklist, social detail for the contact), so the page's
  other tabs and the contact's profile card are an in-game check away from needing them. All
  in-game checks are unticked.
- [11-19-2026] (01:37:59) Chat review fixes: a line to the contact is trimmed, and an empty one is
  `RPIVATE_CHAT_INVALID_CONTENT_TYPE` and one past 500 characters `PRIVATE_CHAT_CONTENT_TOO_LONG`
  (agent cap until `MpChatTextMaxLen` is recovered); a history pull for any uid but the contact is
  `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`; `ReadPrivateChatReq` is answered (`SUCC` for the contact,
  else `PRIVATE_CHAT_READ_NOT_FRIEND`). The three retcodes are in 003's table. The contact's
  lines still carry no `is_read`. New in-game checks are unticked.
- [11-19-2026] (20:48:01) Multi-backed slice built, against 036 slice C and the game glue as
  merged: `cache.rs`, `call.rs`, `showcase.rs`, `profile.rs`, `save.rs` with `save.proto` and its
  lock, the friend, blacklist, remark, detail and chat handlers over `SocialCall`, and the game's
  `multi/social.rs` (executor, brief publish, push shapes) with `push.social` delivered to
  `on_social_push` and `ServerCalls::publish`. The contact keeps working without multi: the
  friend list and the recent chat list answer it alone when a call fails. Design corrected to the
  merged code (each listed above): multi maps `SocialError` to retcodes itself, so no `retcode.rs`
  and `BlockedByTarget` is `IN_TARGET_BLACKLIST`, not a success; multi's friend list carries no
  briefs, so the list is a record fetch then `brief.get`; `PullRecent` takes no count; the table
  gains `AlreadyAsked`, `BlacklistFull` and `AlreadyBlocked`; pair calls go to the lower uid's
  partition. Other picks (agent): the cache keeps the askers' uids in place of `pending_asks`;
  briefs reach the feature as `PlayerBrief`, turned into `FriendBrief` and `SocialDetail` here;
  `is_show_avatar` rides as `BriefStat` kind 1; the showcase checks follow official 3.4 (`FAIL`
  for a repeated avatar, `CAN_NOT_FIND_AVATAR` for an unowned one, `FAIL` past the limits), not
  this plan's first text; `GetPlayerAskFriendListReq`, `GetFriendShowAvatarInfoReq` and
  `GetFriendShowNameCardInfoReq` are not handled (new tasks). `Retcode` gained
  `CAN_NOT_FIND_AVATAR`, `NAME_CARD_NOT_UNLOCKED`, `CANNOT_ADD_TARGET_FRIEND`, `REMARK_TOO_LONG`
  and `SOCIAL_UPDATE_SHOW_LIST_REPEAT_ID`. Every new test was seen failing on `todo!()` first.
  New in-game checks are unticked; nine of the handled requests have no 7.2 command id yet.
- [11-19-2026] (21:15:12) Fix review, corrected against official 3.4: an accept answers the
  accepter with `DealAddFriendRsp` alone (official `onServerDealAddFriend`; multi pushes the
  asker's `AddFriendNotify`, `notifyAddFriendToOther`), so `BriefPurpose::Accepted` is gone; the
  ask list in the friend list's `ask_friend_list` is an agent pick for 7.2, not official
  (`onGetPlayerFriendList` fills only the friends); a remark checks self (`FAIL`), then length,
  then friendship; a player chat checks the text before friendship; an offline `FriendBrief`
  carries the days offline in `param`, capped at 31 (`getPlayerOnlineStatus`). Agent picks: the
  cache carries a `generation`, so a record fetched before an edit or push is fetched again, and
  a `Failed` cache is fetched again on the next social request; a failed refetch over a `Ready`
  cache still lists the cached friends; `GetPlayerBlacklistReq` on a cache not `Ready` is
  `SVR_ERROR`. The brief goes out once per settle and on a `MpSettingType` change, and multi drops
  one older than the stored brief; pair calls trace as their caller; the social failure log
  restarts its count after a success. Not built: `is_mp_mode_available` (new task),
  `REMARK_IS_EMPTY`. The friendship in-game checks wait on the 7.2 `AskAddFriendReq`. New tests
  were seen failing first; new and reworded in-game checks are unticked.
- [11-19-2026] (21:52:44) Second fix review: an offline player's `SocialDetail` carries the days
  offline in `param` (official `onServerGetSocialDetailReq`); the `is_mp_mode_available` task
  covers `SocialDetail` too. The brief goes out once per react pass, not once per settle, and each
  publish stamps `last_active_ms` past the previous one, so multi orders two in one tick. The
  social failure log warns at most once a minute with the count held back, and a success no
  longer resets it. Kept: days offline count from the last publish, since official
  `fillBasicBriefData` refreshes `last_login_time` on every publish too. New tests were seen
  failing first; the reworded in-game check is unticked.
- [11-19-2026] (22:30:00) From 054 (`fix/player-core-profile-pictures`): `PlayerBrief` gains
  `head_picture_id` (field 17, additive), filled from `HeadImage.picture`, so friend briefs and
  profile cards carry the worn picture with the avatar and costume. Test
  `friends_and_profile_cards_show_the_worn_picture_and_costume`, seen failing first; the new
  in-game check is unticked.
- [11-19-2026] (22:38:47) Client recovery, kept out of 079 (the 7.2 client holds it): the 7.2 cmd
  ids still unmapped for `AskAddFriendReq`, `DeleteFriendReq`, `AddBlacklistReq`,
  `RemoveBlacklistReq`, `GetPlayerBlacklistReq`, `UpdatePlayerShowAvatarListReq`,
  `GetChatEmojiCollectionReq`, `GetRecentMpPlayerListReq`, `PlayerReportReq`,
  `GetPlayerAskFriendListReq`, `GetFriendShowAvatarInfoReq` and `GetFriendShowNameCardInfoReq`,
  read from the 7.2 client's cmd id getter as `GetPlayerFriendListReq`'s was, for 009 to map.
- [11-19-2026] (23:15:41) 009 mapped the 22:38:47 requests (009's 22:23:51 and 23:12:50 entries):
  `AskAddFriendReq` 29876, `DeleteFriendReq` 29990, `AddBlacklistReq` 27219,
  `RemoveBlacklistReq` 20093, `GetPlayerBlacklistReq` 20276, `UpdatePlayerShowAvatarListReq`
  21087, `GetChatEmojiCollectionReq` 27745, `GetRecentMpPlayerListReq` 3402, `PlayerReportReq`
  27416, `GetPlayerAskFriendListReq` 21795 and `GetFriendShowAvatarInfoReq` 5651.
  `GetPlayerFriendListReq` moved from 20856 to 1684 (20856 is `GetMapMarkTipsReq`), which
  corrects the 01:14:31 entry. `GetFriendShowNameCardInfoReq` stays unmapped: the 7.2 client never
  sends it and never handles its response.
- [11-20-2026] (01:03:16) Answer batch (human, 2026-11-19): `PlayerBrief.mp_available` (field 16) carries
  the co-op probe's answer at each publish, filling `FriendBrief.is_mp_mode_available` and other
  players' `SocialDetail.is_mp_mode_available` as official `fillMpBriefData` does; the own
  detail stays unset (new task). Chat text, to the contact and to players alike, is checked by
  common's `check_chat_text` as official `onPrivateChatReq` and `checkStrUtf8Len` do: 80
  characters (`CONST_VALUE_MP_CHAT_PARAM` slot 1), no control character or emoji; multi runs
  the same check. Friend, ask and blacklist caps come from the pack (036). New tests were seen
  failing first; four in-game checks added, unrun.
- [11-20-2026] (01:52:14) Fix review, against official 3.4: `mp_available` is
  `coop::judge::mp_mode_available`, official `checkMpModeAvailability` as far as built (a plot or
  dreamland dungeon refuses), no longer the applicant check `guest_can_apply`, which refused a host
  with guests, a guest in another world and every login brief (published before the scene exists).
  A scene change that moves it republishes the brief. Tests rewritten to the official meaning and
  seen failing first; the friend list in-game check is reworded, unrun.
- [11-20-2026] (02:09:12) Second fix review: `mp_mode_available` also refuses in a dungeon official
  `isBanMpModeDungeon` bans (`DUNGEON_ROGUELIKE`, `DUNGEON_ROGUE_DIARY`, `DUNGEON_MIST_TRIAL`, its
  type mask `0x2004040000`), test extended and seen failing first; the game glue test list names
  the current tests. No in-game check added: those dungeons open only with their activities.
- [11-20-2026] (12:18:27) From 033 (`fix/game-mp-mode-available`): the brief's move detection is now
  the `IsMpModeAvailable` prop's `PropChanged` (033 refreshes the prop on a scene change and on
  quest state changes), replacing `mark_moved_availability` and `LastPublished.mp_available`; the
  brief still computes `mp_mode_available` at each publish, which now includes the co-op blocking
  quests. Test `only_a_published_availability_that_no_longer_holds_has_moved` became
  `a_flip_of_the_stored_availability_marks_the_brief_changed`, seen failing first.
- [11-20-2026] (13:41:51) Own profile's `SocialDetail.is_mp_mode_available` built on
  `fix/world-ability-stamina-and-own-mp-detail`: the own detail's brief takes it from
  player-core's `prop(.., PlayerProp::IsMpModeAvailable)` (official `getMpModeAvailabilty() == 0`).
  Test `the_own_detail_carries_the_players_co_op_availability`, seen failing on a `todo!()` stub
  first. In-game check on the `src/profile.rs` entry. Not run in-game.
- [11-20-2026] (16:50:10) On `fix/world-scene-stale-entities-and-server-card`: the 7.2 client did
  not open the server contact's profile card, whose detail had no level, world level or picture
  id while a player's did. The contact's detail now carries level 60, world level 8 and the
  picture its head avatar unlocks (1 for the default 10000005), read from the pack's
  `ProfilePictureExcelConfigData`; the crate depends on `open-shen-resources` for the row type.
  Tests `the_contacts_detail_comes_from_its_profile` (extended) and
  `the_contacts_picture_is_zero_when_its_avatar_has_none`, seen failing on a `todo!()` stub
  first. The friend list brief is unchanged. Not run in-game.
- [11-21-2026] (02:10:21) On `feat/feature-craft-social-leftovers`: `GetFriendShowAvatarInfoReq`
  answers the own uid (Profiles of others), test-first on `todo!()` stubs. The other-uid path stays
  open: it crosses `open-shen-common` or the transport's multi protocol and catalogue and the game's
  social glue, none of which this branch could touch. Agent pick: another uid answers `FAIL`
  until then. In-game check on `src/showcase.rs`, unticked.
- [11-21-2026] (02:44:33) On `feat/feature-craft-social-leftovers`, review fixes: `show_avatar_info` sends only
  the friendship `exp_level`, as official `FetterComp::toShowAvatarInfo`, pinned in
  `a_show_avatar_info_carries_the_avatar_its_weapon_and_the_max_stamina` (seen failing first on
  a stored `AvatarFetter`). Tests and In-game lists catch up with `showcase.rs` and its index
  entry; the `excel_info` note names the unread `AvatarRow` hashes, with an open task for them.
- [11-21-2026] (14:58:18) `GetBeyondPlayerInfoReq` (25656), sent by the 7.2 friends list for its
  friends' Miliastra Wonderland ("Beyond") real-time data, joins the requests answered empty
  (human answer 2026-11-21: a dull response): `GetBeyondPlayerInfoRsp` (22697) with `SUCC`, the
  request's `reason` echoed and no player info. Both are new base commands (1769, 1770) with their
  7.2 numbers checked in the 7.2 client (009). Wiring only, no unit test; one unticked in-game
  check on `friends.rs`: open the friends list, no undecodable frame.
- [11-21-2026] (21:09:55) On `fix/feature-friend-last-online-day` (human report: a friend who
  logged out the same afternoon at UTC-5 read "Last online 1 day(s) ago", official reads
  "Today"): no code change. The client (6.7 static evidence, its friend brief struct holds no
  `last_active_time`) shows `param` alone, 0 as `UI_FRIEND_OFFLINE_WITHIN24H` ("Today"), else
  `UI_FRIEND_OFFLINE_OVER24H` with `param` as the days. Official 3.4 `getPlayerOnlineStatus`
  counts midnights (`getTimeDay(t, 0)`) in the game server host's own time zone (`gmtoff`, read
  once by `TimeUtils::init`), with no configured offset and nothing sent to the client; here that
  zone is `[game.daily] utc_offset_minutes`, which the report's run left at 0, so UTC midnight
  counted. `last_active_time` is the logout publish, as official `fillBasicBriefData`. Agent
  pick: the default stays 0 (official has no offset setting to copy); a region at UTC-5 sets
  -300. One unticked in-game check on `src/profile.rs`; not run in-game.
- [11-22-2026] (11:13:45) Task boxes synced with main (proto submodule `f8f732e`): the 7.2 command
  id task ticked; all nine requests carry a `cmd_id` in
  `crates/open-shen-proto/v72/proto/cmd_social.proto`. Left open: another uid's
  `GetFriendShowAvatarInfoReq` and `ShowAvatarInfo.excel_info`. Docs only.
- [11-22-2026] (23:46:20) `ShowAvatarInfo.excel_info` built on
  `feat/feature-social-show-avatar-excel-info` as official `Avatar::fillAvatarExcelInfo`: 017's
  `AvatarRow` reads the four prefab and controller path hashes (pinned on Ayaka by the real pack
  test), `showcase::excel_info` copies them and `combatConfigHash`, and an avatar with no row
  carries an empty `excel_info`. Tests seen failing on `todo!()` and `serde(skip)` first. The new
  in-game check is unticked. Official also fills `excel_info` on `AvatarInfo` and
  `SceneAvatarInfo`; neither is this plan's.
- [11-23-2026] (02:42:27) Another uid's `GetFriendShowAvatarInfoReq` built on
  `feat/feature-social-friend-show-avatar` as designed in Profiles of others: the 7042 limit from
  the pack's `CONST_VALUE_REQ_FRIEND_AVATAR_TIME_LIMIT` (runtime only, milliseconds, agent read of
  the missing getter), `SocialCall` `ShowAvatars` to `social.brief.avatars` on the shown player's
  partition, multi's `PLAYER_NOT_EXIST` and 7034 refusals, and the `ShowAvatarInfo` list published
  with every brief (`UpdatePlayerBriefNotify.show_avatars`, stored in `BriefBin`).
  `SHOW_AVATAR_DETAILS` and `shows_avatar_details` moved to `open-shen-common`; `Retcode` gained
  `PLAYER_NOT_SHOW_AVATAR` and `REQ_FRIEND_AVATAR_FREQUENTLY`. The handler is an `on_notify` now.
  New tests seen failing on `todo!()` first, except the partition test, written with its one
  match arm. Agent pick: the list goes out with every brief publish, official only at login,
  logout and the PS-only co-op toggle. `GetFriendShowNameCardInfoReq` stays open (no 7.2 id).
  New in-game checks unticked; not run in-game.
- [11-23-2026] (03:45:00) Fix review on `feat/feature-social-friend-show-avatar`: the published
  list keeps an owned avatar whose `AvatarInfo` cannot be built, with only its `avatar_id`, as
  official appends the entry before `toShowAvatarInfo` fails, and leaves out only an unowned one;
  both log at `debug!`, not `warn!` on every publish. The notify's and `BriefBin`'s
  `show_avatars` are common's `ShowAvatarBlobs` message, so an older game's publish keeps the
  stored list and a row from before the list answers `FAIL` (-1, official's failed details read)
  instead of an empty list. Tests
  `the_published_show_avatars_keep_one_that_cannot_be_filled_partly_filled`,
  `a_brief_bin_from_before_the_show_avatars_decodes_without_them`,
  `a_publish_from_an_older_game_keeps_the_stored_show_avatars` and
  `a_brief_row_from_before_the_show_avatars_answers_fail` seen failing first. Not run in-game.
- [11-24-2026] (02:23:02) In-game R13-2 on `fix/game-ingame-lead3-fails`: the 7.2 client's
  `GetPlayerSocialDetailRsp` handler reads the detail's `birthday` before `name_card_id` and throws
  on an absent one, so the name card page never learned the current card. Both detail builders
  (the brief's and the server contact's) now always send `birthday`, zeroes when unset, as
  official 3.4 `fillSocialDetail` always fills it. Test
  `every_detail_carries_a_birthday_empty_when_unset` seen failing first. In-game check on
  `profile.rs`, not run.
- [11-25-2026] (18:16:28) L11-5 on `fix/multi-brief-login-generation`: briefs are ordered by the
  login generation, not by `last_active_ms`, superseding the stamp in "The game publishes it"
  above. `PlayerBrief` gains `login_epoch` (node's, fixed64) and `sequence`, the game's count
  within it, stamped from 033's per-session `StatusVersion` (the counter the mp status uses, so a
  rebind's new epoch restarts it). Multi drops a brief only when its `(login_epoch, sequence)` is
  below the stored one's, so an older session's late leave never beats a newer login, a restarted
  game's reset count still wins under its newer epoch, and a row from before the fields (0, 0)
  loses to any versioned publish. `last_active_ms` is plain wall time again (`LastPublished` is
  gone): a region clock moved ahead and back (console `clock`) had stored briefs stamped in the
  future, and every later publish was dropped until real time caught up, across relogs and
  restarts. Design: the ordering is a plain multi function (`brief::older`), unit-tested for an
  old session's leave after a new login, a restart's reset count and a pre-version row; the game
  stamp gets one test; the end to end is an in-game check on MP-4. The co-op search's 140 in the
  same report is not the brief: `GetOnlinePlayerInfoReq` reads 033's mp directory, which already
  orders by login epoch, and uid 100000012 was unlisted because prop `IS_MP_MODE_AVAILABLE` went
  to 0 after a console `quest` (official deletes the mp status of an unenterable player, so 140 is
  official), back to 1 only on the relog's scene entry.
- [11-25-2026] (20:12:55) L11-11 on `fix/world-drown-rsp-emoji-collection`: chat emoji
  favourites are stored, superseding "emoji collections (not planned)" under Scope and their
  entries under "Requests answered empty" (orchestrator decision: store them as official 3.4
  does). Design, from official `SocialHandler::onSetChatEmojiCollectionReq`,
  `onGetChatEmojiCollectionReq` and `PlayerSocialComp`: the component `EmojiCollection
  { emoji_ids: Vec<u32> }` on the player in `chat.rs`; Set refuses a list longer than slot 0 of
  `CONST_VALUE_EMOJI_COLLECT_NUM_LIMIT` (32 in 7.2) with `EMOJI_COLLECTION_NUM_EXCEED_LIMIT`
  (7037, added to `Retcode`) and keeps the stored list, otherwise stores the ids as sent (official
  checks neither ids nor repeats) and answers `SUCC`; a pack without the row refuses any non-empty
  list. Get always carries `chat_emoji_collection_data`, the stored ids or none. A second save
  part, `feature-social/emoji-collection`, scope `Player`, schema 1,
  `changed_on_root::<EmojiCollection>`, holds `ChatEmojiCollectionBin { repeated uint32
  emoji_id_list = 1; }` (official's name), pinned by the crate's `schema.lock`. Unit tests for the
  limit, storing and clearing, the missing row and the save bytes; the relog is an in-game check
  (FEA-351, and PRO-222's). Tests seen failing on `todo!()` first. Not run in-game.
- [11-26-2026] (17:24:07) L16-8 on `fix/feature-friend-online-state` (FEA-81: with the list open
  ~6 min after a friend was kicked, the 7.2 client sent no `GetPlayerFriendListReq` and the friend
  stayed Online). Official 3.4 pushes nothing when a friend goes offline: the friend's state
  reaches a player only in `GetPlayerFriendListRsp` and `SocialDetail` (multi's
  `getPlayerOnlineStatus`); its only friend push on login, `FriendInfoChangeNotify`, carries the
  uid and PSN online id when the platform info changed. The 7.2 client instead polls
  `GetBeyondPlayerInfoReq { player_uid_list, reason 2 }` every 2 s while the list is open, and
  static analysis of the 7.2 client shows the reply handler routing on `reason` (2: the friends
  table) and copying each `BeyondPlayerInfo` (`uid` 1, `online_state` 2, `world_type` 3, the
  Beyond detail oneof at 11) onto the cached player of its uid, with a has-info flag and the time;
  the info's online check is `online_state == ONLINE`. Which of the brief's or this state the list
  row shows was not read. Design: `GetBeyondPlayerInfoReq` moves to `on_notify` and asks multi for
  `Briefs { uids, purpose: Online { reason } }`; the reply answers `GetBeyondPlayerInfoRsp {
  reason, player_info_list }` in request order, the contact always `ONLINE`, a player multi knows
  `ONLINE` or `OFFLINE` from the entry's `online`, a uid multi leaves out left out (the client
  keeps its own), `world_type` `TEYVAT` and no Beyond detail; without multi, the contact alone.
  Served for every `reason`, since each entry only describes its player. The proto gains
  `BeyondPlayerInfo` and the response's list (base 3, 7.2 12). Unit tests: the pure
  `online_states` (contact, online, offline, unknown, order) and the handler's call and answer;
  FEA-81's first check reworded to the poll. Supersedes the 11-21-2026 (14:58:18) "answered
  empty" for this request: the reply still carries no Miliastra Wonderland data (agent, on the
  orchestrator's evidence).
- [11-27-2026] (02:15:49) L19-12 (FEA-81: the poll reply lists a kicked friend with
  `online_state` 0, the open list keeps the row Online). Static analysis of the 7.2 client: the
  `GetBeyondPlayerInfoRsp` handler (0x148DCE300) passes `retcode`, the list and `reason` to the
  social manager (0x1513F2B30), which for reason 2 converts each `BeyondPlayerInfo` (0x1513E6280:
  `online_state` field 2 into the state as sent, `world_type` 3, `uid` 1, the Beyond detail only
  when the oneof is set) and copies it onto the friend of that uid in its reason-2 table, with a
  has-info flag and the time, then raises the friends page's refresh event 2011. Nothing skips a
  default value and no other field or notify is read; the row status helper (0x150AB81C0) shows
  Online for a non-zero state in Teyvat and the last-online text for 0. Our encoding matches, so
  nothing changes on the server. The page's handler for event 2011 (0x14CC02CD0 to 0x14CC025C0)
  redraws only the grid's selected item, and only when an input-mode check passes; every other row
  keeps what it drew until the tab's list is rebuilt (0x14CC00F10 for the friends tab). The
  friends row (0x14CC05FE0) reads the reply's state only while a page flag set from a global
  manager's presence is on (0x14CC10140), otherwise the friend list's own brief state; which one a
  running client uses was not read. FEA-81's check now expects the row to change after a tab
  switch, which rebuilds the list; L18-1 folded into L19-12 (agent).
- [11-27-2026] (13:26:29) `GetPlayerAskFriendListReq` (21795) is answered: the 7.2 friend page
  and both red point holders sent it and never heard back. `BriefPurpose::AskList` lists the
  cached askers through multi's briefs, an ask dealt with in flight left out, multi's retcode
  forwarded (official `onServerGetAskFriendBrief`); a cache not `Ready` is `SVR_ERROR` (agent, as
  the blacklist). The friend list's `ask_friend_list` stays filled (agent pick; official leaves
  it empty). Not built: official's 142 for a closed feature switch, which Open Shen lacks. New
  tests were seen failing on `todo!()` first; FEA-361's in-game check is unticked.
- [11-28-2026] (09:05:02) Coverage sweep of the 15 open items against main
  (`docs/plan-sweep-077-070-009-072-066-050`). No GAP, so no code changed.
  - BLOCKED, kept open, client recovery: `GetFriendShowNameCardInfoReq` (FEA-92); the request has
    no 7.2 command id, only `GetFriendShowNameCardInfoRsp` (211) has one.
  - STALE, the 14 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-78 to FEA-95, where their state lives (FEA-78, FEA-81, FEA-84, FEA-89, FEA-91,
    FEA-93 and FEA-95 have ticked ones there; none was run in this task). The list now names the
    catalogue features per file.
- [11-28-2026] (15:55:00) Client recovery for FEA-92 on `feat/protocol-minigame-command-ids`:
  no 7.2 sender exists for `GetFriendShowNameCardInfoReq`. Of the unmapped commands holding one
  uint32 `uid`, 3017, 5584 and 22624, none is built anywhere: each type is used only by its own
  clone and the client's type table (009). The item moves to a human decision (open question 1).
- [11-30-2026] (03:15:00) On `feat/watcher-kinds-assumed-answers`, FEA-92 retired on the assumed
  answer to open question 1: the 7.2 client sends no `GetFriendShowNameCardInfoReq` and reads a
  friend's shown name cards from `SocialDetail` (FEA-87), so the request stays unhandled and no
  code changed. The task below and the catalogue line say retired; the human confirms.
- [12-03-2026] (06:30:00) On `feat/feature-social-chat-ban`: `PrivateChatReq` checks 033's chat
  ban first (798 with `chat_forbidden_endtime`, nothing sent to multi or the contact). Tests
  `a_banned_sender_is_refused_before_any_other_check_with_the_ban_end` and
  `a_ban_that_has_ended_lets_the_line_through`, seen failing on a `todo!()` stub first. In-game
  check under MP-75, not run.
- [12-05-2026] (06:00:00) Release audit on `fix/social-release-audit` (friends, blacklist,
  remarks, private and co-op chat, profiles, report), against official 3.4:
  - Fixed: `PrivateChatReq` lacked official `onPrivateChatReq`'s own flood check (800, 799 and
    `PlayerChatCDNotify`); it now runs common's `ChatPace` on a count of its own, the contact
    exempt (agent). `SetFriendRemarkNameReq` now trims the remark and refuses a control or four
    byte character with `REMARK_UTF8_ERROR` (7030), as official `checkStrUtf8Len`.
  - Not built, a const slot mapping the sources lack (the getters' bodies are not in them):
    official `checkAskAddFriendFrequency` (`CONST_VALUE_ASK_ADD_FRIEND_FREQUENCY_CONFIG`
    `[20, 1, 100, 5]` in 7.2, past the first slot's asks a day a cooldown of minutes, answered
    `ASK_ADD_FRIEND_CD` with the seconds left; the day's count is saved), the anti-harassment
    daily social request cap (`CONST_VALUE_ANTI_HARASSMENT_CONFIG`, an over-cap ask answered `SUCC`
    and dropped), and the report cooldown (`PlayerReportRsp` 7026 with `cd_time`; the report
    content check).
  - Not built, missing features: the recent co-op players list (official
    `updateRecentMpList` on entering co-op, saved; answered empty here), the per-second pull
    limits on `PullPrivateChatReq` and `PullRecentChatReq` (8905) and the recent list's
    `pull_num` cap; `RemoveBlacklistReq` for a uid not on the list answers `SUCC` where official
    answers 7018 (multi's unblock is idempotent, so nothing changes either way).
  - Review fixes: a backward `time shift` moves both chat paces back (it left them ahead, so
    every line failed 800 for the shifted span); a private line to oneself is `FAIL` before it
    counts; remark and private chat text are trimmed of ASCII whitespace only.
- [12-23-2026] (18:00:00) On `fix/profile-map-friends`, for the 7.3 client.
  - `SocialDetail` read field by field from the client's profile page. Drawn there: nickname,
    remark, level, world level, signature, birthday, picture and its frame, name cards, the showcase
    (level, costume, constellations, element, the two display switches), online state, days
    offline, co-op, relation, achievements (18), Abyss floor, level and stars (19, 20, 35),
    Theater round, difficulty, stars and arcana count (27, 28, 32, 41), friendship count (34,
    drawn as "--" while `data_version` 36 is 0) and Stygian Onslaught (37 to 40).
  - Filled now: 18, 19, 20, 24, 33 to 36, and the shown characters' constellations and element.
    Still empty: the Theater record (082 keeps no season record), 40 (083 open
    question 13), `is_chat_no_disturb`, `ip_code`, the console accounts' ids and platform, and 42
    to 44, whose meaning is not recovered.
  - Design: a figure of a crate above this one is a `BriefStat` a `BriefHooks` function adds, so
    the own detail and the published brief share one source. The game registers the hooks.
  - `GetPlayerSocialDetailReq.param` is the caller's tag: 0 for most pages, 2 on the friend page, 3 in
    the Miliastra Wonderland module, 4 and 5 for two event pages, which drop a reply without theirs. It is echoed.
  - The NullReferenceException on the friends page came from `GetBeyondPlayerInfoRsp`: the client
    reads `byd_player_detail_online_info` of each online row unchecked.
  - The in-game checks under FEA-79 and FEA-432 are not run.
  - The picture's frame is filled since `SetPlayerHeadFrameReq` is handled (ACC-394, not run).
