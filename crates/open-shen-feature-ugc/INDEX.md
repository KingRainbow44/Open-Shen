# Index of `open-shen-feature-ugc/`

UGC stubs (plan 073): music game beatmap and UGC dungeon editor requests answered at once with a
"not found" or "not open" reply; nothing is created, saved, shared or entered.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/dungeon.rs`: `UgcDungeonOpStarredDungeonReq`, `UgcDungeonOpStarredRoomReq`,
  `UgcDungeonCandidateTeamCreateReq`, `UgcPlayerBuyItemInShopReq` answered
  `UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN`; an empty `UgcDungeonStarredDungeonAndRoomNotify` at login.
- `src/lib.rs`: `PLUGIN` (`feature-ugc`), `RANK_UGC` (6300), the handler registrations.
- `src/music.rs`: `GetUgcReq` (`UGC_DATA_NOT_FOUND`), `SaveUgcReq` (`UGC_NOT_OPEN`), and
  `UgcNotify` at login with publishing and share links closed. The 7.2 numbering maps only
  `is_ugc_feature_closed`, so a 7.2 client sees publishing and share links open.
- `tests/answers.rs`: Each handler through the built registry, and the UGC part of a full login
  burst.
