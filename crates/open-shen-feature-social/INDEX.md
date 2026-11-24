# Index of `open-shen-feature-social/`

Social for one world task (plan 066): friends, requests, the blacklist and remarks through
multi's social service, profiles and the showcase, private chat, and the server contact that the
game's chat commands talk through.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_social`.
- `proto/save.proto`: Save message `ShowcaseCompBin`; pinned by `proto/schema.lock`.
- `src/cache.rs`: `SocialCache` (friend, asker and blacklist uids, runtime only, fetched on every
  spawn, again after a failed fetch, and a stale fetch dropped by `generation`), `CacheState`,
  `is_friend`, `is_blocked`, `blacklist`.
- `src/call.rs`: The multi intent `SocialCall` with `SocialRequest` (`ShowAvatars` among them),
  `Deal`, `BriefPurpose`, `ChatBody`; the answers `SocialReply`, `FriendRecord`, `BriefEntry`,
  `RecentChat`, `SocialPush`; `on_social_reply` and `on_social_push`, which the game calls.
- `src/chat.rs`: `PrivateChatReq` (the contact's lines stay here: echo, `PrivateChatRsp`, then
  `ContactMessage`; a player's go to multi, echoed with multi's sequence before the response;
  local friend checks and common's `check_chat_text`, the official 80 characters with no control
  character or emoji), `PullPrivateChatReq`, `PullRecentChatReq` (the contact's last
  line first, then each conversation's), `ReadPrivateChatReq`, the chat push, and the emoji
  collection requests answered empty.
  - [ ] **In-game:** open the server contact's chat twice; the gate trace shows one
    `ReadPrivateChatReq` and `ReadPrivateChatRsp` pair per open and no resends.
  - [x] **In-game:** send the server contact a line of only spaces; no command runs and no reply
    arrives.
  - [x] **In-game:** with `command.*` granted, send the server contact `help`; the line shows as
    sent, and the reply lists the commands as chat messages from the contact.
  - [x] **In-game:** with `command.give` granted, send the server contact `give 104003 10`; the
    reply says `gave 10 x 104003` and ten of item 104003 reach the bag without a relog.
  - [ ] **In-game:** send the server contact a sticker; the client shows the send failed and no
    command runs.
  - [x] **In-game:** type a line of 81 characters to the server contact; the client's field stops
    at 80, or the send shows the client's too-long message. A line of exactly 80 is answered. If
    the client allows a longer line, `CHAT_TEXT_MAX_CHARS` is the wrong slot of the const row.
  - [ ] **In-game:** send the server contact a line holding an emoji from the system keyboard;
    the send fails with the client's unsupported-content message and no command runs.
  - [x] **In-game:** once the protocol repository maps the 7.2 `AskAddFriendReq`, with two friends A
    and B online, chat both ways with text and a sticker; each line appears once on each side, and
    after a relog the history pulls back in order.
  - [ ] **In-game:** with A and B friends and B offline, A sends B two lines; after B logs in, the
    recent chat list shows A's last line unread and opening it pulls both.
- `src/contact.rs`: `SERVER_CONTACT_UID` (99), `ContactProfile`, `ContactChat` (the last 100
  lines, runtime only), the `ContactMessage` intent, `reply` and the shared `record`.
- `src/friends.rs`: `GetPlayerFriendListReq` (record refetch, then briefs: the contact first,
  friends, askers; the contact alone without multi), `AskAddFriendReq`, `DealAddFriendReq`
  (`DealAddFriendRsp` alone), `DeleteFriendReq`, `AddBlacklistReq`, `RemoveBlacklistReq`,
  `GetPlayerBlacklistReq` (`SVR_ERROR` until the cache is filled), `SetFriendRemarkNameReq`
  (`MAX_REMARK_CHARS`), the friend pushes, `GetRecentMpPlayerListReq`, `PlayerReportReq` and
  the 7.2 `GetBeyondPlayerInfoReq` (`reason` echoed, no player info) answered empty, as is
  `GetBeyondPlayerSocialInfoReq` (`param` echoed).
  - [x] **In-game:** open the friend list; the server contact is first, online, with the
    `[game.console]` nickname, head icon and name card.
  - [ ] **In-game:** open the friends list; the gate trace shows `GetBeyondPlayerInfoReq`
    answered by `GetBeyondPlayerInfoRsp` and no undecodable frame.
  - [ ] **In-game:** with two accounts on one server, A asks B; B gets the request badge and sees A
    in the request list (read from the friend list's `ask_friend_list`), accepts, and both lists
    show each other online.
  - [ ] **In-game:** B rejects a request from A; it leaves B's request list and A is not added.
  - [ ] **In-game:** with a friend logged out, keep the friend list open; within a few minutes the
    client re-requests it and the friend shows offline without reopening the list.
  - [ ] **In-game:** log a friend out, then open the list the next day; the friend shows offline
    for one day (`param`).
  - [ ] **In-game:** friend B logs in alone in their own world; A's friend list offers to join B's
    world. B joins a third account C's world; A's list still offers it (official). B enters a story
    quest domain; A reopens the list and it no longer offers it; after B leaves the domain the
    offer returns.
  - [ ] **In-game:** A deletes friend B; B's list drops A without a relog.
  - [ ] **In-game:** set a friend remark of 20 characters, then try 21; the client's own field
    stops at its limit and the stored remark matches what the client sent. If the client allows
    more than 20, raise `MAX_REMARK_CHARS` to the client's limit.
  - [ ] **In-game:** block a friend; both lists drop each other and the blacklist page shows the
    blocked player, and removing them from it empties the page.
- `src/lib.rs`: `PLUGIN` (`feature-social`).
- `src/profile.rs`: `brief` (the `PlayerBrief` the game publishes, `SHOW_AVATAR_DETAILS` stat),
  briefs to `FriendBrief` and `SocialDetail` (`is_mp_mode_available` from the brief's
  `mp_available`, the own detail's from the `IsMpModeAvailable` prop), `GetPlayerSocialDetailReq`
  (own, the contact's at level 60 and world level 8 with its head avatar's picture, or multi's
  brief; `PLAYER_NOT_EXIST`). Every detail carries `birthday`, zeroes when unset.
  - [x] **In-game:** on a fresh account with no birthday set, open Paimon menu > edit profile >
    Change Namecard; the default card 210001 is marked current, and the gate trace of the login's
    `GetPlayerSocialDetailRsp` shows `birthday` present.
  - [ ] **In-game:** open your own profile card while in a story quest domain; the co-op state
    shows unavailable; after leaving the domain it shows available again.
  - [ ] **In-game:** open the server contact's profile card; it shows the contact's nickname,
    signature, head icon and name card.
  - [ ] **In-game:** change the signature with a friend online; the friend reopens this profile and
    sees the new signature.
  - [ ] **In-game:** change the profile picture with a friend online; the friend's list and this
    profile card show it.
  - [ ] **In-game:** open the profile card of a friend who is offline; it shows their last
    published nickname, levels, signature and name card, and the days since they logged out, as the
    friend list does.
  - [ ] **In-game:** with `[game.daily] timezone = "Etc/GMT+5"`, log friend B out in the
    afternoon at UTC-5, then after 00:00 UTC but before midnight at UTC-5 open A's friend list; B
    reads "Today". With `timezone = "UTC"` the same list reads "Last online 1 day(s) ago".
    No waiting: log B out, restart the server with a zone that puts a midnight between the
    logout and now (1 day), then with one that doesn't ("Today"); the logout time is stored.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/save.rs`: `SHOWCASE`, the `feature-social/showcase` save part.
- `src/showcase.rs`: `Showcase`, `Visibility`, `MAX_SHOW_AVATARS`, `MAX_SHOW_NAME_CARDS`, the
  official 3.4 checks, `UpdatePlayerShowAvatarListReq` and `UpdatePlayerShowNameCardListReq`, the
  `ShowcaseChanged` event; `show_avatar_info` (a shown avatar's `ShowAvatarInfo`, its `excel_info`
  from the `AvatarRow` hashes), `show_avatar_info_list` (what the brief publish carries to multi: an
  unowned avatar left out, an unfillable one kept with its id only) and `GetFriendShowAvatarInfoReq`
  (the own uid from this world, another through multi's `ShowAvatars` after the
  `CONST_VALUE_REQ_FRIEND_AVATAR_TIME_LIMIT` check).
  - [ ] **In-game:** showcase two characters, open your own profile card and open a showcased
    character's details; its level, stats, weapon and artifacts match the character screen.
  - [ ] **In-game:** show sixteen name cards, relog; the profile card shows them in the chosen
    order and the client offers no seventeenth slot.
  - [ ] **In-game:** choose four showcase characters; another player opening this profile sees them
    in that order.
  - [ ] **In-game:** with two accounts, B shows avatar details and showcases two characters; A
    opens B's profile card and a showcased character; its level, stats, weapon and artifacts
    match B's character screen, and again after B logs out.
  - [ ] **In-game:** B hides the avatar details; A opens B's profile card and taps a showcased
    character; the client shows its details-hidden message (7034), not an empty panel.
  - [ ] **In-game:** A opens two of B's showcased characters within half a second; the gate
    trace shows the second answered `REQ_FRIEND_AVATAR_FREQUENTLY` (7042) and the client shows
    no broken panel.
  - [ ] **In-game:** showcase twelve characters; the client accepts them and offers no thirteenth
    slot.
  - [ ] **In-game:** showcase a character and the Traveler, open your own profile card and each
    one's details; both show their character model, not a blank or placeholder.
- `src/testing.rs`: Test-only helpers: the pushed calls, a filled cache, briefs, the packets sent,
  a registry world whose player owns given avatars.
