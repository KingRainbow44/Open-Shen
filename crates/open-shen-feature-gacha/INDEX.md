# Index of `open-shen-feature-gacha/`

Wishes (plan 063): banner rows from the gacha overlays, permanent or run by operator calendar
entries, pity and the roll, the wish request, Epitomized Path, wish records and the history authkey.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_gacha`.
- `proto/save.proto`: Save messages `GachaCompBin` and `GachaRecordBin`; pinned by
  `proto/schema.lock`.
- `proto/store.proto`: `BannerOverridesBin`, a `GachaBanner` calendar entry's payload.
- `src/banner.rs`: `Banner`, `BannerSet` (rows validated once per world, draws and guarantee
  rules included, so a loaded banner always finishes a pull; the official parent prob rows derived
  from the client's gacha constants; `rules_of` and `wish_config`; `permanentScheduleId` rows open
  with no calendar entry), `BannerEntry`, `BannerCond` (3.4 level and quest condition codes),
  `BannerOverrides`, `BannerWindows`, `RawBannerEntry` and `apply_banner_windows` (an entry on a
  permanent schedule id is skipped).
  - [ ] **In-game:** on a pack with the Curated `Server/Gacha*` rows, run `open-shen-cli activity
    calendar set banner 1019 19 <now> <in a year>`, then open the wish menu; Beginners' Wish,
    Wanderlust Invocation and Ballad in Goblets are shown, the last with its title, Venti and its
    end date.
  - [ ] **In-game:** with Ballad in Goblets open and the wish menu up, run `open-shen-cli activity
    calendar set banner 1019 19 <its begin> <now>`, then reopen the menu; it is gone without a
    restart and the two permanent banners stay. Set a later end and it returns with that end date.
- `src/handlers.rs`: `GetGachaInfoReq` (`GachaInfo` with the `{schedule}`, `{type}` and `{banner}`
  url placeholders filled in; it moves the random on), `GachaWishReq` (official retcodes, item 0
  clears), the open banner lookup, the official times limit and cost (`cost_of`) and `record_for`
  (a wish-2 banner refreshes the shared record against the open 301 schedule; every banner rolls
  with the rules its record counts); a banner whose times limit is spent is left out of the info
  list.
  - [ ] **In-game:** blocked until the 7.2 `GachaWishReq` has a cmd id and the pack carries a
    `GachaWishConfig` row: on a weapon banner, set a wish item in the epitomized path dialog;
    reopening the dialog shows the chosen item and its fate points.
  - [ ] **In-game:** on a pack without the `Server/Gacha*` overlay rows, open the wish menu from
    the Paimon menu; it stops loading at once with the client's wish-unavailable result (retcode
    1401), and the game stays responsive in the world, no relog needed.
  - [ ] **In-game:** on a fresh account, make two ten-pulls on Beginners' Wish, then reopen the
    wish menu; Beginners' Wish is gone and Wanderlust Invocation stays.
- `src/history.rs`: The `AppendGachaRecords` and `IssueAuthkey` intents, `GetAuthkeyReq` and
  `on_authkey_issued`.
  - [ ] **In-game:** after a few pulls on Wanderlust Invocation, open the history page from the wish
    menu; it lists the pulls with time and item.
- `src/lib.rs`: `PLUGIN` (`feature-gacha`): the banner set per world, the random on spawn, the
  daily counts reset.
- `src/proto.rs`: The generated save and store messages and the schema lock test.
- `src/roll.rs`: `roll_one` over `RollTables` and `PityState`, ported from official 3.4: parent
  rows from the client constants, guarantee rules, wish, dynamic up chance, Capturing Radiance,
  item type, item and flash, with the golden and consolidated rate tests.
- `src/save.rs`: The `feature-gacha/gacha` save part.
- `src/state.rs`: `GachaState`, `GachaRecord` with official `refreshGachaRecord` as
  `switch_schedule`, `DailyCount`.
- `src/testing.rs`: Test-only gacha tables over made-up items and a `Harness`.
- `src/types.rs`: `GachaType`, `Rarity`, `GachaItemType` from the resources crate, `PityKey`.
- `src/wish.rs`: `DoGachaReq`: checks in official order (the random moves on first; no single
  pull on the newbie banner), pay, rolls, grants
  with duplicate conversion and token items, the record, the append intent under the pity key's
  type, the `TRIGGER_GACHA_NUM` report (every pull, params unread, as official) and the save
  request; a refusal still carries the moved-on random.
  - [ ] **In-game:** on Beginners' Wish, make a ten-pull holding 8 Acquaint Fate; it goes through
    and the bag holds none left.
  - [ ] **In-game:** on a fresh account, make one ten-pull on Beginners' Wish; Noelle is among the
    ten results.
  - [ ] **In-game:** open the wish menu, close it, open it again, then make a single pull on
    Wanderlust Invocation; it goes through, so the client follows the random the menu moved on.
  - [ ] **In-game:** make a ten-pull with enough fates; the wish animation plays ten results and
    the bag gains exactly what the result screen showed.
  - [ ] **In-game:** pull an avatar already owned; the result screen shows the constellation item
    and starglitter, and the bag holds them.
  - [ ] **In-game:** pull a five-star avatar already at six constellations; the result screen
    shows the Masterless Stella Fortuna and the bag holds it.
  - [ ] **In-game:** on Ballad in Goblets, pull until a lost 50/50 turns into a win; the client
    plays the Capturing Radiance animation for that pull.
  - [ ] **In-game:** blocked until a pack carries a second character event banner row (the Curated
    rows have one): with both character event banners open, pull once on each, then open the
    history from either; it lists both pulls.
