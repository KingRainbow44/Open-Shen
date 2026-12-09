# Grown base requests: social, lantern cards and singles

Context: docs/CATALOGUE.md item PRO-327 says 71 requests the grown base protocol added (outside
`cmd_activity.proto`) have neither a handler nor a stub, 48 of them with a 7.2 cmd id, so a 7.2
client sending one waits forever. Find how they were counted: base protos with
`option (open_shen.command)` live under crates/open-shen-proto (submodule; base/proto and
schema.lock), handlers register with `r.on_request(...)` in each crate's lib.rs, and activity
stubs live in crates/open-shen-feature-activity/src/handlers/stubs.rs. Build the list of
unanswered `*Req` messages first, then take YOUR slice: stranger chat, mutelist, friend brief; the
LanV6 lantern cards; and the single ones such as `SceneChangeTagReq`, `EntityChangeAnimHashReq`,
`GetStreamingVideoUrlReq`, plus any leftover not in the shop/gacha/battle pass/costume/watcher-reward
slice or the quest/dungeon/tower/Beyond slice.

For each request in your slice that has a 7.2 cmd id: implement the real handler where the server
already holds the state it needs, following official 3.4 behaviour (the plans in docs/agents/ cite
the sources; existing feature code in the owning crate shows the house patterns). Where the real
feature is not built, answer with the official refusal retcode in a minimal handler so the client
never hangs. Never invent data the server does not hold. Requests without a 7.2 cmd id: list them,
do nothing.

---

# Agent

## The list

The grown base is the proto commit that added the packets the version dumps named but base lacked:
commands 2109 to 2360. Outside `cmd_activity.proto` that range holds 69 requests; 2 are answered
(`GmTalkReq`, `McoinExchangeHcoinBuyGoodsReq`), 67 are not, 44 of them with a 7.2 cmd id. This
plan's slice:

| Request | Base | 7.2 | 7.2 reply | Crate | Answer |
|---|---|---|---|---|---|
| `PlayerSetStrangerChatSettingReq` | 2277 | 5553 | 406 | feature-social | `FEATURE_CLOSED` |
| `PullStrangerChatReq` | 2280 | 1838 | 23428 | feature-social | empty, `SUCC` |
| `StrangerChatReq` | 2315 | 21544 | 20909 | feature-social | `FEATURE_CLOSED` |
| `LanV6CardSetFavoriteReq` | 2243 | 6307 | 28308 | feature-activity | `ACTIVITY_CLOSE` |
| `AdventurerStatueEditStatueCombinationReq` | 2124 | 28663 | none | feature-activity | `ACTIVITY_CLOSE` |
| `WeekActiveGetRewardReq` | 2339 | 7117 | 21971 | feature-activity | `ACTIVITY_CLOSE` |
| `WeekActiveSelectAvatarReq` | 2342 | 3586 | 20725 | feature-activity | `ACTIVITY_CLOSE` |
| `SceneChangeTagReq` | 2295 | 9987 | none | world-scene | real |
| `EntityChangeAnimHashReq` | 2196 | 7280 | 28149 | player-core | real |
| `GetStreamingVideoUrlReq` | 2228 | 27510 | 1249 | player-core | `FEATURE_CLOSED` |
| `WispCageDeliverItemReq` | 2345 | 4260 | 4182 | feature-exploration | `FEATURE_CLOSED` |
| `UgcVoteReq` | 2331 | 4341 | 26007 | feature-ugc | `UGC_NOT_OPEN` |
| `LanV6CardCreateReq` | 2239 | 28956 | no base reply | | left: needs a proto change |
| `LanV6CardLikeReq` | 2241 | 2043 | no base reply | | left: needs a proto change |
| `LanV6CardNpcLikeReq` | 2242 | 22905 | no base reply | | left: needs a proto change |

