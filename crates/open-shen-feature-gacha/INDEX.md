# Index of `open-shen-feature-gacha/`

Wishes (plan 063): banner rows from the gacha overlays run by operator calendar entries, pity and
the roll, the wish request, Epitomized Path, wish records and the history authkey.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_gacha`.
- `proto/save.proto`: Save messages `GachaCompBin` and `GachaRecordBin`; pinned by
  `proto/schema.lock`.
- `proto/store.proto`: `BannerOverridesBin`, a `GachaBanner` calendar entry's payload.
- `src/banner.rs`: `Banner`, `BannerSet` (rows validated once per world, draws and guarantee
  rarities included, so a loaded banner always finishes a pull), `BannerEntry`, `BannerCond` (3.4 level and quest
  condition codes), `BannerOverrides`, `BannerWindows`, `RawBannerEntry` and
  `apply_banner_windows`.
  - [ ] **In-game:** add an operator entry for a seeded banner, then open the wish menu; the
    banner shows with its title, featured items and end date.
  - [ ] **In-game:** with the wish menu open, have an operator end a banner early through admin,
    then reopen the menu; the banner is gone without a restart. Set a new window and it returns
    with the new end date.
- `src/handlers.rs`: `GetGachaInfoReq` (`GachaInfo` with the `{schedule}`, `{type}` and `{banner}`
  url placeholders filled in), `GachaWishReq`, the open banner lookup, the times limit and
  `record_for` (a wish-2 banner refreshes the shared record against the open 301 schedule and
  rolls with its guarantee rules; a wish no longer up is cleared).
  - [ ] **In-game:** on a weapon banner, set a wish item in the epitomized path dialog; reopening
    the dialog shows the chosen item and its fate points.
  - [ ] **In-game:** with no operator banner entry (the 7.2 packs seed none), open the wish menu
    from the Paimon menu; it stops loading at once and shows no banner (or says none is open),
    and closing it returns to the world with the game still responsive, no relog needed.
- `src/history.rs`: The `AppendGachaRecords` and `IssueAuthkey` intents, `GetAuthkeyReq` and
  `on_authkey_issued`.
  - [ ] **In-game:** after a few pulls, open the history page from the wish menu; it lists the
    pulls with time and item.
- `src/lib.rs`: `PLUGIN` (`feature-gacha`): the banner set per world, the random on spawn, the
  daily count reset.
- `src/proto.rs`: The generated save and store messages and the schema lock test.
- `src/roll.rs`: `roll_one` over `RollTables` and `PityState`: rarity, 50/50, Capturing Radiance,
  item type and item, with the golden and consolidated rate tests.
- `src/save.rs`: The `feature-gacha/gacha` save part.
- `src/state.rs`: `GachaState`, `GachaRecord` with its schedule switch, `DailyCount`.
- `src/testing.rs`: Test-only gacha tables over made-up items and a `Harness`.
- `src/types.rs`: `GachaType`, `Rarity`, `GachaItemType` from the resources crate, `PityKey`.
- `src/wish.rs`: `DoGachaReq`: checks (no single pull on the newbie banner), pay, rolls, grants
  with duplicate conversion and token items, the record, the append intent under the pity key's
  type, the `TRIGGER_GACHA_NUM` report (every pull, params unread, as official) and the save
  request; a refusal still carries the stored random.
  - [ ] **In-game:** make a ten-pull with enough fates; the wish animation plays ten results and
    the bag gains exactly what the result screen showed.
  - [ ] **In-game:** pull an avatar already owned; the result screen shows the constellation item
    and starglitter, and the bag holds them.
  - [ ] **In-game:** pull a five-star avatar already at six constellations; the result screen
    shows the Masterless Stella Fortuna and the bag holds it.
  - [ ] **In-game:** on a character event banner, pull until a lost 50/50 turns into a win; the
    client plays the Capturing Radiance animation for that pull.
  - [ ] **In-game:** with both character event banners open, pull once on each, then open the
    history from either; it lists both pulls.
