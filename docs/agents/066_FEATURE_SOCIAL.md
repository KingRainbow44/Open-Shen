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
  proto/save.proto   ShowcaseCompBin
  src/lib.rs         PLUGIN
  src/contact.rs     SERVER_CONTACT_UID, ContactProfile, ContactChat, ContactMessage, reply
  src/cache.rs       SocialCache, is_friend, is_blocked
  src/showcase.rs    Showcase, validation, show list and detail handlers, brief
  src/call.rs        SocialCall, SocialRequest, SocialReply, on_social_reply
  src/friends.rs     friend, blacklist and remark handlers
  src/chat.rs        private chat handlers, pushes
  src/retcode.rs     SocialError to Retcode
  src/save.rs        SHOWCASE PersistEntry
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

1. Text only; an icon gets `PRIVATE_CHAT_CONTENT_NOT_SUPPORTED`. The text is trimmed, as the
   official 3.4 `onPrivateChatReq` does: empty is `RPIVATE_CHAT_INVALID_CONTENT_TYPE`, past 500
   characters `PRIVATE_CHAT_CONTENT_TOO_LONG` (agent cap: the official limit is
   `MpChatTextMaxLen`, whose `CONST_VALUE_MP_CHAT_PARAM` slot is not recovered). A refused line
   is neither kept nor pushed.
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
  `a_line_past_500_characters_is_too_long_after_the_trim`,
  `reading_the_contacts_chat_succeeds_and_another_uid_is_not_a_friend`,
  `a_chat_to_another_uid_is_not_a_friend`,
  `contact_replies_follow_the_echo_and_the_response`, `contact_history_keeps_the_last_100_lines`,
  `the_friend_list_holds_the_online_contact_first`, `pulling_the_contact_returns_its_last_lines`,
  `the_recent_list_carries_the_contacts_last_line`.

Not built in M2: the cache, showcase, briefs, friend requests, the blacklist, remarks, social
detail (also for the contact), chat with players, emoji collections and the save part.

### The cache

```rust
#[derive(Component, Debug, Default)]
pub struct SocialCache {
    state: CacheState,
    friends: BTreeSet<Uid>,
    blacklist: BTreeSet<Uid>,
    pending_asks: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheState { #[default] Empty, Loading, Ready, Failed }

pub fn is_friend(world: &World, player: Entity, other: Uid) -> bool;   // the contact counts
pub fn is_blocked(world: &World, player: Entity, other: Uid) -> bool;
/// Read by 032 to hand 071 the blacklist; empty until the cache is `Ready`.
pub fn blacklist(world: &World, player: Entity) -> Vec<Uid>;
```

`PlayerPhase::Spawned` sets `Loading` and pushes `SocialCall { FetchRecord }`; the reply fills
the sets. Pushes and replies keep it current (below). It is never saved: co-op, match and chat
checks read it, and briefs are always fetched per request (036).

### The showcase

```rust
#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub struct Showcase {
    pub avatars: Vec<AvatarId>,
    pub avatar_details: Visibility,
    pub name_cards: Vec<u32>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility { Shown, #[default] Hidden }

pub const MAX_SHOW_AVATARS: usize = 12;
pub const MAX_SHOW_NAME_CARDS: usize = 16;
pub const MAX_REMARK_CHARS: usize = 20;      // in-game check below

pub(crate) fn check_show_avatars(ids: &[AvatarId], owned: &dyn Fn(AvatarId) -> bool)
    -> Result<(), Retcode>;
pub(crate) fn check_show_name_cards(ids: &[u32], unlocked: &BTreeSet<ItemId>)
    -> Result<(), Retcode>;
```

