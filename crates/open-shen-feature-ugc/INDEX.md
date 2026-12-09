# Index of `open-shen-feature-ugc/`

UGC stubs (plan 073): music game beatmap, custom dungeon and UGC dungeon editor requests answered
at once, a read with an empty success and a write with "not found" or "not open"; nothing is
created, saved, shared or entered. Also the Beyond handbook's watchers.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/custom.rs`: The custom dungeon requests, every one answered `CUSTOM_DUNGEON_NOT_OPEN` as
  official does without a UGC server group; the three lists empty, the writes echo their ids.
- `src/dungeon.rs`: `GetUgcDungeonBriefListReq` and `CheckUgcDungeonFeatureSwitchReq` answered
  success; `UgcDungeonOpStarredDungeonReq`, `UgcDungeonOpStarredRoomReq`,
  `UgcDungeonCandidateTeamCreateReq`, `UgcPlayerBuyItemInShopReq` and every other UGC dungeon
  editor write answered `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN`; an empty
  `UgcDungeonStarredDungeonAndRoomNotify` at login.
- `src/handbook.rs`: The Beyond handbook's watchers, every row not disused added as
  `WatcherKind::Beyond` at each login, so the client's 6111 and 6113 reports reach them.
- `src/lib.rs`: `PLUGIN` (`feature-ugc`), `RANK_UGC` (6300), the handler registrations.
- `src/music.rs`: `GetUgcReq` (`UGC_DATA_NOT_FOUND`), `GetUgcBriefInfoReq` (`UGC_BRIEF_NOT_FOUND`),
  `SaveUgcReq`, `PublishUgcReq`, `DelUgcReq`, `UgcVoteReq` (`UGC_NOT_OPEN`), the state and update
  checks, and
  `UgcNotify` at login with publishing and share links closed. The 7.2 numbering maps only
  `is_ugc_feature_closed`, so a 7.2 client sees publishing and share links open.
- `tests/answers.rs`: Each handler through the built registry, the UGC part of a full login
  burst, and the handbook watchers' login add and client reports.
