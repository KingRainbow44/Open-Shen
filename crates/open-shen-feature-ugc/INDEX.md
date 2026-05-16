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
  - [ ] **In-game:** open the music game beatmap browser from its event or gadget; the list
    opens empty and closes normally, with no endless loading indicator. Runnable once 073's
    base-command task answers the brief, state and update requests and the 7.2 numbering maps
    every request and response it uses.
  - [ ] **In-game:** open the custom dungeon (Divine Ingenuity) menu if the 7.2 client still
    offers it; it opens empty, and creating or entering a stage shows a refusal message.
    Runnable once 073's base-command task adds `custom.rs` and the 7.2 numbering maps its
    requests and responses.
  - [ ] **In-game:** open the UGC dungeon editor entry if present; it opens or refuses with a
    message, never hangs; note in plan 073 which requests the client sent (server log at
    `debug!`). A menu that hangs switches the login `UgcNotify` to `is_ugc_feature_closed: true`;
    repeat the check and see the entry hidden. Runnable once the 7.2 numbering maps the editor's
    requests and responses; the fallback also waits on `UgcNotify`'s 7.2 field numbers.
- `src/music.rs`: `GetUgcReq` (`UGC_DATA_NOT_FOUND`), `SaveUgcReq` (`UGC_NOT_OPEN`), and
  `UgcNotify` at login with publishing and share links closed. The 7.2 numbering maps no
  `UgcNotify` field, so a 7.2 client sees every flag false until they are recovered.
- `tests/answers.rs`: Each handler through the built registry, and the UGC part of a full login
  burst.