The official `PlayerSocialCompBin` holds these lists next to the signature and name card; here
054 owns the profile fields and this crate only the lists (agent, per 054's scope).

Requests, each `on_request`, each emitting `ShowcaseChanged { uid }` on success:

- `UpdatePlayerShowAvatarListReq { show_avatar_id_list, is_show_avatar }`: owned avatars (056
  `avatar::by_id`), no repeats (`SOCIAL_UPDATE_SHOW_LIST_REPEAT_ID`), at most
  `MAX_SHOW_AVATARS` (`FAIL`).
- `UpdatePlayerShowNameCardListReq { show_name_card_id_list }`: in 054's `Profile.name_cards`
  (`NAME_CARD_NOT_UNLOCKED`), no repeats, at most `MAX_SHOW_NAME_CARDS`.

The game publishes the brief (036's `UpdatePlayerBriefNotify`) built by
`brief(world, player) -> PlayerBrief` from 054's `Profile`, `PlayerLevel`, `WorldLevel` and
`Showcase`, on login, on logout, after each `ShowcaseChanged` and after 054's `ProfileChanged`.

### Calls to multi

One intent type carries every social request, so the game needs one executor (agent):

```rust
#[derive(Clone, Debug)]
pub struct SocialCall { pub uid: Uid, pub ctx: Option<HandlerCtx>, pub request: SocialRequest }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocialRequest {
    FetchRecord,                                     // social.friend.list
    Ask { to: Uid },                                 // social.friend.ask
    Deal { from: Uid, accept: Deal },                // social.friend.deal
    Delete { other: Uid },                           // social.friend.delete
    Block { other: Uid },                            // social.block.add
    Unblock { other: Uid },                          // social.block.remove
    Remark { other: Uid, remark: String },           // social.friend.remark
    Briefs { uids: Vec<Uid>, purpose: BriefPurpose },// social.brief.get
    SendChat { to: Uid, body: ChatBody },            // social.chat.send
    PullChat { peer: Uid, before: Option<u32>, count: u32 },   // social.chat.pull
    PullRecent { count: u32 },                       // social.chat.recent
    ReadChat { peer: Uid },                          // social.chat.read (topic, no reply)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deal { Accept, Reject }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BriefPurpose { FriendList, AskList, Blacklist, Detail, ShowAvatars, ShowNameCards }

pub fn on_social_reply(world: &mut World, player: Entity, ctx: Option<HandlerCtx>,
    reply: Result<SocialReply, Retcode>);
pub fn on_social_push(world: &mut World, player: Entity, push: SocialPush);
```

`SocialReply` and `SocialPush` mirror 036's replies and `SocialPushNotify`, with briefs already
turned into `FriendBrief` by the game glue (which also sets `online_state` from the reply's
locate result). The glue maps 036's `SocialError` through `retcode.rs`:

| `SocialError` | Retcode |
|---|---|
| `SelfTarget` | `CANNOT_ADD_SELF_FRIEND` |
| `NoSuchPlayer` | `PLAYER_NOT_EXIST` |
| `AlreadyFriends` | `PLAYER_ALREADY_IS_FRIEND` |
| `TargetBlocked` | `BLACKLIST_PLAYER_CANNOT_ADD_FRIEND` |
| `BlockedByTarget` | `IN_TARGET_BLACKLIST` (multi answers ask with success instead, 036) |
| `OwnListFull` | `FRIEND_COUNT_EXCEEDED` |
| `TargetListFull` | `TARGET_FRIEND_COUNT_EXCEED` |
| `TargetAsksFull` | `ASK_FRIEND_LIST_FULL` |
| `NoRequest` | `PLAYER_NOT_ASK_FRIEND` |
| `NotFriends` | `NOT_FRIEND` |

### Friends, requests, blacklist

All `on_notify`, answered from `on_social_reply` with `Outbox::respond`; local checks run first
and answer at once.

- `GetPlayerFriendListReq`: `Briefs { FriendList }` over the friend set (multi's list reply
  carries the briefs); `GetPlayerFriendListRsp { friend_list }` with the contact first.
- `GetPlayerAskFriendListReq`: the ask list with briefs.
- `AskAddFriendReq { target_uid }`: local: not self, not the contact, not already a friend, not in
  own blacklist; then `Ask`. `AskAddFriendRsp { retcode, target_uid }`.
- `DealAddFriendReq { target_uid, deal_add_friend_result_type }`: `Deal`; on accept the reply
  adds to `friends`, decrements `pending_asks`, sends `AddFriendNotify`, then the response.
- `DeleteFriendReq { target_uid }`: `Delete`; reply removes, response.
- `AddBlacklistReq`, `RemoveBlacklistReq`: `Block`, `Unblock`; the reply edits both sets (a block
  also removes the friend).
- `GetPlayerBlacklistReq`: `Briefs { Blacklist }`.
- `SetFriendRemarkNameReq { uid, remark_name }`: friends only, remark at most
  `MAX_REMARK_CHARS` characters; `Remark`.

Pushes: `FriendAsked` increments `pending_asks` and sends `AskAddFriendNotify`; `FriendAdded`
inserts and sends `AddFriendNotify`; `FriendRemoved` removes and sends `DeleteFriendNotify`.

Online state is a snapshot taken when a list is fetched (the glue's locate). The client
re-requests the friend list every few seconds to minutes, so the snapshot stays current without
any presence push or node subscription.

### Profiles of others

- `GetPlayerSocialDetailReq { uid }`: own uid answers from local state; the contact from
  `ContactProfile`; otherwise `Briefs { Detail }` and `SocialDetail` filled from the brief
  (nickname, levels, signature, name card, birthday, showcases, `is_friend`, `remark_name`,
  stats from `BriefStat`). Unknown uid is `PLAYER_NOT_EXIST`.
- `GetFriendShowAvatarInfoReq { uid }`, `GetFriendShowNameCardInfoReq { uid }`: the brief's
  showcases; a hidden showcase answers an empty list.

### Private chat

- `PrivateChatReq { target_uid, text | icon }`: the contact path above; otherwise local checks:
  friend (`PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`), neither side blocked, text non-empty and at most
  500 bytes (`PRIVATE_CHAT_CONTENT_TOO_LONG`, 036's `chat_text_max_bytes`); then `SendChat`.
  The reply sends `PrivateChatNotify` with the stored `ChatInfo` (sequence and time from multi)
  to the sender, then `PrivateChatRsp`.
- Push `ChatReceived { message }`: `PrivateChatNotify` to the recipient.
- `PullPrivateChatReq { target_uid, from_sequence, pull_num }`: `PullChat`, `pull_num` capped at
  100; `PullRecentChatReq { pull_num, begin_sequence }`: `PullRecent`, with the contact's last
  line added to the recent list.
- `ReadPrivateChatReq { target_uid }`: `ReadChat` (topic, fire and forget) and an immediate
  `ReadPrivateChatRsp`.

Chat answers that read multi time out with 036's 5 s request timeout; the glue answers
`SVR_ERROR`.

### Requests answered empty

`GetChatEmojiCollectionReq` (empty), `SetChatEmojiCollectionReq` (`SUCC`, not stored),
`GetRecentMpPlayerListReq` (empty), `PlayerReportReq` (`SUCC`, logged at `info!` with both uids
and the reason, agent).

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

`ShowcaseCompBin` is in 010's lock file with the other save messages.

Signature, name card, unlocks and birthday are saved by 054 (`player-core/basic`).

Friends, asks, blacklist, remarks and chat are multi's (036); `SocialCache` and `ContactChat`
are runtime only.

## Events and intents

Published: `ShowcaseChanged { uid }` (the game publishes the brief). Pushed: `SocialCall` (game
executes through `ServerCalls`, 036), `ContactMessage` (034 executes). Consumed:
`PlayerEventKind::ProfileChanged` (054, brief publish), `PlayerPhase::Spawned`. Called by the
game: `on_social_reply`, `on_social_push`, `contact::reply`, `brief`.

## Packets

Handled: `GetPlayerFriendListReq`, `GetPlayerAskFriendListReq`, `AskAddFriendReq`,
`DealAddFriendReq`, `DeleteFriendReq`, `AddBlacklistReq`, `RemoveBlacklistReq`,
`GetPlayerBlacklistReq`, `SetFriendRemarkNameReq`, `GetPlayerSocialDetailReq`,
`GetFriendShowAvatarInfoReq`, `GetFriendShowNameCardInfoReq`, `UpdatePlayerShowAvatarListReq`,
`UpdatePlayerShowNameCardListReq`, `PrivateChatReq`, `PullPrivateChatReq`, `PullRecentChatReq`,
`ReadPrivateChatReq`, and the four answered empty. The profile requests (signature, name card,
birthday, unlocked name cards) are 054's.

Sent: the responses, `AskAddFriendNotify`, `AddFriendNotify`, `DeleteFriendNotify`,
`PrivateChatNotify`.

Orderings: a sent chat line reaches the sender as `PrivateChatNotify` before `PrivateChatRsp`
(the official `internalSendPrivateChat` notifies first). A command to the contact gives echo,
response, then the answer lines. An accepted request gives `AddFriendNotify` before
`DealAddFriendRsp`.

## Data

None read here directly. Showcase validation goes through 056 (owned avatars) and 054 (unlocked
name cards). Friend, request and blacklist caps are multi's (036, `[multi.social]`).

## Tests

Unit tests:

- `contact.rs`: `the_contact_uid_is_below_the_first_player_uid`,
  `a_chat_to_the_contact_pushes_a_contact_message_and_no_social_call`,
  `contact_replies_follow_the_echo_and_the_response`,
  `the_contact_cannot_be_deleted_or_blocked`, `contact_history_keeps_the_last_100_lines`.
- `showcase.rs`: `show_avatars_reject_repeats_and_unowned_avatars`,
  `show_avatars_over_the_limit_are_refused`, `a_seventeenth_name_card_is_refused`,
  `a_locked_name_card_cannot_be_shown`,
  `the_brief_carries_the_showcase_in_display_order`.
- `friends.rs` (in-process world, intents captured): `asking_yourself_answers_at_once`,
  `a_remark_over_twenty_characters_is_refused`,
  `asking_a_friend_answers_already_friends_without_calling_multi`,
  `an_accept_reply_adds_the_friend_and_notifies_before_the_response`,
  `a_block_reply_removes_the_friend_from_the_cache`.
- `retcode.rs`: `every_social_error_maps_to_a_retcode_that_exists_in_the_protocol`.
- `chat.rs`: `chat_to_a_non_friend_is_refused_locally`,
  `chat_text_over_500_bytes_is_too_long`, `a_sent_line_is_echoed_before_the_response`.
- `save.rs`: `showcase_round_trips`, `showcase_matches_golden_bytes`,
  `a_save_without_the_part_loads_an_empty_hidden_showcase`.

In-game checks, on `crates/open-shen-feature-social/INDEX.md`:

- [ ] **In-game:** open the friends list; the server contact is first and online; send it a chat
  command and the answer arrives as a chat message from it.
- [ ] **In-game:** choose four showcase characters; another player opening this profile sees
  them in that order.
- [ ] **In-game:** showcase twelve characters and sixteen name cards; the client accepts both and
  offers no thirteenth or seventeenth slot.
- [ ] **In-game:** set a friend remark of 20 characters, then try 21; the client's own field
  stops at its limit and the stored remark matches what the client sent. If the client allows
  more than 20, raise `MAX_REMARK_CHARS` to the client's limit.
- [ ] **In-game:** with a friend logged out, keep the friend list open; within a few minutes the
  client re-requests it and the friend shows offline without reopening the list.
- [ ] **In-game:** with two accounts on one server, A asks B; B gets the request badge, accepts,
  and both lists show each other online.
- [ ] **In-game:** A and B chat both ways; each line appears once on each side, and after a
  relog the history pulls back in order.
- [ ] **In-game:** change the signature with a friend online; the friend reopens this profile
  and sees the new signature.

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

- [ ] Report to the lead: `brief` and the brief publish on `ShowcaseChanged` and `ProfileChanged`
  for 032; the glue's `SocialCall` executor and error table for 036.
- [x] `contact.rs` with its tests first, so 034 can build on it early.
- [x] M2 contact slice: the crate, `friends.rs` and `chat.rs` for the contact only, the 7.2
  `GetPlayerFriendListReq` cmd id and pull response fields, `INDEX.md` with its in-game items.
- [ ] `showcase.rs`: validation tests with `todo!()` bodies, then handlers and `brief`.
- [ ] `save.proto`, `save.rs`, golden tests.
- [ ] `cache.rs`, `call.rs`, `retcode.rs`; friend handler tests, then `friends.rs`.
- [ ] Social detail handlers; `chat.rs` tests, then implementation.
- [ ] Create `crates/open-shen-feature-social/INDEX.md` with the in-game items; full gate.

## Open questions

None.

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
