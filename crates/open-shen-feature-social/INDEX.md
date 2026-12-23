# Index of `open-shen-feature-social/`

Social for one world task (plan 066): friends, requests, the blacklist and remarks through
multi's social service, profiles and the showcase, private chat, and the server contact that the
game's chat commands talk through.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_social`.
- `proto/save.proto`: Save messages `ShowcaseCompBin` and `ChatEmojiCollectionBin`; pinned by
  `proto/schema.lock`.
- `src/call.rs`: The multi intent `SocialCall` with `SocialRequest` (`ShowAvatars` among them),
  `Deal`, `BriefPurpose`, `ChatBody`; the answers `SocialReply`, `FriendRecord`, `BriefEntry`,
  `RecentChat`, `SocialPush`; `on_social_reply` and `on_social_push`, which the game calls.
- `src/chat/contact.rs`: `SERVER_CONTACT_UID` (99), `ContactProfile`, `ContactChat` (the last 100
  lines, runtime only), the `ContactMessage` intent, `reply` and the shared `record`.
- `src/chat/mod.rs`: `PrivateChatReq` (a player under a chat ban gets 798 with its end first; the
  contact's lines stay here: echo, `PrivateChatRsp`, then
  `ContactMessage`; a player's go to multi, echoed with multi's sequence before the response;
  local friend checks and common's `check_chat_text`, the official 80 characters with no control
  character or emoji; `PrivateChatPace`, common's `ChatPace` apart from the world channel's, the
  contact exempt), `PullPrivateChatReq`, `PullRecentChatReq` (the contact's last
  line first, then each conversation's), `ReadPrivateChatReq`, the chat push, and the emoji
  favourites (`EmojiCollection`, `GetChatEmojiCollectionReq`, `SetChatEmojiCollectionReq` with
  official 3.4's `CONST_VALUE_EMOJI_COLLECT_NUM_LIMIT` check); a player's text line passes the
  `chat.send` check after trimming (a denial is `FAIL`, a rewrite is trimmed and checked again)
  and raises `PrivateChatSent` once handed to multi, while a plugin listens.
- `src/chat/stranger.rs`: Miliastra Wonderland stranger chat, not carried: `PullStrangerChatReq`
  answered empty, `StrangerChatReq` and `PlayerSetStrangerChatSettingReq` `FEATURE_CLOSED`.
- `src/friends/cache.rs`: `SocialCache` (friend, asker and blacklist uids, runtime only, fetched on
  every spawn, again after a failed fetch, and a stale fetch dropped by `generation`), `CacheState`,
  `is_friend`, `is_blocked`, `blacklist`.
- `src/friends/mod.rs`: `GetPlayerFriendListReq` (record refetch, then briefs: the contact first,
  friends, askers; the contact alone without multi), `GetPlayerAskFriendListReq` (the cached
  askers' briefs, `SVR_ERROR` until the cache is filled), `AskAddFriendReq`, `DealAddFriendReq`
  (`DealAddFriendRsp` alone), `DeleteFriendReq`, `AddBlacklistReq`, `RemoveBlacklistReq`,
  `GetPlayerBlacklistReq` (`SVR_ERROR` until the cache is filled), `SetFriendRemarkNameReq`
  (trimmed, common's `check_utf8_len` up to `MAX_REMARK_CHARS`), the friend pushes, the 7.2
  `GetBeyondPlayerInfoReq` poll (`reason` echoed, each uid's online state from multi's briefs,
  the contact online), and
  `GetRecentMpPlayerListReq`, `PlayerReportReq` and `GetBeyondPlayerSocialInfoReq` (`param`
  echoed) answered empty.
- `src/lib.rs`: `PLUGIN` (`feature-social`).
- `src/profile/mod.rs`: `brief` (the `PlayerBrief` the game publishes), `BriefHooks` (the figures of
  crates above, each a `BriefStat`),
  briefs to `FriendBrief` and `SocialDetail` (`is_mp_mode_available` from the brief's
  `mp_available`, the own detail's from the `IsMpModeAvailable` prop), `GetPlayerSocialDetailReq`
  (own, the contact's at level 60 and world level 8 with its head avatar's picture, or multi's
  brief; `PLAYER_NOT_EXIST`). Every detail carries `birthday`, zeroes when unset.
- `src/profile/showcase.rs`: `Showcase`, `Visibility`, `MAX_SHOW_AVATARS`, `MAX_SHOW_NAME_CARDS`,
  the official 3.4 checks, `UpdatePlayerShowAvatarListReq` and `UpdatePlayerShowNameCardListReq`,
  the `ShowcaseChanged` event; `show_avatar_info` (a shown avatar's `ShowAvatarInfo`, its
  `excel_info` from the `AvatarRow` hashes), `show_avatar_info_list` (what the brief publish carries
  to multi: an unowned avatar left out, an unfillable one kept with its id only) and
  `GetFriendShowAvatarInfoReq` (the own uid from this world, another through multi's `ShowAvatars`
  after the `CONST_VALUE_REQ_FRIEND_AVATAR_TIME_LIMIT` check).
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/save.rs`: `SHOWCASE` and `EMOJI_COLLECTION`, the `feature-social/showcase` and
  `feature-social/emoji-collection` save parts.
- `src/testing.rs`: Test-only helpers: the pushed calls, a filled cache, briefs, the packets sent,
  a registry world whose player owns given avatars.