No 7.2 cmd id, left as they are: `ReadStrangerChatReq`, `AddMutelistReq`, `GetPlayerMutelistReq`,
`RemoveMutelistReq`, `GetPlayerFriendBriefReq`, `LanV6TakeLanternGiftReq`, `MoveTeamReq`,
`GetLocalLegendInfoReq`, `SeeLocalLegendReq`, `WispCageTakeRewardReq`, `TakeReunionVideoRewardReq`
and `FashionWelfareSelectTargetRewardReq`.

`SceneChangeTagRsp` and `AdventurerStatueEditStatueCombinationRsp` have no 7.2 cmd id, so the gate
drops those replies for a 7.2 client until the protocol names them.

## Design

- `SceneChangeTagReq` (world-scene, `scene/tags.rs`): `on_change_scene_tag(&mut World,
  &HandlerCtx, SceneChangeTagReq) -> SceneChangeTagRsp`. Only the world's owner; the tag's row
  gives its scene; `is_add` adds, otherwise removes, through `set_scene_tag`, so the reachability
  and scene checks and the notifies are the quest exec's. New `SceneError::UnknownTag` answers
  `NOT_FOUND_CONFIG`; a guest is `NotSceneOwner`, `FAIL`. Unit tests: an add notifies the scene
  with the tag; a remove drops a default tag; an unknown tag and a guest are refused.
- `EntityChangeAnimHashReq` (player-core, `avatar/anim.rs`): the player's avatar, trial and mirror
  ones included, whose scene entity id is `entity_id` takes the hash as `AvatarChangeAnimHashReq`
  does; ids echoed; no match (0 included) is `ENTITY_NOT_EXIST`. Unit tests: a field avatar by
  entity id takes the hash; an unknown id is refused.
- Refusals, no logic: stranger chat in feature-social (`chat/stranger.rs`), the four activity
  pairs in `handlers/stubs.rs` (its coverage test learns the pairs from other files),
  `UgcVoteReq` in feature-ugc (`music.rs`, ids echoed), `WispCageDeliverItemReq` in
  feature-exploration (`src/wisp_cage.rs`), `GetStreamingVideoUrlReq` in player-core
  (`basic/video.rs`, the id echoed). Only the stubs and `UgcVoteReq` get a test, in the suites
  those crates already keep for their answers.
- In-game: every one is a gate trace check, unticked.

## Progress

- [12-09-2026] (02:30:00) List built, design written.
- [12-09-2026] (03:40:00) No client version names `SceneChangeTagReq.scene_tag_id` (7.2 leaves
  fields 6 and 13 unnamed), so a 7.2 request reads tag 0 and is refused; naming it and the 7.2
  reply needs the protocol repository. Catalogue: ACC-354, WLD-434, QST-302, FEA-413 to FEA-416.
- [12-09-2026] (03:05:00) Review fixes: `SceneChangeTagReq` needs a sub quest the owner runs
  and, for a non-zero talk, a talk of its parent (world-scene `QuestTalkHook`, set by
  script-player-quest); QST-302 moved to ACC-385; recount 55 unanswered, 32 with a 7.2 cmd id.
- [12-09-2026] (03:55:00) Protocol recovery: 7.2 `SceneChangeTagReq` is taken to read
  `scene_tag_id` at 6 (guessed; 13 as the talk action's resource op type, `unknown_1`), with a
  runtime read of quest 7030's talk action 535 left to confirm it (WLD-434); its only sender is a
  talk's change scene tag action. `AddQuestContentProgressBatchRsp` is 24279 (7500 is
  `SceneCreateEntityRsp`, which 24279 was wrongly pinned as) and `IntelligenceScanRsp` 27508;
  `IntelligenceScanReq` is refused `FEATURE_CLOSED` (FEA-431), and so is the new base
  `GCGAutoBattleCardChooseReq` (7097, feature-gcg, PRO-319). The 7.2 `SceneChangeTagRsp` stays
  unplaced: six retcode-only replies of the quest module share its shape. Recount: 35 unanswered,
  12 with a 7.2 cmd id.
