# Gacha banners

This page covers the wish banners: where a banner is defined in the resource pack, how to find the
ID of the banner you want, and how to open, change and close it with the admin CLI.

Beginners' Wish and Wanderlust Invocation open by default. A region's operator calendar can
replace a default by reusing its schedule ID. Other schedules stay independent.

## Version 7.3.0

The original pack has the cards and weapons for this version but lacks its event rows.
`crates/open-shen-resources/src/area/gacha_73.rs` supplements the tables in memory on load and
reload. The ZIP stays unchanged. The SDK and the game use the same rows. Existing rows and
pools with those IDs take precedence.

The first phase runs from December 16, 2026 at 11:00 through January 5, 2027 at 17:59 China time.
The start approximates the end of maintenance. The end is exclusive at 18:00.

| Wish | Schedule | Row | Featured five-star items | Featured four-star items |
|---|---|---|---|---|
| Character | 730101 | 319 | 4149 | 4148, 1074, 1043 |
| Character 2 | 730102 | 320 | 4147 | 4148, 1074, 1043 |
| Weapon | 730103 | 321 | 15517, 12517 | 15437, 11405, 12405, 13407, 14403 |

The [phase announcement](https://ys.mihoyo.com/main/news/detail/168365),
[character notice](https://ys.mihoyo.com/main/news/detail/168332) and
[weapon notice](https://ys.mihoyo.com/main/news/detail/168333) give the featured items.
Schedule IDs are local. Panel numbers and title keys follow the sequence in the resource pack
and need checking in the game. The second phase stays closed while either four-star list is
empty. Its five-star entries and end date are provisional.

A closed operator entry suppresses the default. Removing the entry restores it during the
default window. A custom pack row may specify `defaultSchedule` with `id`, `begin` and `end` in
place of `permanentScheduleId`. Both times are Unix seconds.

The commands below use the `eu-cli` alias from
[ADMINISTRATION.md](ADMINISTRATION.md#split-layout-the-cli-service). For the all-in-one, use the
`exec` form described on that page instead.

## Banner rows

Banner rows are in `Server/GachaScheduleConfig.json` in the pack folder (`OPEN_SHEN_PACK`). These
fields identify a row:

| Field | Meaning |
|---|---|
| `id` | The row ID, which the CLI calls the banner ID. |
| `gachaType` | `GACHA_TYPE_ACTIVITY_AVATAR` (character event), `GACHA_TYPE_SPECIAL_ACTIVITY_AVATAR` (the second character event wish), `GACHA_TYPE_ACTIVITY_WEAPON` (weapon event), `GACHA_TYPE_STANDARD` or `GACHA_TYPE_NEWBIE`. |
| `gachaPrefabPath`, `titleTextmap` | The banner art the client shows, such as `GachaShowPanel_A018`. |
| `gachaUpConfig` | The featured items: the `itemList` of the `GACHA_ITEM_PARENT_S5` entry holds the 5-star items, and that of `GACHA_ITEM_PARENT_S4` the 4-star items. |
| `displayUp4ItemList` | The 4-star items the banner shows. |
| `permanentScheduleId` | Present only on the two permanent rows. |

A featured character appears as the item ID of its character card: Klee is `1029`, where her
avatar ID is `10000029`. A featured weapon appears as its weapon ID. The pack's
`Index/Names/EN.json` lists both kinds of ID with their names, as entries of kind `ITEM`; the other
`Index/Names/<LANG>.json` files hold the same names in other languages.

To list every row with its type, art and featured 5-star items, run the following from the pack
folder:

```sh
jq -r --slurpfile names Index/Names/EN.json '
    ($names[0] | map(select(.kind == "ITEM")) | INDEX(.id)) as $item
    | .[]
    | [.id, .gachaType, .gachaPrefabPath, (.permanentScheduleId // "-"),
       ([.gachaUpConfig[] | select(.itemParentType == "GACHA_ITEM_PARENT_S5")
         | .itemList[] | "\(.) \($item[tostring].name)"] | join(", "))]
    | @tsv' Server/GachaScheduleConfig.json
```

The first rows of the 7.2 pack, for example:

```text
16	GACHA_TYPE_NEWBIE	GachaShowPanel_A016	803
18	GACHA_TYPE_ACTIVITY_AVATAR	GachaShowPanel_A018	-	1029 Klee
19	GACHA_TYPE_ACTIVITY_AVATAR	GachaShowPanel_A019	-	1022 Venti
20	GACHA_TYPE_ACTIVITY_WEAPON	GachaShowPanel_A020	-	11501 Aquila Favonia, 15502 Amos' Bow
21	GACHA_TYPE_ACTIVITY_WEAPON	GachaShowPanel_A021	-	14502 Lost Prayer to the Sacred Winds, 12502 Wolf's Gravestone
22	GACHA_TYPE_STANDARD	GachaShowPanel_A022	893
```

For a 7.2 pack, the game leaves out rows with missing art, including a `gachaPrefabPath` or
`gachaPreviewPrefabPath` of `GachaShowPanel_A316` or later. In the 7.2 pack, these are rows 316,
317 and 318. The game logs `gacha banner <id> dropped` once for each of them, and an entry that
names one of them never opens.

## Permanent banners

The two rows with a `permanentScheduleId` are open for every player at all times, with no
calendar entry:

- Beginners' Wish is row 16 on schedule 803. It closes for a player after 20 wishes (the row's
  `newbie.gachaTimesLimit`), and its `gachaSortId` of 20000 places it first in the wish menu.
- Wanderlust Invocation is row 22 on schedule 893.

A calendar entry on schedule 803 or 893 replaces that default, with the entry's window, row,
conditions and overrides. An entry whose window has ended closes the banner for everyone, and
removing the entry opens the default again. An entry that fails the game's checks replaces
nothing: the default stays open.

## Opening a banner

This opens one banner row for a time window.

Before you start, you need:

- a CLI token that holds `admin.activity.calendar`;
- the CLI of each region in which the banner should open.

1. Find the row ID of the banner, as described in [Banner rows](#banner-rows).

2. Choose a schedule ID. The client sends it with every wish, and the server accepts any number.
   Use a number above 0, since a player's records start at schedule 0, and use a new number for
   every run of a banner, reruns included.

   Pity does not count per schedule; rather, it counts per wish type, and the second character
   event wish shares the pity of the character event wish. A new schedule ID resets the counters
   that the official rules reset on a schedule change, together with the Epitomized Path. Reusing
   the ID of an earlier run carries them over. Schedule IDs 803 and 893 replace the permanent
   banners.

3. Set the entry, once in each region:

   ```sh
   eu-cli activity calendar set banner 1001 18 2026-12-20T18:00:00Z 2027-01-10T18:00:00Z
   ```

   The arguments are the schedule ID, the row ID, the start and the end, in RFC 3339. The banner
   is open from the start up to the end. Entries with the same schedule ID replace each other, so
   running the command again with other times moves the window.

   `activity calendar enable-banner <schedule_id> <banner_id>` sets the same entry from now until
   `--end`, or until 2031-01-01 UTC when `--end` is left out.

4. Check the banner in the client: the change applies without a restart, and the wish menu shows
   it the next time it opens. No CLI command reads the calendar back.

> [!IMPORTANT]
> The CLI refuses an entry only when the region's pack has no row with that ID, or when the end
> is not after the start. The game checks everything else when the entry arrives. An entry that
> fails those checks closes its schedule, and the game logs the reason after
> `gacha banner entry <schedule_id> closed:`. On schedule 803 or 893, the game skips such an
> entry instead, keeps the permanent banner open and logs the reason after
> `gacha banner entry <schedule_id> skipped, its permanent default stays:`.

## Conditions

`--cond KIND:PARAM` limits a banner to the players who meet a condition. Two kinds are read:

- `--cond 14:30`: the player is at level 30 or above;
- `--cond 4:<quest id>`: the player has finished that quest step. The ID is a step's `subId` in
  `ExcelBinOutput/QuestExcelConfigData.json`. Its `mainId` is the quest, whose name
  `Index/Names/EN.json` lists as an entry of kind `QUEST`.

Repeat `--cond` to add more conditions. A player must meet every one of them. Any other kind, or a
condition with the wrong number of parameters, makes the entry fail the game's checks.

## Overrides

An entry can change a row's featured items and its place in the menu for that entry only. The
overrides are a `BannerOverridesBin` message, defined in
`crates/open-shen-feature-gacha/proto/store.proto`, which `--payload` reads from a file:

| Field | Overrides |
|---|---|
| `up5_items` | The featured 5-star items. |
| `up4_items` | The featured 4-star items, which the banner also shows unless `display_up4_items` is set. |
| `display_up5_items`, `display_up4_items` | The items the banner shows. |
| `sort_id` | The place in the menu, highest first. Beginners' Wish is 20000 and Wanderlust Invocation 1000. |

An empty list, or a `sort_id` of 0, keeps the row's value. Featured items must be in the row's
pool with the same rarity; otherwise the entry fails the game's checks.

The CLI does not build the file. `protoc`, the Protocol Buffers compiler, can encode one from
text. Run it from the root of the source archive:

```sh
printf 'up4_items: [1025, 1034, 1043]\nsort_id: 9000\n' \
    | protoc --proto_path=crates/open-shen-feature-gacha/proto \
        --encode=open_shen.feature_gacha.BannerOverridesBin store.proto > overrides.bin
```

The `cli` service runs in a container, so the file must be mounted into it:

```sh
docker compose --env-file resources/compose/eu.env run --rm \
    -v "$PWD/overrides.bin:/tmp/overrides.bin:ro" cli \
    activity calendar set banner 1001 18 2026-12-20T18:00:00Z 2027-01-10T18:00:00Z \
    --payload /tmp/overrides.bin
```

## Closing a banner

- A banner closes at the end of its window. The entry stays in the calendar.
- `activity calendar disable-banner <schedule_id> <banner_id>` closes it at once, by setting an
  entry that has already ended. On schedule 803 or 893, the permanent banner stays closed until
  the entry is removed.
- `activity calendar remove banner <schedule_id>` deletes the entry. On schedule 803 or 893, the
  permanent banner opens again.

## After a pack change

The game reads the banner rows when it starts. `gacha reload` reads them from the pack folder
again on every game server of the region and keeps the calendar entries:

```sh
eu-cli run -- gacha reload
```

- Each game server reads its own pack folder, so the new pack must be in place on every one of
  them first.
- The reload is all or nothing on each game server: if one row fails its checks, that game server
  keeps its old rows and logs `gacha reload kept the old tables`.
  A default schedule needs a nonzero ID and a start time before its end. Reload also rejects
  a default on a permanent banner or an ID shared with another default or permanent schedule.
  An explicit calendar entry can still override a default with the same ID.
- The reply gives the number of game servers that confirmed the reload. If any game server did
  not confirm it, the command fails, and the game server that ran the line logs each one, with
  the reason, after `gacha reload kept the old tables on game <server_id>:`. A game server that
  did not answer in time may still have reloaded.
- The line needs `command.gacha.reload`.

The region's `multi` server checks the row ID of each new entry against the rows of its own pack
folder. It reads those rows again when an entry names a row it does not know, so an entry on a
row the pack has just gained needs no restart.

## Limits

- No command lists the calendar's entries. Keep a record of the schedule IDs in use.
- The CLI cannot build a `BannerOverridesBin`; see [Overrides](#overrides).
- Rows from `GachaShowPanel_A316` on do not open on the 7.2 client.
- Only the two condition kinds above are read.
