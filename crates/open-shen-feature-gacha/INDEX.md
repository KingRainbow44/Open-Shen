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
  `BannerOverrides` (an `up4` override also shows as `display_up4` unless that is overridden too),
  `BannerWindows`, `RawBannerEntry` and `apply_banner_windows` (an entry on a permanent schedule id
  replaces its always-open default, removing it restores the default; an ended entry closes its
  schedule without the row checks, an unreadable one closes it with `error!`).
  - [x] **In-game:** on a pack with the Curated `Server/Gacha*` rows, run `open-shen-cli activity
    calendar set banner 1019 19 <now> <in a year>`, then open the wish menu; Beginners' Wish,
    Wanderlust Invocation and Ballad in Goblets are shown, the last with its title, Venti and its
    end date.
  - [x] **In-game:** with Ballad in Goblets open and the wish menu up, run `open-shen-cli activity
    calendar set banner 1019 19 <its begin> <now>`, then reopen the menu; it is gone without a
    restart and the two permanent banners stay. Set a later end and it returns with that end date.
  - [x] **In-game:** with a player in the world, run `open-shen-cli activity calendar
    disable-banner 893 22`, then open the wish menu; Wanderlust Invocation is gone without a
    restart. Run `open-shen-cli activity calendar remove banner 893` and reopen; it is back.
  - [x] **In-game:** on a fresh account, run `open-shen-cli activity calendar disable-banner 803
    16`, then open the wish menu; Beginners' Wish is gone. Run `open-shen-cli activity calendar
    enable-banner 803 16` and reopen; it is back in its usual place, without a restart.
  - [x] **In-game:** on a pack with the script-written event rows, run `open-shen-cli activity
    calendar set banner 1032 32 <now> <in a year>`, the same for `1301 301` and `1020 20`, then open
    the wish menu; Keqing's 1.3 banner, Odette's banner and the 1.0 weapon banner show their own
    art, title and featured items.
  - [x] **In-game:** on a pack with the script-written event rows, open `1289 289` (Nicole, a row
    with no four-star up list); the banner shows with Nicole featured and no four-star list.
  - [ ] **In-game:** on a pack with the rows from `302` on, open the wish menu without changing
    the calendar; it shows the same banners as before.
  - [x] **In-game:** run `open-shen-cli activity calendar set banner 1302 302 <now> <in a year>`,
    the same for `1304 304`, `1305 305` and `1306 306`, then open the wish menu; each shows its
    own art (Arlecchino, Flins, Ineffa, two polearms), its title and its featured items.
  - [x] **In-game:** with the same four banners set, open Details on Flins' and on Ineffa's
    banner; each lists Lan Yan, Iansan and Aino as its promotional four-stars.
  - [ ] **In-game:** on a pack whose 1306 row's `displayUp4ItemList` holds only the weapon its
    panel names, with the same four banners set, open the weapon banner (1306); its four-star
    slot names that weapon followed by "etc.", as the 1.0 weapon banner does, instead of `A306`.
    The 7.2 client fills one name per panel slot from `display_up4_item_list` and adds "etc." only
    to the list's last entry.
  - [x] **In-game:** run `open-shen-cli activity calendar set banner 1307 307 <now> <in a year>`,
    then open the wish menu; Vesna's banner shows her art, When Warm Winds Cavort and Diona,
    Chongyun and Faruzan.
  - [x] **In-game:** run `open-shen-cli activity calendar set banner 1280 280 <now> <in a year>`
    and the same for `1308 308`, then open the wish menu; Skirk's banner is titled Void Star's
    Advent and Vodyanitsa's Surging Ballad.
  - [x] **In-game:** run `open-shen-cli activity calendar set banner 1019 19 <now> <in a year>`
    with a payload whose `up4_items` names three other four-star characters of the pool, then
    relog; `GetGachaInfoRsp` for 1019 lists those three as its four-star up items and
    `display_up4_item_list`, and Ballad in Goblets' Details page lists them as its 4-Star
    promotional items (the panel art is a baked prefab and keeps its own).
- `src/card.rs`: `AvatarCard`, `avatar_card` and `client_item`: an avatar pool item, as its
  `MATERIAL_AVATAR` card id or a bare avatar id, resolved to the card the client is sent and the
  avatar granted.
  - [x] **In-game:** on an event banner, make a ten-pull; every character it gives shows on its
    result card, none as a blank card, and the history page lists the pulls.
- `src/handlers.rs`: `GetGachaInfoReq` (`GachaInfo` with the `{schedule}`, `{type}`, `{banner}`,
  `{up5}` and `{up4}` url placeholders filled in, the up lists after overrides, appended as `up5`
  and `up4` to a details url whose template lacks them; it moves the random on), `GachaWishReq` (official retcodes, item 0 clears, a save requested), `GachaOpenWishNotify`
  (the path no longer new), `SINGLE_PULL` and `TEN_PULL`, the open banner lookup, the official times limit and cost (`cost_of`) and `record_for`
  (a wish-2 banner refreshes the shared record against the open 301 schedule; every banner rolls
  with the rules its record counts), `own_record` (a wish-2 banner's own record, whose counters
  it shows) and `check_restrict` (the general daily limit, behind `GachaRules`); a banner whose
  times limit is spent is left out of the info list. `OPEN_STATE_GACHA` (31) is checked first: while locked the three requests answer a bare
  141 and the notify does nothing. `notify_simple_info`: the login `GachaSimpleInfoNotify`.
  - [x] **In-game:** on a weapon banner, set a wish item in the epitomized path dialog;
    reopening the dialog shows the chosen item and its fate points.
  - [x] **In-game:** on a weapon banner with a wish item set, pull until a five-star weapon other
    than it lands; the path shows 1/1, the next five-star is the wish item and it goes back to 0/1.
  - [x] **In-game:** on a weapon banner of a new schedule the epitomized path shows as new; open
    it, reopen the wish menu, and it no longer does.
  - [ ] **In-game:** on a pack without the `Server/Gacha*` overlay rows, open the wish menu from
    the Paimon menu; it stops loading at once with the client's wish-unavailable result (retcode
    1401), and the game stays responsive in the world, no relog needed.
  - [x] **In-game:** on a fresh account, make two ten-pulls on Beginners' Wish, then reopen the
    wish menu; Beginners' Wish is gone and Wanderlust Invocation stays.
  - [x] **In-game:** on a fresh account before quest 2010001, the Paimon menu's wish entry is
    locked; run `openstate 31 1` and it opens the wish menu.
  - [ ] **In-game:** on a pack with a `GachaWishConfig` row, open a weapon banner on a schedule id
    the account never wished on, then relog; the login `GachaSimpleInfoNotify` carries `is_new`
    and the HUD's wish icon shows its red dot (the 7.2 Paimon menu's wish tile has none). On an
    account with no new schedule the icon shows no dot.
- `src/history.rs`: The `AppendGachaRecords` and `IssueAuthkey` intents, `GetAuthkeyReq` and
  `on_authkey_issued`.
  - [x] **In-game:** after a ten-pull on Wanderlust Invocation, open History from the wish menu;
    the Standard Wish tab lists the ten pulls newest first with their time, each weapon as Weapon
    and each avatar as Character, both by name (not id), four-stars marked (4-Star) in purple.
- `src/lib.rs`: `PLUGIN` (`feature-gacha`): the banner set per world, the random on spawn, the
  daily counts reset, the login burst's `GachaSimpleInfoNotify` at the game's `RANK_GACHA`, and
  `GachaRules` (the game's `general_restrict` switch).
- `src/proto.rs`: The generated save and store messages and the schema lock test.
- `src/roll.rs`: `roll_one` over `RollTables` and `PityState`, ported from official 3.4: parent
  rows from the client constants, guarantee rules, wish, dynamic up chance, Capturing Radiance,
  item type, item and flash, with the golden and consolidated rate tests.
- `src/save.rs`: The `feature-gacha/gacha` save part.
- `src/state.rs`: `GachaState`, `GachaRecord` with official `refreshGachaRecord` as
  `switch_schedule` (a new schedule of a type with a path marks it new), `DailyCount`.
- `src/testing.rs`: Test-only gacha tables over made-up items and a `Harness` that captures the
  append, authkey and save intents, with `OPEN_STATE_GACHA` open (`lock_wishes` closes it).
- `src/types.rs`: `GachaType` (the 7.2 chronicled wish as `ActivityCity`, 500, pinned to the
  protocol's client codes), `Rarity`, `GachaItemType` from the resources crate, `PityKey`.
  - [ ] **In-game:** on a pack with a `GACHA_TYPE_ACTIVITY_CITY` banner row (the 7.2.0 pack has
    none), add its calendar entry and open the wish menu; the chronicled wish shows with the row's
    art, and a single pull plays its animation and lands in the bag.
- `src/wish.rs`: `DoGachaReq`: checks in official order (the random moves on first; no single
  pull on the newbie banner), rolls, every pull's grant planned and its bag room checked
  (`ITEM_EXCEED_LIMIT` before paying), pay, grants with duplicate conversion (unlocked
  constellations, those held in the bag and those earlier pulls gave count toward six) and token
  items, the records (a wish-2 pull counts on its own record and on the shared pity record),
  the append intent under the banner's own type (a wish-2 pull as 400, as official logs it), the
  `TRIGGER_GACHA_NUM` report (every pull, params unread, as official) and the save request; a
  refusal still carries the moved-on random, a locked wish state a bare 141. With `GachaRules`'
  `general_restrict`, a wish past its type's daily limit answers 1410.
  - [x] **In-game:** with `[game.gacha] general_restrict = true` and both character event
    banners open, make a ten-pull on each; both go through and the wish screens behave as with
    the switch off.
  - [x] **In-game:** on Beginners' Wish, make a ten-pull holding 8 Acquaint Fate; it goes through
    and the bag holds none left.
  - [x] **In-game:** on a fresh account, make one ten-pull on Beginners' Wish; Noelle is among the
    ten results.
  - [x] **In-game:** open the wish menu, close it, open it again, then make a single pull on
    Wanderlust Invocation; it goes through, so the client follows the random the menu moved on.
  - [x] **In-game:** make a ten-pull with enough fates; the wish animation plays ten results and
    the bag gains exactly what the result screen showed.
  - [x] **In-game:** pull an avatar already owned; the result screen shows the constellation item
    and starglitter, and the bag holds them.
  - [x] **In-game:** pull a five-star avatar already at six constellations; the result screen
    shows the Masterless Stella Fortuna and the bag holds it.
  - [x] **In-game:** with a five-star avatar at five constellations and one of its constellation
    items still in the bag, pull it again; the result screen shows the Masterless Stella Fortuna,
    not a second constellation item.
  - [x] **In-game:** with Masterless Starglitter at its bag cap (`open-shen-cli player give`),
    make a ten-pull on Wanderlust Invocation; it is refused with the bag-full message and the ten
    fates stay in the bag.
  - [ ] **In-game:** on Ballad in Goblets, pull until a lost 50/50 turns into a win; the client
    plays the Capturing Radiance animation for that pull.
  - [x] **In-game:** on a pack with the script-written event rows, open `1060 60` and `1062 62`
    (Albedo and Eula, 2.3a), pull once on each, then open the history from either; it lists both
    pulls, one as Character Event Wish and one as Character Event Wish-2.
  - [x] **In-game:** open `1020 20` (the 1.0 weapon banner) and make a ten-pull; it takes 10
    Intertwined Fate and every five-star result is a weapon.
