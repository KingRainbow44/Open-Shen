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
  rules included, so a loaded banner always finishes a pull; a row whose prefab the client
  lacks, `GachaShowPanel_A316` on for 7.2, left out of a 7.2 pack, and by `open_at` for a 7.2
  player on a newer one; the official parent prob rows derived from the client's gacha constants; `rules_of` and `wish_config`; `permanentScheduleId` rows open
  with no calendar entry), `BannerEntry`, `BannerCond` (3.4 level and quest condition codes),
  `BannerOverrides` (an `up4` override also shows as `display_up4` unless that is overridden too),
  `BannerWindows`, `RawBannerEntry` and `apply_banner_windows` (an entry on a permanent schedule id
  replaces its always-open default, removing it restores the default; an ended entry closes its
  schedule without the row checks, an unreadable one closes it with `error!`, one on a row left
  out for its prefab with `debug!`; on a permanent schedule id an unreadable one is skipped with
  `error!` and the default stays open), `reload_banners`
  (reloaded `GachaTables` swapped in, the kept raw entries applied again, `GachaSimpleInfoNotify`
  to every player here; every gacha read goes through `BannerSet::tables`), `check_reload` and
  `ReloadError` (reloaded tables refused whole on an empty schedule or any failing row).
- `src/handlers.rs`: `GetGachaInfoReq` (`GachaInfo` with the `{schedule}`, `{type}`, `{banner}`,
  `{up5}` and `{up4}` url placeholders filled in, the up lists after overrides, appended as `up5`
  and `up4` to a details url whose template lacks them; it moves the random on), `GachaWishReq` (official retcodes, item 0 clears, a save requested), `GachaOpenWishNotify`
  (the path no longer new), `SINGLE_PULL` and `TEN_PULL`, the open banner lookup, the official times limit and cost (`cost_of`) and `record_for`
  (a wish-2 banner refreshes the shared record against the open 301 schedule; every banner rolls
  with the rules its record counts), `own_record` (a wish-2 banner's own record, whose counters
  it shows) and `check_restrict` (the general daily limit, behind `GachaRules`); a banner whose
  times limit is spent is left out of the info list. `OPEN_STATE_GACHA` (31) is checked first: while locked the three requests answer a bare
  141 and the notify does nothing. `notify_simple_info`: the login `GachaSimpleInfoNotify`.
  `BeyondDoGachaReq` answers `GACHA_INAVAILABLE`: no Beyond banner opens.
- `src/lib.rs`: `PLUGIN` (`feature-gacha`): the banner set per world, the random on spawn, the
  daily counts reset, the login burst's `GachaSimpleInfoNotify` at the game's `RANK_GACHA`, and
  `GachaRules` (the game's `general_restrict` switch).
- `src/proto.rs`: The generated save and store messages and the schema lock test.
- `src/save.rs`: The `feature-gacha/gacha` save part.
- `src/state.rs`: `GachaState`, `GachaRecord` with official `refreshGachaRecord` as
  `switch_schedule` (a new schedule of a type with a path marks it new), `DailyCount`.
- `src/testing.rs`: Test-only gacha tables over made-up items (`tables_with` edits their banner
  rows) and a `Harness` that captures the
  append, authkey and save intents, with `OPEN_STATE_GACHA` open (`lock_wishes` closes it).
- `src/types.rs`: `GachaType` (the 7.2 chronicled wish as `ActivityCity`, 500, pinned to the
  protocol's client codes), `Rarity`, `GachaItemType` from the resources crate, `PityKey`.
- `src/wish/card.rs`: `AvatarCard`, `avatar_card` and `client_item`: an avatar pool item, as its
  `MATERIAL_AVATAR` card id or a bare avatar id, resolved to the card the client is sent and the
  avatar granted.
- `src/wish/history.rs`: The `AppendGachaRecords` and `IssueAuthkey` intents, `GetAuthkeyReq` and
  `on_authkey_issued`.
- `src/wish/mod.rs`: `DoGachaReq`: checks in official order (the random moves on first; no single
  pull on the newbie banner), rolls, every pull's grant planned and its bag room checked
  (`ITEM_EXCEED_LIMIT` before paying), pay, grants with duplicate conversion (unlocked
  constellations, those held in the bag and those earlier pulls gave count toward six; every
  card change item a transfer item) and token items, the records (a wish-2 pull counts on its own record and on the shared pity record),
  the append intent under the banner's own type (a wish-2 pull as 400, as official logs it), the
  `TRIGGER_GACHA_NUM` report (every pull, params unread, as official) and the save request; a
  refusal still carries the moved-on random, a locked wish state a bare 141. With `GachaRules`'
  `general_restrict`, a wish past its type's daily limit answers 1410. A `gacha.pull` check denied
  after the price checks answers `GACHA_INAVAILABLE` unpaid; `GachaPulled` (each pull's item, both
  pity counters) is built only while a plugin listens.
- `src/wish/roll.rs`: `roll_one` over `RollTables` and `PityState`, ported from official 3.4: parent
  rows from the client constants, guarantee rules, wish, dynamic up chance, Capturing Radiance,
  item type, item and flash, with the golden and consolidated rate tests.
