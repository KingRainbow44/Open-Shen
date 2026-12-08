# Human - Folder Modules

Put together a plan for *grouping certain free-files into folder modules*. An example of this is
`open-shen-world-scene`, where the `src/` root has many free files. You can probably group these
together, so the file structure is more appealing.

---

# Agent - Folder Modules

Group related root-level `.rs` files into folder modules, crate by crate, with no behaviour
change. Every step below is a pure move plus path rewrites.

## Decisions

Settled with the human on 12-08-2026:

- **Callers are rewritten.** A moved module gets one path. Every `use` in this and other crates
  moves to the new path in the same commit; no `pub use` shims at the old path.
- **`feature-activity` gets an `activities/` folder** on top of its domain groups, so the root
  keeps only the shared machinery.
- **Phase 0 normalises folder style first.** Every folder module ends up as `<folder>/mod.rs`
  (55 folders already are). The sibling style (`foo.rs` + `foo/`) and inline
  `pub mod foo { pub mod bar; }` blocks are converted.
- **Docs:** `INDEX.md` files and `docs/agents/081_MESSAGE_CATALOGUE.md` are rewritten to the new
  paths. Dated plan files keep their old paths as history. Added after review:
  `docs/CATALOGUE.md`'s `Crates:` lines name source files too and are live, so they are rewritten
  as well.

Rules every group follows:

- A group needs at least two files and a domain name. No `util`, `helpers`, `misc` or `common`.
- The head file of a group becomes `mod.rs`; children drop the redundant prefix
  (`vintage_booth.rs` -> `vintage/booth.rs`). A group with no natural head gets a `mod.rs` that
  only declares its children.
- Modules imported by many other crates (`ids`, `scene`, `entity`, `group`, `state`, ...) stay at
  the root unless the group's head keeps the same path.
- Plumbing stays at the root: `lib.rs`, `plugin.rs`, `proto.rs` (it holds the `OUT_DIR` include),
  `error.rs`, `config.rs`, `persist.rs`/`save.rs`, `testing.rs`, `handlers.rs`.

## How to move one module

1. `git mv` the file to its new path, so history follows it.
2. Move its `mod` line from `lib.rs` into the folder's `mod.rs`, with the same `#[cfg(...)]` gate.
   Visibility: a child that anything outside its folder reaches becomes at least `pub(crate) mod`
   (a private `mod` inside a folder is invisible to the rest of the crate); a `pub` child stays
   `pub`, and then its folder must be `pub mod` in `lib.rs` too.
3. In the head file (now `mod.rs`), delete any `use crate::<child>` or `use crate::{<child>, ...}`
   import of a module that is now its own child: it collides with the new `mod` line (E0255).
   Rename its bare `old::` calls to `new::`.
4. Rewrite in-crate paths. Three shapes, all of them:
   - `crate::old` -> `crate::folder::new`, including multi-line `use crate::{...}` blocks;
   - bare paths in `lib.rs`'s body (handler registration in `build()`, `pub use` lines) and in
     lists such as `kind.rs`'s `KINDS`;
   - qualified calls after a `use crate::{old}` or `use open_shen_<crate>::{old}` import, which
     keep working only if the import is rewritten and the call renamed with it.
   ```sh
   rg -n "(^|[^:\w])<old>::" -g '*.rs' crates src
   ```
5. Rewrite other crates' paths the same way, in `src/`, `tests/` and `examples/`:
   ```sh
   rg -n "open_shen_<crate>::(\{[^}]*\b)?<old>\b" -g '*.rs' crates src
   rg -n -U "open_shen_<crate>::\{[^}]*\b<old>\b" -g '*.rs' crates src
   ```
   The "Ext" counts below are from research and drift; the `rg` output is the real list.
6. Add one `../` per new folder level to relative `include_str!`/`include_bytes!` paths in the
   moved file. `use super::*` in an inline test module needs no change.
7. Indexes. Some crates keep their entries in `src/INDEX.md` (paths relative to `src/`:
   `player-quest`, `resources`, `protobuf-compiler`, `player-watcher`), the rest in the crate's
   root `INDEX.md`. Rewrite each moved entry's path in sorted position and add an entry for each
   new `mod.rs` (the repo lists them: "`enter/mod.rs`: Enter module list and re-exports.").
   Then grep every index for each old file name, since descriptions in other crates mention
   them too, and run `python3 .claude/skills/agent-index/scripts/check_index.py`:
   ```sh
   grep -rn "<old>.rs" --include=INDEX.md .
   ```
   A `## Notes` line that names a moved file stays untouched; list it in the report for the human.
8. `081_MESSAGE_CATALOGUE.md`: paths there are relative to each crate's `## open-shen-<crate>`
   section, and several crates share file names (`request.rs`, `tribal.rs`, `mist_trial.rs`,
   `gear.rs`). Rewrite one section at a time, never with a file-wide replace.
9. `docs/CATALOGUE.md`: rewrite the moved names on the `Crates: <crate> (`file.rs`)` lines of the
   crate being moved, the same way.

Traps found during research:

- `loop` is a keyword: `slab_loop.rs` becomes `loop_dungeon.rs`.
- `world-scene`'s `climate_rates.rs` holds climate type codes, so it becomes `codes.rs`.
- `cargo test -p open-shen-game` alone compiles out the `feature = "feature-activity"` seams; only
  the workspace run (whose `open-shen` default `full` feature turns them on) checks them.

## Phase 0: one folder style

| Crate                  | Folder                             | Change                                            |
|------------------------|------------------------------------|---------------------------------------------------|
| `player-quest`         | `cond/`, `content/`, `daily/`, `exec/`, `shape/` | `x.rs` -> `x/mod.rs`                |
| `player-watcher`       | `table/`                           | `table.rs` -> `table/mod.rs`                      |
| `gcg-engine`           | `builtin/`                         | `builtin.rs` -> `builtin/mod.rs`; its 48 `include_str!("builtin/...")` lose the `builtin/` prefix |
| `resources`            | `binout/ability/`                  | `binout/ability.rs` -> `binout/ability/mod.rs`    |
| `src/open-shen-game`   | `seam/widget/`                     | `seam/widget.rs` -> `seam/widget/mod.rs`          |
| `feature-achievement`  | `achievement/`, `codex/`           | inline `pub mod` blocks in `lib.rs` -> `mod.rs`   |

Then, at the human's request (12-08-2026), `gcg-engine`'s 48 builtin scripts are sorted into
data folders inside `builtin/`: `reactions/` (`Reaction_*.json`), `effects/`
(`Effect_Fix_*.json`) and `rules/` (`Card_Rule_*.json`, `_Global_LifeAsShield.json`). File names
stay as they are, since they match the `skillJson` keys in `SCRIPTS`; only the `include_str!`
paths in `builtin/mod.rs` gain the folder.

No module path changes, so no code outside the folder changes. The docs do: the moved heads have
entries in `player-quest/src/INDEX.md` (`cond.rs`, `content.rs`, `daily.rs`, `exec.rs`,
`shape.rs`), `player-watcher/src/INDEX.md` (`table.rs`), `gcg-engine/INDEX.md` (`src/builtin.rs`),
`resources/src/INDEX.md` (`binout/ability.rs`) and `src/open-shen-game/src/seam/INDEX.md`
(`widget.rs`), and rows in `081` (`seam/widget.rs`, player-quest's `daily.rs` and `content.rs`).
Steps 7 to 9 above apply.

## Phase 1: groups per crate

Root module counts exclude `lib.rs`. "Ext" is roughly how many files in other crates change.
A group's head imports or owns its children; files that only share a name prefix stay apart.

### `open-shen-world-scene` (37 -> 30), pilot

- `climate/`: `climate.rs` -> `mod.rs`, `climate_rates.rs` -> `codes.rs`. Ext 0.
- `weather/`: `weather.rs` -> `mod.rs`, `forecast.rs`. Ext 1.
- `world/`: `world.rs` -> `mod.rs`, `spring.rs`, `room_lock.rs`, `players.rs` (spring pool and
  room locks live on `OwnedScene`; `world.rs` calls `players`). Ext 3.
- `enter/` (exists): add `transfer_guard.rs` as `pub mod` (`multi/mp.rs` names it) and
  `unexpected_pos.rs` (its 15 s timer ends in `enter::begin_transfer`). Ext 1.
- Stays: `ids`, `scene`, `entity`, `kind`, `info`, `events`, `authority`, `peer` (26 to 175
  external files each), `movement`, `avatar_route` (only `script/fns/avatar_route.rs` uses it),
  `area`, `area_play`, `tags`, `level_config`, `time`, `cutscene`, `location`, `invoke`, `aoi/`,
  `team/`, plumbing.

### `open-shen-feature-activity` (106 -> 34)

`lib.rs` declares `pub mod activities;`. `activities/mod.rs` only declares modules, each at least
`pub(crate) mod`, since `kind.rs`, `lib.rs`'s `build()`, `dungeon_context.rs`, `testing.rs`,
`bartender.rs` and `cond_exec.rs` reach into them; modules that other crates name stay `pub mod`.

Domain groups inside `activities/` (each is one official activity split across files):

| Folder             | Files (new names)                                                            |
|--------------------|------------------------------------------------------------------------------|
| `vintage/`         | `vintage` (mod), `booth`, `camp`, `hunting`, `market`, `store`, `store_effect` |
| `roguelike/`       | `roguelike` (mod), `card`, `cell`, `gadget`, `run`                           |
| `rogue_diary/`     | `rogue_diary` (mod), `run`                                                   |
| `channeller_slab/` | `channeller_slab` (mod), `slab_buff` -> `buff`, `slab_loop` -> `loop_dungeon` |
| `expedition/`      | `expedition` (mod), `path`                                                   |
| `fungus_fighter/`  | `fungus_fighter` (mod), `fungus_training` -> `training`                      |
| `irodori/`         | `irodori` (mod), `master`                                                    |
| `op/`              | `op` (mod), `sign_in`, `bonus`                                               |
| `h5_activity/`     | `h5_activity` (mod), `red_point`                                             |

`channeller_slab` becomes `pub mod`, since `slab_buff` is named outside the crate.

Flat files in `activities/`: every other kind in `kind.rs`'s `KINDS` (`arena_challenge`, `aster`,
`bartender`, `bounce_conjuring`, `buoyant_combat`, `char_amusement`, `chess`, `coin_collect`,
`crucible`, `crystal_link`, `delivery`, `echo_shell`, `effigy`, `effigy_v2`, `electrohercules`,
`find_hilichurl`, `fleur_fair`, `gacha_activity`, `gcg_festival`, `gcg_pve`, `gear`,
`graven_innocence`, `hide_and_seek`, `instable_spray`, `lantern_rite`, `ley_line`, `luminance`,
`mist_trial`, `music_game`, `photo`, `salesman_mp`, `spice`, `summer_time`, `sumo`,
`treasure_hunt_v4`, `treasure_map`, `treasure_seelie`, `trial_avatar`, `water_spirit`,
`winter_camp`) and the activity-specific `mechanicus`, `dig`, `blessing`, `salesman`. The
`_v2`/`_mp`/`_v4` kinds have their own `KIND` and import nothing from their namesakes, so they
stay peers and `effigy` stays private.

At the root, `cond/` (`cond.rs` -> `mod.rs`, `cond_exec.rs` -> `exec.rs`, `pub(crate)`; 18
in-crate files) goes in its own commit, after the rest of this crate.

Stays at the root: `ability_group`, `activity_coin`, `activity_drop`, `assist`,
`avatar_selection`, `calendar`, `dungeon_context`, `event`, `exhibition`, `group_bundle`, `ids`,
`index`, `info`, `kind`, `lifecycle`, `mp_play`, `play`, `play_level`, `push_tips`,
`quest_content`, `record`, `region_search`, `retired_page`, `sale`, `score`, `stubs`,
`transfer_point`, `watcher`, plumbing.

Hazards:

- `include_str!` in `op.rs`, `h5_activity.rs` and `vintage_market.rs` each gain two `../`.
- `lib.rs` registers over 80 handlers by bare path (`vintage_market::...`, `slab_loop::...`).
- Heads that import their future children (`op.rs:21`, `vintage.rs:32-33`, `rogue_diary.rs:20`,
  `expedition.rs:24`, `cond.rs:20`) drop those imports (step 3).
- 58 files in other crates change, mostly `src/open-shen-game` seams.
- The crate's `INDEX.md` has about 110 entries; per the index skill, `src/activities/` gets its
  own `INDEX.md` and the crate index keeps one line for it.

`open-shen-script-feature-activity` is skipped (one binding file per activity).

### `open-shen-world-gadget` (54 -> 38)

- `chest/`: `chest` (mod), `blossom_chest` -> `blossom`, `boss_chest` -> `boss`, `reward_point`
  (its only in-crate user is `blossom_chest`). Ext about 5, including
  `src/open-shen-game/tests/seam.rs` and `coop/judge.rs`.
- `env_animal/`: `scene_env_animal` -> `mod.rs` (it spawns both kinds and `env_zones` imports its
  `ZoneCount`), `env_animal` -> `gadget`, `env_zones` -> `zones`. `monster/env_animal.rs` stays
  with the other monster files. Ext 1.
- `vehicle/`: `vehicle` (mod), `vehicle_save` -> `save`, `riders`, `phlogiston_ball`. Ext 0.
- `ability/`: `ability` (mod) and the ability-action executors `elem_ball`, `system_value`,
  `kill_self` (`pub(crate)`, `client.rs` uses it), `equip_parts`. Ext 0.
- `platform/`: `platform` (mod), `route` (`pub(crate)`, `gadget.rs` uses it). Ext 0.
- `custom_gadget/`: `custom_gadget` (mod), `custom_tree` -> `tree`. Ext 4.
- `interact/` (exists): add `view`, `echo_shell` (`interact/mod.rs:23` imports `echo_shell`; drop
  that import). Ext 1.
- Stays: `gadget`, `state`, `consts`, `trifle`, `gather`, `reward`, `rotation` (shared quaternion
  math), the single-gadget files, plumbing. `lib.rs` re-exports of `equip_parts`,
  `scene_env_animal` and `view` are repathed.

### `open-shen-player-quest` (49 -> 43), after phase 0

- `gate/`: `gate` (mod), `handler` (`pub(crate)`, 12 in-crate files), `report`. Ext 3.
- `exec/` (exists): add `exec_state` -> `state` (11 in-crate files). Ext 1.
- `cond/` (exists): add `cond_meet` -> `meet`. Ext 0.
- `persist/`: `persist` (mod), `persist_tasks` -> `tasks` (re-exported by `lib.rs`). Ext 0.
- `shape/` (exists): add `accept_text`; `examples/quest_accept_from_text.rs` changes. Ext 1.
- Stays: `state`, `event`, `intent`, `api`, `trigger`, `vars`, `scripts`, `chain`, the feature
  comps (`coop`, `giving`, `tribal`, ...), plumbing.

### `open-shen-world-combat` (32 -> 25)

- `buff/`: `buff` (mod), `creature_buff` -> `creature`.
- `hit/`: `hit` (mod), `evt` (`pub(crate)`), `recompute`.
- `element/`: `element` (mod), `reaction`.
- `hp/`: `hp` (mod), `debt`, `guard`, `healed`.
- Ext 0: `lib.rs` re-exports these.
- Stays: `invoke`, `forward` (the general relay; `chair.rs` uses it too), `statistic`,
  `mist_trial` (neither imports the other), `kill`, `life`, `revive`, the single-system files.

### `open-shen-world-home` (27 -> 20)

- `arrangement/`: `arrangement` (mod), `validate`, `comfort`, `defaults`. Ext about 2 plus
  `tests/pack.rs`.
- `plant/`: `plant` (mod), `crops`. Ext 0.
- `groups/`: `groups` (mod), `records`. Ext 2.
- `scenes/`: `scenes` (mod), `spawn`, `marks`. Ext 1.
- Stays: `edit` (the edit-mode session, used by `bgm`, `handlers`, `visitors`, `root`), `root`,
  `module`, `shop`, `summon`, `bgm`, `galleries`, `visitors`, `fish`, `frames`, plumbing.

### `open-shen-world-dungeon` (22 -> 17)

- `enter/`: `enter` (mod), `candidate`. Ext about 3.
- `revive/`: `revive` (mod), `points`. Ext 0.
- `instance/`: `instance` (mod), `level_config`, `data`, `pass` (stays `pub`; `def`, `enter`,
  `points`, `revive`, `settle` use it). Ext about 2.
- Stays: `def`, `entry` (the map's entrance list; nothing imports it), `settle`, `statue`,
  `tower`, `persistent`, `restart`, `combat_end`, plumbing. `lib.rs` names `candidate::` 14 times.

### `open-shen-world-group` (26 -> 23), low priority

- `tide/`: `tide` (mod), `pool_tide` -> `pool`. Ext 6.
- `event/`: `event` (mod), `trigger`. Ext 2.
- `scripts/`: `scripts` (mod), `oneoff_gather`. Ext 3.

### `open-shen-world-ability` (19 -> 16)

- `invoke/`: `invoke` (mod), `meta`, `init` (both `pub(crate)`; drop `invoke.rs:23`'s
  `use crate::meta;`). Ext 0.
- `area/`: `area` (mod), `zone` (`pub(crate)`, `team.rs` uses it). Ext 0.

### `open-shen-feature-exploration` (31 -> 24)

- `regional_play/`: `regional_play` (mod), `death_zone`, `death_zone_play`, `michiae_play` ->
  `michiae`. Ext 4.
- `natlan/`: declarations-only `mod.rs`, `natlan_bounty` -> `bounty`, `natlan_donation` ->
  `donation`, `tribal`. Ext 1. `lib.rs` names `tribal::` 10 times and `natlan_bounty::` 7.
- `reputation/`: `reputation` (mod), `request`. Ext 1 (`seam/exploration.rs`).
- `offering/`: `offering` (mod), `pari`. Ext 1.

### Smaller crates

| Crate                       | Groups                                                              | Ext |
|-----------------------------|---------------------------------------------------------------------|-----|
| `feature-gcg` (24 -> 21)    | `tavern/` (`tavern`, `scene`, `week`), `deck/` (`deck`, `gm_deck` -> `gm`) | 3 |
| `feature-match` (15 -> 12)  | `play/` (`play`, `mp_play` -> `mp`, `mp_play_battle` -> `mp_battle`, `scene_play` -> `scene`) | 3 |
| `feature-widget` (23 -> 22) | `capture/` (`capture`, `avatar_net`)                                | 1   |
| `feature-home` (15 -> 14)   | `make/` (`make`, `return_share`)                                    | 0   |
| `transport` (25 -> 23)      | `broker/` (`broker`, `nats`, `in_process`)                           | 0   |
| `resources` (21 -> 15)      | `pack/` (`pack`, `archive`, `manifest`), `area/` (`area`, `climate_area`, `common_polygon`, `environment_zone`, `weather_area`) | 0 |
| `protobuf-compiler` (13 -> 10) | `ir/` (`ir`, `boxing`, `payload`), `load/` (`load`, `spelling`; `options.proto` moves into `load/`) | 0 |
| `bootstrap` (12 -> 9)       | `http/` (`http`, `client_ip`, `limiter`; one `#[cfg(feature = "http")]` on `mod http`), `config/` (declarations-only: `doc`, `env`) | 0 |
| `src/open-shen-dispatch` (10 -> 8) | `gates/` (`gates`, `gate_list` -> `list`), `region/` (declarations-only: `region_list` -> `list`, `cur_region` -> `cur`) | 0 |

Notes:

- `transport`: `router` and `client_core` serve `hub/` as much as the broker, so they stay at the
  root. `settings` and `region_clock` stay too.
- `resources`: `climate_config` (`Server/ConfigClimate.json`) stays at the root.
- Fixture `include_str!` paths gain a `../` in `resources` (`archive.rs`, `manifest.rs`) and
  `dispatch` (`region_list.rs`).
- Heads that import their future child: `tavern.rs:26`, `make.rs:24`, `broker.rs:24`,
  `load.rs:11`, `regional_play.rs:16`, `reputation.rs:25`, `offering.rs:34` (step 3).

### Skipped

`gcg-engine` (one `Duel` state machine split by step; heavy `crate::` churn for no clarity),
`script-feature-activity`, `player-watcher`, `feature-tower`, `feature-role-combat`,
`src/open-shen-multi`, `ecs`, `types`, `feature-gacha`, `feature-craft`. Each is either one
feature split into peers or already grouped. Phase 2 revisits several of them.

## Phase 2: common-sense groups

The human, 12-08-2026: "use common sense to group them together". Files about the same thing
share a folder even when the head never imports them (their example: `player-watcher`'s
`table/world.rs`, `scene.rs`, `challenge.rs`, `dungeon.rs` -> `table/world/`). This phase adds to
Phase 1 and reaches subfolders. Each crate's Phase 1 and Phase 2 moves go in the same commit.
Ext counts are rough; the `rg` in steps 4-5 is the real list.

### Crate roots, on top of Phase 1

- `world-scene` (30 -> 26): `scene/` (`scene` mod, `tags`, `level_config`; ext 11); `movement/`
  (`movement` mod, `avatar_route` -> `route`); `area/` (`area` mod, `area_play` -> `play`);
  `enter/transfer/` (`transfer` mod, `dest` (at least `pub(super)`), `transfer_guard` ->
  `guard`); `enter/handshake/` (declarations-only: `state`, `handlers`, `burst`, `notify`);
  `aoi/vision/` (`vision` mod, `group_vision` -> `group`). `kind`, `peer`, `authority` stay (99
  and 26 external files).
- `world-gadget` (38 -> 32): `platform/` += `rotation` (only `route` uses it); new `loot/`
  (declarations-only: `guest_ban`, `item_limit`, `subfield`); `interact/` += `worktop`,
  `ui_interact` -> `ui`, `projector`.
- `world-combat` (25 -> 21): `life/` (`life` mod, `kill`, `revive`; ext 16); `hazard/`
  (declarations-only: `fall`, `drown`); `stats/` (declarations-only: `statistic` -> `fight`,
  `mist_trial`).
- `world-dungeon` (17 -> 14): `settle/` (`settle` mod, `statue`); `instance/` += `persistent`
  (drop `instance.rs`'s import of it); `enter/` += `entry` (`tests/pack.rs:5` changes).
- `world-group` (23 -> 18): `event/` += `packet`; `group/` (`group` mod, `home`, `origin`;
  `dynamic` stays); `scripts/` += `vm`, `timer`.
- `world-ability` (16 -> 12): `grant/` (`grant` mod, `team`, `area`, `zone`) replaces Phase 1's
  `area/`; `modifier/` (`modifier` mod, `props`, `reaction_source`; drop its `crate::props`
  import).
- `player-quest` (43 -> 40): `random/` (`random` mod, `rand_task` -> `task`); `vars/` (`vars` mod,
  `time_var` -> `time`); `scripts/` (`scripts` mod, `rewind`).
- `feature-activity` (34 -> 29): `play/` (`play` mod, `play_level` -> `level`, `mp_play` -> `mp`);
  `world/` (declarations-only: `ability_group`, `group_bundle`, `transfer_point`,
  `region_search`).
- `feature-gcg` (21 -> 19): `pvp/` (declarations-only: `matching`, `invite`); `challenge/`
  (`challenge` mod, `unlock`).
- `gcg-engine` (28 -> 25): `catalog/` (`catalog` mod, `tag`, `pack_cards` with its
  `OPEN_SHEN_TEST_PACK` gate); `pve/` (declarations-only: `artistry`, `intention`).
- `feature-widget` (22 -> 14): `widgets/` (declarations-only: `anchor`, `attach_group`, `detect`,
  `fireworks`, `light_stone`, `miracle_ring`, `toy_crystal`, `weather_wizard`, and Phase 1's
  `capture/` as `widgets/capture/`); `tests/pack.rs:7` changes.
- `ecs` (13 -> 12): `time/` (declarations-only: `clock`, `timer`); `prelude.rs` repathed.
- `transport` (23 -> 22): `wire/` (declarations-only: `envelope`, `payload`).
- `bootstrap` (9 -> 8): `config/` takes `common.rs` as its `mod.rs` (it holds `CommonConfig`).
- `data` (10 -> 6): `backend/` (declarations-only: `mongo`, `mysql`, `postgres`, `sql`, `sqlite`);
  each `#[cfg]` moves with its `mod` line and `mod backend` gets `cfg(any(...))` of them all.
- `script-feature-activity` (18 -> 5): `activities/` (declarations-only: `aster`,
  `crystal_link`, `dig`, `effigy`, `expedition`, `find_hilichurl`, `fleur_fair`,
  `fungus_fighter`, `graven`, `hide_and_seek`, `mist_trial`, `roguelike`, `treasure_map`,
  `winter_camp`).
- `resources` root (15 -> 13): `area/` += `climate_config`; `index/` (`index` mod, `names`).

### `resources` subfolders

Every `excel::*`, `server::*` and `binout::*` module is `pub(crate)` and reached from other crates
only through root `pub use`, so all of these have ext 0.

- `src/excel/` (98 -> 26):
  - `activity/` (`activity` mod and 39 children, every module only `ActivityTables` loads:
    `activity_sale` -> `sale`, `activity_time_group` -> `time_group`, `gacha_activity` -> `gacha`,
    `h5_activity` -> `h5`, `op_activity` -> `op`, `trial_avatar_activity` -> `trial_avatar`, and
    `aster`, `avatar_selection`, `bartender`, `beyond`, `bounce_conjuring`, `buoyant_combat`,
    `char_amusement`, `chess`, `crystal_link`, `delivery`, `echo_shell`, `effigy`,
    `electrohercules`, `fleur_fair`, `fungus_fighter`, `gear`, `graven_innocence`,
    `hide_and_seek`, `irodori`, `irodori_chess`, `ley_line`, `photo`, `ranked_match`, `reunion`,
    `rogue_diary`, `roguelike`, `salesman`, `salvage`, `spice`, `sumo`, `treasure_map`,
    `vintage_market`, `winter_camp`). Their 164 `super::activity::table` calls become
    `super::table`.
  - `quest/` (`quest` mod, `quest_check` -> `check`, `quest_place` -> `place`, `random_quest` ->
    `random`, `talk`, `scenery`, `personal_line`, `anecdote`, `abyss_war`, `bargain`, `giving`,
    `holy_soil`, `inference`, `coop`, `daily_task`, `rand_task`).
  - `exploration/` (`exploration` mod, `aranara`, `group_link`, `hunting`, `region_search`,
    `routine`, `tribal`).
  - `ability/` (`ability` mod, `ability_prop` -> `prop`, `combat`, `feature_tag`).
  - `dungeon/` (`dungeon` mod, `matching`, `gallery`, `multistage`).
  - `gadget/` (`gadget` mod, `fish`, `snezhnaya_train`).
  - `item/` (`item` mod, `miracle_ring`, `weapon`).
  - `avatar/` (`avatar` mod, `rename`).
  - `watcher/` (`watcher` mod, `watcher_type` -> `trigger`).
  - Stays: `quest_type` (its `TypeName` is shared), `tower` (its `LocalTime` is shared), and the
    single-system files. A `super::x` whose target stays at the excel root becomes
    `crate::excel::x`.
- `src/server/` (54 -> 13), declarations-only folders except `drop/`:
  - `activity/` (`activity_cond_group` -> `cond_group`, `activity_cond_server` -> `cond_server`,
    `activity_drop` -> `drop`, `activity_exec` -> `exec`, `activity_item_limit` -> `item_limit`,
    `activity_schedule` -> `schedule`, `bonus_activity_schedule` -> `bonus_schedule`,
    `sign_in_schedule`, `exhibition`).
  - `gcg/` (the six `gcg_*` files, prefix dropped).
  - `drop/` (`drop` mod, `drop_material` -> `material`, `chest_drop` -> `chest`,
    `chest_drop_fix` -> `chest_fix`, `fish_drop` -> `fish`, `subfield`, `reward_control`).
  - `quest/` (`quest_accept` -> `accept`, `quest_coop_point` -> `coop_point`, `coop_point_end`,
    `video_key`, `group_var_writer`).
  - `daily_task/` (`daily_task_finish_exec` -> `finish_exec`, `daily_task_pool` -> `pool`,
    `daily_attendance` -> `attendance`).
  - `item/` (`item_limit` -> `limit`, `material_delete`, `main_prop_guarantee`,
    `reliquary_weight`).
  - `world/` (`death_zone`, `team_ability_zone`, `regional_play`, `viewpoint_oneoff`, `vision`,
    `world_spawn` -> `spawn`, `gadget_controller`).
  - `challenge/` (`tower_override` -> `tower`, `role_combat_act` -> `role_combat`, `ley_line`).
  - `avatar/` (`avatar_card_change` -> `card_change`, `recommendation`, `exclusive_rule`).
  - `dungeon/` (`challenge_count`, `strengthen`).
  - `home/` (`home_auto_gen` -> `auto_gen`, `home_group` -> `group`, `home_wood` -> `wood`).
  - Stays: `reward_plan`, `group_link_default`.
- `src/binout/` (16 -> 7): `scene/` (`scene_npc_born` -> `npc_born`, `scene_point` -> `point`,
  `scene_point_array` -> `point_array`, `scene_route` -> `route`, `level_layout`, `world_area`);
  `entity/` (`entity` mod, `level_entity` -> `level`, `gadget`); `ability/` += `ability_group` ->
  `group`, `global_combat`.

### Other subfolders

A child that its folder's `mod.rs` table (`HANDLERS`, `EXECS`, ...) names through `pub(super)`
items needs those widened to `pub(in crate::<folder>)` once it sits one level deeper. A
`use super::{...}` that reached the old parent becomes `use crate::<old parent>::{...}`.

- `player-watcher/src/table/` (10 -> 6): `world/` (`world` mod, `scene`, `challenge`,
  `dungeon`); `avatar/` (`avatar` mod, `equip`). One `use world::{challenge, dungeon, scene};` in
  `table/mod.rs` keeps its 49 refs readable. Root: `global/` (`global` mod, `push_tips`).
- `player-quest/src/exec/` (12 -> 9, with Phase 1's `state`): `world/` (`world` mod, `scene`, `vehicle`, `deferred`);
  `trial/` (`trial` mod, `mirror`). `src/content/`: `world/` (declarations-only: `scene`,
  `group`, `dungeon`), matching `exec/world/`.
- `player-core/src/item/` (22 -> 14): `weapon/` (`weapon` mod, `awaken`); `relic/` (`relic` mod,
  `relic_upgrade` -> `upgrade`, `guarantee`, `strongbox`); `limits/` (`limits` mod,
  `output_limit` -> `output`, `obtain_total`, `drop_count`); `use_item/` (`use_item` mod,
  `cooldown`).
- `player-core/src/avatar/` (22 -> 16): `rename/` (`rename` mod, `rename_audit` -> `audit`);
  `skin/` (`skin` mod, `fashion`); `skill/` (`skill` mod, `depot`); `force/` (`force` mod,
  `strengthen`); `props/` (`props` mod, `extra_prop` -> `extra`).
- `player-core/src/basic/`: `profile/` (`profile` mod, `audit`, `birthday`).
  `src/scene_progress/`: `marks/` (`marks` mod, `mark_tips` -> `tips`).
- `world-play/src/gallery/` (20 -> 6): `kinds/` (`kinds` mod, `GalleryKind` keeps its path, plus
  `balloon`, `bounce_conjuring`, `buoyant_combat`, `char_amusement`, `coin_collect`, `counts`,
  `electrohercules`, `fall`, `flower`, `handball`, `hide_and_seek`, `instable_spray`,
  `irodori_master`, `luminance`, `vintage_hunting`); ext 11. `src/multistage/`: `chess/`
  (`chess` mod, `chess_card` -> `card`, `chess_effect` -> `effect`).
- `world-ability/src/exec/actions/` (19 -> 15): `hp/` (`hp` mod, `debt`, `revive`); `skill/`
  (`skill` mod, `cooldown`); `buff/` (`buff` mod, `resistance`).
- `script/src/fns/` (15 -> 10): `scene/` (`scene` mod, `level_tag`, `points`, `force`);
  `player/` (`player` mod, `avatar_route`, `vision`). The `fns/mod.rs` doc line says "one file
  per class" and needs rewording.
- `script-world-play` (10 -> 5): `gallery/` (`gallery` mod, `kinds`, `ability`); `multistage/`
  (`multistage` mod, `fleur_fair`, `hide_and_seek`, `tower_defense`).
- `script-world-gadget`: `controller/` (`controller` mod, `context`).

### Binaries under `src/`

- `open-shen-game/src/seam/` (87 -> 29), last of all, since every other batch rewrites callers
  there. Children registered from `seam/mod.rs`'s `build()` keep that call order (it is
  deliberate: `activity_drop` must be the second `MonsterDied` subscriber); only the 68 bare
  paths change, and the children's `pub(super)` items widen to `pub(in crate::seam)`.
  - `activity/` (`activity` mod, `activity_drop` -> `drop`, `activity_dungeon` -> `dungeon`, and
    the kind seams `arena_challenge`, `aster`, `bounce_conjuring`, `buoyant_combat`, `chess`,
    `coin_collect`, `crystal_link`, `echo_shell`, `effigy_v2`, `electrohercules`, `fleur_fair`,
    `fungus_fighter`, `fungus_training`, `gacha_activity`, `graven_innocence`, `hide_and_seek`,
    `instable_spray`, `irodori_chess`, `irodori_master`, `ley_line`, `luminance`, `mechanicus`,
    `mist_trial`, `ranked_match`, `rogue_diary`, `roguelike`, `trial_avatar`, `vintage`,
    `winter_camp`), keeping the `feature-activity` gate; children with extra features keep their
    own `#[cfg]`. `char_amusement` stays (world-play-only gate). Gets its own `INDEX.md`.
  - `quest/` (`quest` mod, `quest_entity` -> `entity`, `quest_exec` -> `exec`, `quest_transmit`
    -> `transmit`, `quest_vehicle` -> `vehicle`, `rand_task`).
  - `dungeon/` (`dungeon` mod, `dungeon_entry` -> `entry`, `tower`).
  - `role_combat/` (`role_combat` mod, `role_combat_stage` -> `stage`).
  - `home/` (`home` mod, `home_world` -> `world`).
  - `exploration/` (`exploration` mod, `fishing`, `hunting`, `pari`).
  - `play/` (declarations-only: `matched_play` -> `matched`, `mp_play` -> `mp`, `mp_play_battle`
    -> `mp_battle`, `scene_play` -> `scene`, `draft`).
  - `scene/` (`scene` mod, `climate`, `weather_lock`, `game_time_lock`, `pathfinding`).
  - `avatar/` (`avatar` mod, `equip`, `item`, `team`, `revive`).
  - `gcg/` (declarations-only: `tavern`, `gcg_festival` -> `festival`, `gcg_pve` -> `pve`).
  - `audit/` (`audit` mod, `rename_audit` -> `rename`).
  - `widget/` (exists): `capture/` (`capture` mod, `avatar_capture` -> `avatar`).
  - Stays: `achievement`, `craft`, `shop`, `gacha`, `facts`, `routes`, `intents`, `interact`,
    `watcher`, `monster_drop`, `tree`, `spring`, `phlogiston`, `txn`, `char_amusement`,
    `reunion`, `reunion_brief` (different feature gates).
- `open-shen-game/src/` root: `report/` (declarations-only, `pub mod`: `quest_report` ->
  `quest`, `watcher_report` -> `watcher`); `src/main.rs` and
  `src/open-shen/src/all_in_one/mod.rs` change.
- `open-shen-game/src/coop/` (16 -> 10): `home/` (`home` mod, `home_apply` -> `apply`,
  `home_entry` -> `entry`, `home_save` -> `save`); `apply/` (`apply` mod, `playstation`,
  `matchjoin`); `chat/` (`chat` mod, `world_chat` -> `world`).
- `open-shen-game/src/console/` (14 -> 8): `commands/` (`commands` mod, `combat` (stays
  `pub mod`, `tests/groups.rs` names it), `scene`, `time`); `frontend/` (`frontend` mod, `chat`,
  `stdin`, `serve`).
- `open-shen-game/src/multi/`: `mail/` (`mail` mod, `mailbox`).
- `open-shen-sdk/src/http/` (18 -> 13): `gacha/` (`gacha` mod, `gacha_details` -> `details`,
  `gacha_items` -> `items`); `register/` (`register` mod, `turnstile`); `login/`
  (declarations-only: `granter`, `passport`, `shield`). Moved `include_str!`s gain a `../`.
- `open-shen-sdk/static/` (29 files): `pages/` (the 6 `.html`) and `stubs/` (the 23 `.json`);
  6 `include_str!` paths and the `concat!` in `http/stubs.rs` change.
- `open-shen-dispatch`: Phase 1's `region/` += `seal`, `maintenance`.
- `open-shen-robot` (8 -> 4): `replay/` (`replay` mod, `client`, `rewrite`); `recording/`
  (`recording` mod, `log`); `codec/` (`codec` mod, `json`).
- Skipped: `open-shen-gate`, `open-shen-node`, `open-shen-dbgate`, `open-shen-multi`, `open-shen`.

## Phase 3: second pass

The human, 12-08-2026, after Phase 2: `feature-exploration` and crates like it still have many
free files at the root. Phase 3 groups what Phases 1 and 2 left. Settled with the human:

- **Three files make a group.** Any three or more files about one thing share a folder, even
  where the name or fit is debatable. A doubtful pick of two files stays at the root.
- **`open_world/`, not `world/`**, for `feature-exploration`'s open-world systems (every handler
  there takes a `world` parameter); `script-feature-exploration` mirrors it, in the same commit.
- **`gcg-engine` is grouped**, reversing Phase 1's skip.

Resolved per crate (these override the sections below):

- `world-combat`: no `skill/`. `energy` joins `vitals/` (`stamina`, `satiation`, `energy`);
  `share_cd` stays at the root.
- `script-world-gadget`: `env_animal` stays at the root; `gadget/` takes the other four.
- `world-scene`: `location` moves into `movement/` (three files).
- `world-group`: `dynamic` joins `group/`.
- `transport`: no `login/`; `ticket` and `hotfix` stay at the root.
- `player-watcher`: `global/` takes `world_watcher.rs` under its own name, away from
  `table/world/`.
- `feature-tower`: `record/` (`record`, `schedule`, `skip`) as proposed.
- `feature-gacha`: `wish/` (`wish`, `roll`, `card`, `history`) as proposed.
- `protobuf`: `reflect/` and `wire/` as proposed; `encode` and `entity_id` stay at the root
  (generated code names them).
- `kcp`: `server/` (`server`, `control`, `clock`) as proposed.
- `admin`: `service/` only; `auth` and `tls` stay at the root.
- `gate`: `table` joins `session/`.
- `player-quest`: `pages/` as proposed.

Counts below exclude `lib.rs` and `main.rs`; "ext" counts files outside the crate. The `rg` in
"How to move one module" is the real list.

### Batch A: exploration, quest, activity, card game

Counts are root `.rs` files excluding `lib.rs`, on `refactor/folder-modules` with Phases 0-2 applied.
"ext" = files outside the crate naming the moved path (crate's own `tests/`/`examples/` named
separately). Counts drift; the `rg` from "How to move one module" is the real list.

#### `open-shen-feature-exploration` (20 -> 8)

- `world/`: declarations-only, the open-world plays that load groups into the owner's world:
  `blossom`, `hunting`, `routine`, `region_search`, `group_link`, `fishing` (all `pub mod`) and
  `regional_play/` moved whole as `world/regional_play/` (its `mod.rs`, `death_zone`,
  `death_zone_play`, `michiae` unchanged). `lib.rs`: `pub mod world`. ext about 17:
  `src/open-shen-game` (`seam/exploration/mod.rs`, `seam/exploration/hunting.rs`,
  `seam/exploration/fishing.rs`, `console/commands/mod.rs`, `preset.rs`, `seam/widget/mod.rs`,
  `seam/widget/toy_crystal.rs`, `seam/widget/light_stone.rs`), `script-feature-activity`
  (`activities/treasure_map.rs`, `activities/dig.rs`, `bundle_play.rs`, `testing.rs`) and every
  binding in `script-feature-exploration`.
- `city/`: `city` (mod; Statues of the Seven), `explore` (area points; reads `city`'s
  `scene_of_area`, and the reputation explore claim reads it), `reputation/` moved whole as
  `city/reputation/` (`mod.rs`, `request.rs`). `explore` and `reputation` stay `pub mod`. City's
  own path is unchanged (ext 4, no rewrite); explore ext 2 (`console/commands/mod.rs`,
  `seam/exploration/mod.rs`), reputation ext 1 (`seam/exploration/mod.rs`).
- `events/`: `events` (mod), `groups` (`pub mod`; `GroupRequest` is an `Intent` like the ones
  `events.rs` already holds: "asks the world to do"). Events path unchanged (ext 3); groups ext 2
  (`seam/intents.rs`, `seam/exploration/mod.rs`).
- `conds/`: `conds` (mod; the open state conds), `open_state` (the open state names those rows
  carry), `pub(crate) mod`. ext 0.
- Stays at root: `persist`, `proto`, `testing`, `watchers` (plumbing: save parts, generated
  messages, harness, watcher reports); `reward` (13 in-crate users across every folder);
  `daily` (day and week clock, 8 users across `world/`, `city/` and `natlan/`); `investigation`
  (the handbook, alone); `aranara` (quest-set collection state, alone). Folders `natlan/` and
  `offering/` stay as Phase 1 left them.
- Traps:
  - `lib.rs` names the `world/` children bare 30 times (`hunting::` 9, `region_search::` 6,
    `blossom::` 5, `regional_play::` 4, `routine::` 3, `group_link::` 2, `fishing::` 1) and
    `reputation::` 11 times; `natlan::tribal::warn_unresolved` in `init_world` is unaffected.
  - `events.rs:10` imports `crate::blossom::BagReward`; rewrite to `crate::world::blossom`.
  - `crate::blossom::revise_level` is called from `hunting.rs`, `region_search.rs` and
    `natlan/bounty.rs`; `crate::reputation::request::REPUTATION_PARAM` from `hunting.rs` and
    `natlan/bounty.rs`; `reputation/mod.rs:30` imports `crate::hunting` (the cycle crosses two
    new folders, so both paths change in each).
  - Self paths inside the moved folders: `regional_play/michiae.rs:12,168`,
    `regional_play/death_zone_play.rs:9,10,407`, `reputation/request.rs:21`,
    `reputation/mod.rs:28` all spell `crate::regional_play`/`crate::reputation`.
  - `open_state` is aliased `as names` in `offering/mod.rs:36`, `reputation/mod.rs:30`,
    `natlan/tribal.rs:27`; `investigation.rs:26` imports it bare while player-core's is
    `player_open_state`. `offering/mod.rs:11` and `testing.rs:10` import player-core's
    `open_state` by the same bare name, so never `use crate::conds::open_state;` there.
  - `world` is also every handler's `world: &mut World` parameter and `open_shen_ecs::world`
    (`testing.rs:7`). Module and value namespaces differ so it compiles (feature-activity's
    `world/` already does), but it reads oddly; `open_world/` is the alternative.
  - `persist.rs` imports 19 modules, 11 of them moved; `testing.rs:77` imports
    `crate::{city, investigation, offering, reputation}`; `watchers.rs:16` imports
    `crate::{CityId, city, explore, offering, reputation}`.
  - `lib.rs:189`'s `include_str!` of `burst.rs` stays put. No `#[cfg]` on a moved `mod` line.

#### `open-shen-script-feature-exploration` (8 -> 2)

- `world/`: declarations-only, mirroring the feature crate (and `script-feature-activity`'s
  `activities/`): `blossom`, `fishing`, `group_link`, `hunting`, `region_search`,
  `regional_play`, each `pub(super) mod`. ext 0.
- Stays at root: `owner` (`scene_owner`, which every binding imports, plus the city, offering
  and Aranara reads), `testing` (plumbing).
- Traps: `lib.rs`'s `install` calls six `<child>::install` bare. Each child's
  `use open_shen_feature_exploration::<child>` becomes `...::world::<child>` in the same move
  as the feature crate's `world/` (one commit, or the script crate breaks). `blossom.rs:10`
  already aliases world-gadget's `blossom` as `blossom_chest`; keep it.

#### `open-shen-player-quest` (30 -> 15)

- `chapter/`: `chapter` (mod), `tribal` (Tribal Chronicles chapter states; only `chapter` and
  `notify` call it), `pub(crate) mod`. ext 0.
- `talk/`: `talk` (mod), `anecdote` (only `talk` calls it). Talk's path unchanged (ext 2 plus
  `tests/pack.rs`); anecdote `pub(crate) mod`. ext 0.
- `lifecycle/`: `lifecycle` (mod), `reward` (the parent finish reward; only `lifecycle` calls
  it). ext 0.
- `story/`: declarations-only: `coop` (story co-op, official `PlayerCoopComp`), `personal_line`
  (official `PlayerPersonalLineComp`), `config_time` (Excel time strings; only those two read
  it, `pub(crate)`). `coop`, `personal_line` `pub mod`. ext 1 (`seam/home/world.rs`) plus
  `tests/pack.rs:14`.
- `pages/`: declarations-only, the client pages a parent quest opens mid-quest: `abyss_war`,
  `bargain` (`pub mod`), `check`, `inference` (`pub mod`), `rename`. ext 0.
- `analysis/`: declarations-only, 080's static checks: `chain` and `shape/` moved whole as
  `analysis/shape/` (`mod.rs`, `begin.rs`, `accept_text.rs`), both `pub mod`. ext 1
  (`report/quest.rs:10,148`) plus `examples/quest_chain_check.rs:10`,
  `examples/quest_accept_shape.rs:8`, `examples/quest_accept_from_text.rs:8,12`,
  `tests/pack.rs:11,16`, and the crate `INDEX.md` lines naming `shape::accept_text::infer` and
  `chain::ChainCheck`.
- Stays at root: `config`, `error`, `handlers`, `proto`, `testing` (plumbing); `state` (37 ext),
  `event` (25), `intent` (22), `api` (18), `trigger` (14), `reads` (`WorldReads`, 27 in-crate);
  `ops` (the queue, 33 in-crate users), `notify` (packet builders, 23 users); `giving` (ext 2,
  its own official comp); `occupancy` (NPC and place holds read by `lifecycle`, `random`,
  `anecdote`, `notify`, `persist`).
- Traps:
  - `chapter.rs:56` calls `crate::tribal::chapter_changed` inline; `talk.rs:334` calls
    `crate::anecdote::finish` inline (no `use`, so no E0255, but both need the rename).
  - `lifecycle.rs:37` `use crate::{coop, inference, random, reward};` splits three ways
    (`reward` becomes its own child: drop it from that list).
  - Multi-name imports: `cond/mod.rs:24` (`coop`, `personal_line`, `talk`),
    `exec/mod.rs:26` (`bargain`, `coop`), `content/mod.rs:32` (`bargain`, `coop`, `rename`,
    `talk`), `notify.rs:10` (`inference`), `persist/tasks.rs:9,11,14`.
  - Inline `crate::check::` calls: `notify.rs:70`, `content/records.rs:92`,
    `exec/records.rs:54`. `api::check_state` is a different name; leave it.
  - `lib.rs` bare paths: `coop::` 13, `personal_line::` 7, `talk::` 3, `anecdote::` 3,
    `abyss_war::` 3, `bargain::` 3, `inference::` 3, `lifecycle::` 2, `rename::` 2, `check::` 1.
  - Test helpers `fn talk` in `chain.rs:1847`, `shape/mod.rs:1033`, `shape/begin.rs:244` sit in
    test modules and shadow nothing that moves.
  - `lib.rs:229`'s `include_str!` stays put. `pages/` is the weakest name here; drop it if the
    human prefers those five at the root.

#### `open-shen-feature-activity` (25 -> 11)

- `calendar/`: `calendar` (mod), `lifecycle` ("records follow the calendar"; the two call each
  other). Calendar path unchanged; lifecycle stays `pub mod`, ext 2
  (`seam/exploration/mod.rs:1107,1143`, `seam/activity/mod.rs:71`).
- `info/`: `info` (mod; `ActivityInfo` as sent), `activity_coin` -> `coin` (coins listed in each
  info; `pub(crate)`, `lib.rs` registers it), `push_tips` (tips listed in `ActivityInfoNotify`,
  `pub mod`). `info` becomes `pub mod` (was private) because `push_tips` is named by
  `script-feature-activity/src/activity.rs:3`. ext 1.
- `progress/`: declarations-only: `watcher` (`pub(crate)`), `score`, `exhibition` (both
  `pub mod`); the three import each other and are a player's progress inside an activity.
  `progress` is `pub mod`. ext 5 (`script-feature-activity`: `exhibition.rs`, `lib.rs`,
  `testing.rs`; `console/commands/mod.rs:2162`).
- `quest/`: declarations-only: `quest_content` -> `content` (`pub mod`), `retired_page`
  (`pub(crate)`; the `FINISH_PLOT` stand-in through player-quest's plot path). ext 1
  (`seam/activity/mod.rs:73`).
- `avatar/`: declarations-only: `avatar_selection` -> `selection` (`pub(crate)`, `handlers.rs:20`),
  `assist` (`pub mod`). ext 2 (`multi/social.rs:19`, `seam/activity/mod.rs:69,594`).
- `handlers/`: `handlers` (mod), `stubs` (handlers for the kinds with no module). Handlers path
  unchanged. ext 0.
- Stays at root: `proto`, `save`, `testing` (plumbing); `ids` (90 users), `record` (81), `kind`
  (54), `dungeon_context` (53, 13 ext), `index` (13), `event` (re-exported, the seam's quest
  facts); `activity_drop` and `sale` (each alone: drops and weapon sale ratio; a pair would need
  a weak name).
- Traps:
  - `calendar.rs:15` imports `crate::lifecycle::refresh_all`; `info.rs:12` imports
    `crate::activity_coin::owned_coins`; `watcher.rs:17,22,381` import `exhibition` and `score`
    (all just repath, no module-name import).
  - `stubs.rs:117` `include_str!("../../open-shen-proto/base/proto/cmd_activity.proto")` gains
    one `../`.
  - Nine-plus files alias `open_shen_player_watcher::{self as watcher}` (`play/level.rs:6`,
    `activities/aster.rs:11`, ...): a bare `watcher::` grep hits 52 files, but only 6 name
    `crate::watcher`. Rewrite only those.
  - `activities/mist_trial.rs:7` imports player-core's `avatar` module bare; never
    `use crate::avatar;` there. `activities/irodori/mod.rs:806` has a module-level
    `fn progress` (value namespace, no clash with `crate::progress`).
  - `lib.rs` bare paths: `handlers::` 10 (unchanged), `lifecycle::` 8, `watcher::` 2,
    `exhibition::` 2 (`r.persist(exhibition::EXHIBITIONS)`, `ExhibitionReads`),
    `calendar::`, `activity_coin::`, `retired_page::`, `stubs::` 1 each; `RulesConfig`'s
    `retired_page_stand_in` field is a string match, not a path.
  - New entries go in the crate's root `INDEX.md`; `src/activities/INDEX.md` is untouched.

#### `open-shen-gcg-engine` (22 -> 9)

Every module is private and re-exported by `lib.rs`, so ext is 0 for all of these; the cost is
in-crate and the `lib.rs` `pub use` lines.

- `script/`: `script` (mod; the `Server/Gcg/Skill/` schema defining `Effect`, `Trigger`,
  `Modifier`), `effect` (the `Effect` interpreter), `trigger` (trigger runs, `Condition`,
  `Value`), `modifier` (modifiers in play), `builtin/` moved whole as `script/builtin/`
  (`pub(crate)`, `catalog/mod.rs:14` uses it). All `pub(crate) mod`.
- `damage/`: `damage` (mod; `Duel::deal`), `reaction` (auras and attach tokens).
- `view/`: `view` (mod; `Duel::view`/`render`), `output` (`Pack`, `Msg`), `preview` (skill
  preview), all `pub(crate)`.
- `ops/`: `ops` (mod; `Operation`, `Duel::apply`), `gm` (`GmChange` is `Operation::Gm`).
- `dice/`: `dice` (mod), `rng` (`DuelRng`; only `dice` and `state` use it).
- Stays at root: `error`, `proto`, `testing` (plumbing); `store` (to and from store messages and
  the replay, the crate's `persist`); `ids`, `state`, `phase`, `setup`, `resolve` (the duel core,
  14 to 29 in-crate users each). Folders `ai/`, `catalog/`, `pve/` unchanged.
- Traps:
  - Heads importing a future child: `damage.rs:9` (`reaction::attach_token`), `view.rs:3`
    (`output`), `ops.rs:8` (`gm::GmChange`), `dice.rs:4` (`rng::DuelRng`). Item imports, so
    repath only.
  - `lib.rs` re-exports to repath: `effect::DICE_MAX`, `gm::GmChange`, `output::{...}`,
    `preview::{...}`, `reaction::{Aura, attach_token}`, `rng::DuelRng`.
  - Moving `builtin/` keeps its 48 `include_str!("reactions/...")`-style paths (relative to
    `builtin/mod.rs`, data moves with it). `ai/tree.rs:23`'s `default.json` is unaffected.
  - `#[cfg(any(test, feature = "test-catalog"))] mod testing;` stays in `lib.rs`;
    `catalog/pack_cards.rs` keeps its `OPEN_SHEN_TEST_PACK` gate.
  - `catalog/pack_cards.rs:207` defines `fn effect` and `effect.rs:3951` a test `fn effect`;
    neither file imports the `effect` module by that name today, keep it that way.
  - Churn: `output` 17 in-crate files, `trigger` 10, `reaction` 5, `effect` 4, `modifier` 3.

#### `open-shen-feature-gcg` (15 -> 11)

- `pvp/` (declarations-only, exists): add `arena` (the 7.2 arena queues for match 201;
  `pvp/matching.rs:14` already imports it, `pub(crate)`, `duel.rs` and `login.rs` use it) and
  `festival` (Heated Battle Mode picks a match's or invite's game; `pvp/invite.rs:15`,
  `pvp/matching.rs:16,165`; `pub mod`). ext 1 (`seam/gcg/festival.rs:5`). Reword
  `pvp/mod.rs`'s doc line.
- `challenge/` (exists): add `guide` (tutorial levels over `GcgChallenges::guide_progress`;
  `pub(crate)`, `duel.rs` uses it). ext 0.
- `deck/` (exists): add `items` (the cards, faces, backs and fields a deck draws on; `deck/gm.rs:11`
  imports it, `pub mod`). ext 0 plus `tests/pack.rs:5`.
- Stays at root: `persist`, `proto`, `testing`, `watchers`, `login` (plumbing: save, generated,
  harness, watcher reports, login burst); `model` (22 in-crate, 3 ext), `duel` (the player's
  half of every duel, 10 users), `intent` (3 ext); `pick` (drafts serve journey stages and
  Heated Battle Mode, so neither PvE nor PvP), `pve` (PvE activity duels, alone), `progress`
  (Invokation level, 3 ext).
- Traps: `lib.rs` names `arena::` 8 times and `items::` 2 (`items::claim`, `on_player_event`);
  `watchers.rs:15,16` import `crate::festival` and `crate::items`. No `include_str!` or `#[cfg]`
  on a moved line.

#### Docs for every crate above

Rewrite the crate's `INDEX.md` entries (root `INDEX.md`, except `player-quest`'s
`src/INDEX.md`), its `## open-shen-<crate>` section of `081` (89, 102, 141 and 66 `.rs` names for
exploration, quest, activity and gcg; gcg-engine has none), and its `docs/CATALOGUE.md` `Crates:`
lines (13, 25, 8, 7, 12). `feature-exploration` and `script-feature-exploration` share `world/`
paths, so they go in one commit.

### Batch B: world crates

Counts exclude `lib.rs`, as Phase 1 does. "Ext" is the number of files outside the crate that
name the module path (`rg -l "open_shen_<crate>::(\{[^}]*\b)?<m>\b"`); `lib.rs` re-exports
cover most other users. "In" is in-crate files naming `crate::<m>`.

#### `open-shen-world-gadget` (21 -> 11)

- `gadget/`: `gadget` (mod), `consts` (in 33), `state` (in 12), `death` (in 13). All three stay
  `pub mod`. Ext 9 (`consts` 1: script-world-gadget `gadget.rs`; `state` 6: game seams; `death`
  2: `seam/widget/detect.rs`, `seam/exploration/pari.rs`). `gadget` keeps its path (ext 6).
- `loot/` (exists, declarations-only): += `trifle` (world drops; `loot/subfield.rs:17` already
  imports it), `reward` (general reward gadgets and the claim rules chests and the statue
  share). Both `pub mod`. Ext 17 (`trifle` 10, `reward` 7, incl. `world-dungeon/settle/statue.rs`).
  Its `//!` line ("Drop rules shared by gadgets and monsters...") widens to cover drops and rewards.
- `spawn/`: declarations-only, `world_spawns` -> `overlay` (the `WorldSpawns` overlay), `wave`
  (`CreateGadgetWave` grid), `amber_wind` (spawn id swap by statue level). All `pub mod`. Ext 3
  (game `lib.rs`, script-world-gadget `gadget.rs` names `wave::wave_layout`,
  `seam/exploration/mod.rs`).
- `vehicle/` (exists): += `operate` (stays `pub mod`). `vehicle/mod.rs:52` and
  `phlogiston_ball.rs:15` already import it, and it imports `vehicle::{DRIVER_SEAT, ...}`. Ext 0.
- Stays at root: `error`, `persist`, `proto`, `testing` (plumbing); `client` (its own entity
  origin, used by `ability/`, `monster/`, `fish_pool/`, `env_animal/`); `weapon` (avatar and
  monster weapon entities); `gather` (ext 10, its own kind with respawn); `gear`, `play`,
  `roguelike` (single official comps, nothing to share a folder with); `snezhnaya_train` (alone;
  it is a `CurveMoveGadget`, not a `Vehicle`).
- Traps:
  - `gadget.rs:41,43` import `crate::consts::{...}` and `crate::death::DieDrop`. They are item
    imports, not module imports, so no E0255; they become `self::`/`crate::gadget::` paths.
    `gadget.rs:723` names `crate::death::die_by_script`.
  - `gadget.rs:34` is `use crate::amber_wind;`, a module import, so it becomes
    `crate::spawn::amber_wind`. `chest/mod.rs:15` names `crate::amber_wind::CityLevelRead`.
  - In `lib.rs`, bare `death::` (lines 59, 111, 135, 136, 263, 387) sits beside
    `monster::death::` (74, 133, 134, 264). Rewrite with `(^|[^:\w])death::` so the monster lines
    stay as they are. Also `consts::` (58, 168), `state::` (91, 157, 160, 270, 380), `trifle::`
    (262), `reward::` (90), `operate::` (199, 363).
  - Name overlap, not a collision: `gadget/death.rs` and `monster/death.rs`; `gadget/` and
    `env_animal/gadget.rs`.
  - No `include_str!`, no `#[cfg]` on these mod lines.

#### `open-shen-script-world-gadget` (8 -> 3)

- `gadget/`: `gadget` (mod), `env_animal`, `platform`, `play`, `vehicle`. All `pub(crate) mod`,
  since `lib.rs` calls `play::on_stage_changed` and each child's `install`. Ext 0 (every mod is
  private today).
- Stays at root: `testing` (plumbing); `hp` (spans gadgets and monsters); `monster` (its own
  `ScriptLib` class half, 1608 lines).
- Traps:
  - The children's `use crate::gadget::{find_gadget, vector}` (`play.rs:13`, `vehicle.rs:8`,
    `hp.rs:15`) keeps working unchanged.
  - Every file has a `fn install`: that is fine, but `lib.rs`'s `install` chain (lines 55-63)
    becomes `gadget::platform::install` and so on.
  - Doubt: `env_animal` (`SwitchSceneEnvAnimal`) is scene-wide rather than per-gadget. Drop it
    from the group if that reads wrong (8 -> 4).

#### `open-shen-world-scene` (17 -> 14)

- `world/` (exists): += `time` (`pub mod`; the game clock is the owner's `OwnedWorld`, and
  `time.rs:18` imports `world::{OwnedWorld, ...}`). Ext 10 (game console, seams, world-gadget
  `fish_pool/upkeep.rs` and `env_animal/mod.rs`, script `fns/scene/mod.rs`, world-group `load.rs`).
- `scene/` (exists): += `cutscene` (`pub mod`, the cutscenes a scene waits on). Ext 1.
- `movement/` (exists): += `location` (`pub mod`, `PlayerLocation` and the 5 s broadcast;
  `movement/mod.rs:23` imports it). Ext 19. This is the weakest of the three; drop it if 19
  external rewrites are too many for the gain (-> 15).
- Stays at root: `config`, `error`, `persist`, `plugin`, `proto`, `testing` (plumbing); `ids`
  (156 ext), `entity` (113), `kind` (99), `events` (67), `info` (45), `authority` (34) and `peer`
  (26): too widely imported to move. `invoke` (ext 15) is the general combat invoke router, which
  world-combat and world-ability use too, so it belongs to no folder.
- Traps:
  - `world/mod.rs:14` is `use crate::time::{self, TimeLock};`. Its `self` collides with the new
    `mod time;` (E0255), so drop the `self`; `world/mod.rs:98` keeps calling `time::sync_clocks`.
  - `scene/mod.rs:22` is `use crate::time;` and becomes `use crate::world::time;`. `plugin.rs`
    names `time::` at 42, 108, 174 and 188, `cutscene` at 22 and `location` at 33. `events.rs:5`
    imports `crate::cutscene::CutSceneOutcome`.
  - `time` is a std-like name. The `world/` siblings' `use std::time::Duration` (`room_lock.rs:4`,
    `spring.rs:3`, `players.rs:3`) is an absolute path, so it is unaffected. Still, grep each
    moved caller for `time::Duration` before rewriting a bare `time::`.

#### `open-shen-world-home` (16 -> 14)

- `arrangement/` (exists): += `edit` (edit mode and applying a checked arrangement update; it
  imports `arrangement::validate`), `frames` (what each deployed frame and custom furniture piece
  holds). Both `pub mod`. Ext 2 (`coop/home/apply.rs`, `seam/home/world.rs`). Its `//!` line
  ("The stored home arrangement of one scene...") widens to cover editing and the pieces'
  contents.
- Stays at root: `error`, `events`, `handlers`, `persist`, `proto`, `testing` (plumbing);
  `module` (realm layouts, 20 in-crate users) and `root` (home aggregate, 17), both central;
  `visitors`, `bgm`, `shop`, `fish`, `summon`, `galleries`: each is its own realm feature.
  `galleries` and `summon` as a `plays/` pair was considered and rejected: they share no code.
- Traps:
  - `root.rs:271` names `crate::frames::init_custom`, and `module.rs:19` imports
    `crate::frames::{...}`.
  - `crate::edit` is named at `visitors.rs:15,151`, `bgm.rs:12` and `edit.rs`'s own users.
  - `arrangement/mod.rs` imports neither child. No collisions.

#### `open-shen-world-group` (14 -> 11)

- `event/` (exists): += `ability` (`ServerLuaTriggerEvent` raising `EVENT_LUA_NOTIFY` group
  events). It becomes `pub(crate) mod` (private `mod` today), since `lib.rs:125` calls
  `ability::install` and `lib.rs:34` re-exports `CurPlayGroups`. Ext 0.
- `group/` (exists): += `dynamic` (dynamic and pattern groups, a group origin like
  `group/home.rs`; ext 10) and `variable` (a group's variables; ext 13). Both `pub mod`.
  Phase 2 kept `dynamic` at the root without a stated reason; this reverses that, so confirm it.
- Stays at root: `error`, `persist`, `proto`, `testing` (plumbing); `consts` (85 ext), `load`
  (47), `api` (26), `spawn` (24), `records` (19), `suite` (19): too widely imported; `region`
  (script regions, its own member kind).
- Traps: neither `event/mod.rs` nor `group/mod.rs` imports a future child. In `lib.rs`, rewrite
  the bare `dynamic::` (39, 96, 118), `variable::` (61) and `ability::` (34, 125).

#### `open-shen-world-combat` (13 -> 6)

- `invoke/`: `invoke` (mod, stays `pub mod`), `forward` (`pub(crate)`; `lib.rs:56` re-exports
  `AiSyncAlerts`, `lib.rs:144` registers it), `chair` (`pub(crate)`; `stamina.rs:800` and
  `lib.rs:143,229` call it). These are the combat invokes the server keeps state from, forwards,
  or locks (chairs). Ext 0. Phase 1's review dropped an `invoke/` holding only `invoke` and
  `forward`; with `chair` too it has three members.
- `vitals/`: declarations-only, `stamina` (ext 3: `console/exec.rs`, `seam/routes.rs`,
  `save/mod.rs`), `satiation`. Both `pub mod`.
- `skill/`: declarations-only, `energy` (burst energy and skill costs), `share_cd` (shared skill
  cooldowns). Both `pub mod`. Ext 0. Alternative: put `energy` in `vitals/` and leave `share_cd`
  alone (-> 7).
- Stays at root: `config`, `error`, `events`, `persist`, `proto`, `testing` (plumbing).
- Traps:
  - `invoke.rs:13` imports `crate::forward::is_finite` and `forward.rs:23` imports
    `crate::invoke::cache_attack_target`. Both are item imports, so no E0255.
  - `lib.rs` names `stamina::` 7 times (139, 168, 228, 230, 240, 255-258), plus `satiation::`
    (152), `invoke::` (223, 244, 248), `chair::` and `forward::`.
  - Leave `lib.rs:32`'s `open_shen_world_scene::invoke::CombatInvokeRoutes` alone.
  - Test fns `energy` (`energy.rs:493`), `stamina` (`stamina.rs:819`, `life/team.rs:782`) and
    the method `FightProps::energy` (`props/mod.rs:149`) do not collide.
  - The `include_str!` at `lib.rs:317` is in `lib.rs`, which does not move.

#### `open-shen-world-dungeon` (10 -> 9)

- `enter/` (exists): += `restart` -> `invite` (the co-op restart invite flow; `pub mod`). Ext 0.
  `enter/mod.rs:1` already says "Entering, quitting and restarting a dungeon".
- Stays at root: `config`, `error`, `events`, `handlers`, `proto`, `testing` (plumbing); `def`
  (ext 17); `tower` (2026 lines, its own play, ext 3); `combat_end` (the game's
  `seam/dungeon/mod.rs` uses it for every dungeon, so it is not tower-only).
- Traps:
  - `enter/mod.rs:726` has `pub fn restart`. Keeping the name `restart` would make
    `enter::restart` both a fn and a module, which compiles but reads badly; hence the rename.
  - `restart.rs:12` imports `crate::enter::{RestartReason, check_restart, restart}` and becomes
    `super::{...}`.
  - `handlers.rs:54,63` and `lib.rs:67` name `restart::`.

#### `open-shen-world-ability` (8 -> 4)

- `grant/` (exists): += `group` (ability groups, which `grant/mod.rs:23`, `team.rs:9`,
  `area.rs:11` and `zone.rs:13` import; it imports `grant::{Wanted, reconcile}`). `pub mod`. Ext 1
  (`seam/phlogiston.rs`).
- `modifier/` (exists): += `state` (ability states that modifiers push and pop; imported at
  `modifier/mod.rs:19,254` and `reaction_source.rs:12`). Stays `pub mod`. Ext 0.
- `instance/`: `instance` (mod), `ids` (11 lines; 26 in-crate files rewrite). Both `pub mod`.
  Ext 0.
- Stays at root: `error`, `testing` (plumbing); `sync` (the sync hooks, which read every
  folder); `values` (ext 8).
- Traps:
  - `grant/mod.rs:26` imports `crate::state::TalentParams`, which becomes
    `crate::modifier::state::TalentParams`. `TalentParams` is not modifier-specific; this is
    acceptable.
  - `instance.rs:12,226` import `crate::ids::...` (items, no E0255).
  - `lib.rs:121` names `state::StateTimerHooks`; `lib.rs:45,50,51,61` are re-exports.

### Batch C: transport, watcher, feature crates

Counts are root `.rs` files excluding `lib.rs`, as of the current working tree (Phases 0-2 applied).
"Ext" is files outside the crate's `src/` that name the moved path (from `rg -l
"open_shen_<crate>::(\{[^}]*\b)?<module>\b"` plus the multi-line form); a module only reached
through a root `pub use` has ext 0.

#### `open-shen-transport` (17 -> 9)

- `address/`: declarations-only `mod.rs`: `identity`, `subject`, `typed`. The subject grammar
  and what it is built from (who, where, which message type). All private, every item reached
  from outside through `lib.rs`'s `pub use`, so ext 0. Children `pub(crate) mod`. Heavy in-crate
  churn: about 75 `crate::identity|subject|typed` paths across `admin/`, `broker/`, `hub/`,
  `catalogue.rs`, `presence.rs`, `incoming.rs`, `multi.rs`, `settings.rs`, `ticket.rs`, `error.rs`,
  `metrics.rs`.
- `router/`: `router` (mod), `client_core` -> `client`. `ClientCore` is the client half of the
  local router (both the hub and in-process clients demux through it), so `crate::router` paths
  stay as they are and Phase 1's reason for keeping them at the root (shared by `hub/` and
  `broker/`) still holds. `client` `pub(crate) mod`. Ext 0. Repath `crate::client_core` in
  `broker/mod.rs`, `broker/in_process.rs`, `broker/nats.rs`, `hub/client.rs`.
- `broker/` += `incoming` (the receive side of `Broker`: `Subscription`, `Service`, `Request`,
  `Responder`; it already imports `crate::broker::{Backend, RawSubscription, own_header}`).
  `pub(crate) mod`. Ext 0.
- `settings/`: `settings` (mod), `region_clock` -> `clock`. `ClockOffset` follows the
  `clock/<region>` value `settings.rs` defines. `pub(crate) mod clock`. Ext 0.
- Optional, weakest: `login/` (declarations-only: `ticket`, `hotfix`), the two things dispatch
  hands a client for login (both read in `dispatch/region/cur.rs`; ticket checked in
  `gate/session/detect.rs`, hotfix in `game/login/`). Ext 0. Would make it 17 -> 7.
- Stays at root: `catalogue` (ext 75), `multi` (ext 25), `proto` (ext 105, plumbing), `config`,
  `error` (plumbing), `metrics` (backend-wide counters, alone), `presence` (node registration,
  genuinely alone), `hotfix`, `ticket` (unless `login/`).
- Traps:
  - `lib.rs` `pub use` lines for `identity::`, `subject::`, `typed::`, `incoming::`,
    `settings::`, `region_clock::` all repath.
  - `subject.rs:5` imports `crate::identity::{...}` and `identity.rs:5` imports
    `crate::subject::{SubjectError, is_word}` (`is_word` is `pub(crate)`): siblings once both
    sit in `address/`, plain path rewrites.
  - `broker/mod.rs` imports `crate::incoming::{FailStatus, Service, Subscription}` (and
    `Request` in tests), `crate::client_core::RawMessage`, `crate::router::Sid`: the first is
    its future child (path rewrite, no E0255 since only items are imported).
  - Two `router.rs` (`admin/router.rs` is `AdminRouter`) and two `clock.rs` (`admin/clock.rs`)
    after the move: rewrite `INDEX.md` and `081` per section, never by file name.
  - `metrics` is also an external crate (`metrics.rs:3` `use metrics::{counter, ...}`); it stays
    at the root, and moved files keep `use crate::metrics::{self, ...}` unchanged.
  - `typed` moved under `address/` keeps its name; `Route` there vs `router/` is easy to mix
    up in reviews.

#### `open-shen-player-watcher` (13 -> 6)

Entries live in `src/INDEX.md`.

- `input/`: `input` (mod), `stats`. The collectors produce `Interval`, `RecordRaised` and the
  rest of the `WatcherEvent`s that `feed` takes. `stats` stays `pub` (input is already
  `pub mod`). Ext 1: `src/open-shen-game/src/seam/watcher.rs:30` (`stats::{self, Activity,
  MotionStep}`).
- `state/`: `state` (mod), `counters`. `UpgradeCounters` is a field of `Watchers`
  (`state.rs:147`). `pub(crate) mod counters`. Ext 0 (state's one ext user, `state::Vars` in
  feature-shop, keeps its path).
- `client/`: `client` (mod), `stage`. Both are watchers the client reports
  (`WatcherEventNotify`, `WatcherEventStageNotify`). `pub(crate) mod stage`. Ext 0.
- `global/` += `world_watcher` -> `world`. World watchers are crate-owned rows like the global
  ones (its own doc line says so). `pub(crate) mod world`. Ext 0. Weakest of the four; drop it
  and the crate ends at 7.
- Stays at root: `api`, `event` (the public API and events, re-exported), `persist`, `proto`,
  `testing` (plumbing), `report` (ext 3, the game's `watcher-report`, genuinely alone).
- Traps:
  - `input.rs:22` imports its future child: `use crate::stats::{Activity, Record}`.
  - `state.rs:8` imports its future child: `use crate::counters::UpgradeCounters`.
  - Other `crate::stats` paths: `state.rs:9`, `persist.rs:14`, `table/stats.rs:5` and `:162`.
    Other `crate::counters` paths: `persist.rs:10`, `table/avatar/equip.rs:13`.
  - `lib.rs:42` `stats::start_interval`, `lib.rs` `stage::on_event_stage_notify` and the four
    `world_watcher::` registrations are bare paths.
  - Name collision: `table/stats.rs` is a second `stats` module. `table/mod.rs` calls bare
    `stats::...` about 10 times, and those mean `table::stats`: leave them alone when grepping.
  - `table/world/` already exists, so `global/world.rs` sits next to an unrelated `world`.
    Keeping the name `world_watcher.rs` inside `global/` avoids the confusion if the reviewer
    prefers.

#### `open-shen-feature-widget` (13 -> 11)

- `widgets/` += `hit_tree` (the quick hit tree is one widget kind, like its siblings there).
  Stays `pub`. Ext 1: `src/open-shen-game/src/seam/widget/hit_tree.rs`.
- `slot/`: `slot` (mod), `active`. `check_usable` ends in `is_active`, `slot_list` reads
  `active::shown_active`. Both stay `pub`. Ext 2 (active; slot keeps its path, ext 10).
- Stays at root: `handlers`, `persist`, `proto`, `testing` (plumbing), `config` (the
  `WidgetConfig` row, ext 8; not server config but named like plumbing), `cooldown` (ext 8),
  `use_plan` (ext 4), `kind` (ext 3), `state` (ext 4), `report` (cross-kind client report).
  Too widely imported to group without moving many outside paths.
- Traps:
  - `slot.rs:11` `use crate::active;` collides with the new `mod active;` (E0255).
  - `lib.rs:77` `active::arm` is a bare path.
  - `active.rs:14` `use crate::slot::{WidgetSlots, tag_to_client}` keeps working.
  - `kind.rs` has a fn `hit_tree` (`kind::hit_tree`): the rg for `(^|[^:\w])hit_tree::`
    skips it, a looser grep does not. `state.hit_tree_armed` is a field.
  - `lib.rs:118` `include_str!` stays put.

#### `open-shen-feature-tower` (13 -> 5)

- `progress/`: `progress` (mod), `mirror`, `team`. The run in progress: chosen teams, mirror
  avatars, level. All `pub`. Ext 1 (`mirror`: `seam/dungeon/tower.rs:6`); `progress` keeps its
  path (ext 2).
- `record/`: `record` (mod), `schedule`, `skip`. Period bookkeeping: records and summaries, the
  rollover, the current schedule, the first visit's floor skip. All `pub`. Ext 1:
  `crates/open-shen-feature-tower/tests/pack.rs:1` (`schedule`, `skip`).
- `settle/`: `settle` (mod), `reward`. A level's settle and the rewards it pays. `pub`. Ext 1:
  `tests/pack.rs:1` (`reward`).
- Stays at root: `handlers`, `persist`, `proto`, `testing`, `watchers` (plumbing).
- Alternative if `schedule` under `record` reads wrong: `schedule/` (`schedule` mod, `skip`)
  and `record` at the root, 13 -> 6.
- Traps (heads importing a future child, E0255):
  - `progress.rs:13` `use crate::mirror::{self, AvatarState}`.
  - `progress.rs:15` `use crate::{..., team}`.
  - `record.rs:14` `use crate::schedule::{self, CurrentSchedule}`.
  - `settle.rs:18` `use crate::{..., reward, watchers}`.
- Traps (other paths):
  - `schedule` is named inside `use crate::{...}` lists in `progress.rs:15`, `reward.rs:18`,
    `team.rs:14`, `skip.rs:16`, `settle.rs:17`, `handlers.rs:20`, plus `watchers.rs:13`.
  - `reward` is named in `skip.rs:16` and `settle.rs:18`; `skip` in `handlers.rs:19`.
  - `lib.rs` bare paths: `team::on_team_select`, `reward::on_floor_star_reward`.

#### `open-shen-feature-role-combat` (13 -> 6)

- `fight/`: `fight` (mod), `settle`, `target`, `wave`. One act's fight: its team and dungeon,
  waves, reaction targets, settle. Children `pub(crate) mod` (`lib.rs` re-exports from them).
  Ext 0.
- `run/`: `run` (mod), `cast`, `between`. The run: its cast and the between-acts picks.
  Children `pub(crate) mod`. Ext 0.
- Stays at root: `handlers`, `persist`, `proto`, `testing` (plumbing), `schedule` (72 lines,
  seasons, used by handlers only), `claim` (reward claims, genuinely alone).
- Traps:
  - `lib.rs` `pub use cast::CastSource`, `settle::{...}`, `target::{...}`, `wave::{...}` and
    the seven bare `between::on_*` registrations.
  - `fight.rs:9` `crate::cast::CastSource`, `fight.rs:12` `crate::target::act_targets`: the
    latter is its future child (path rewrite).
  - `run.rs:8` `crate::settle::ActOutcome`, `run.rs:9` `crate::target::TargetProgress`.
  - `handlers.rs:20` `crate::cast::{...}`.
  - `between.rs:12` imports a fn `handlers::run` while moving into module `run/`: different
    namespaces, it compiles, but name the fn when reviewing.

#### `open-shen-feature-home` (13 -> 7)

- `snapshot/`: `snapshot` (mod), `resource`, `companion`, `trust`. What the owner keeps while
  the home world holds the truth (the head's own doc: "so currency and companions work with the
  owner outside it"); all three read `HomeSnapshot`. All `pub`. Ext 1:
  `seam/home/world.rs:8` (`companion`); `snapshot` keeps its path.
- `shop/`: `shop` (mod), `wood`. The two weekly trades: the merchant's refresh and spots, the
  wood exchange. `pub`. Ext 0 (`shop` keeps its path).
- Stays at root: `persist`, `proto`, `testing`, `watchers` (plumbing), `blueprint` (2782 lines,
  alone), `unlock` (ext 5), `enter` (entry checks, alone).
- Traps:
  - `snapshot.rs:17` `use crate::{companion, resource, watchers};` collides with the new mod
    lines (E0255).
  - `resource` is also the ECS call `world.resource::<T>()`, about 40 hits of `resource::` in
    this crate. Grep `crate::resource\b` and the bare `resource::` in `lib.rs` (7 lines) only.
  - `unlock.rs:20-22` names `trust::TrustRewards` inside a multi-line `use crate::{...}`.
  - `make/mod.rs:25` `crate::trust::{...}`.
  - `persist.rs:14`, `:21`, `:22`, `:24`, `:26`.
  - `lib.rs` `pub use trust::{...}` and bare `companion::`, `trust::`, `wood::` registrations.

#### `open-shen-feature-match` (11 -> 6)

- `draft/`: `draft` (mod), `invite`. Its doc: "as a draft runs both its rounds". `pub`. Ext 1:
  `src/open-shen-game/src/multi/mp.rs:13` and `:537`.
- `match_state/`: `match_state` (mod), `events`, `join`. The state, multi's pushes into it,
  the roles once matched. `pub`. Ext 3: `multi/matching.rs:7` (events),
  `coop/apply/matchjoin.rs:4` and `seam/play/matched.rs:4` (join). `match_state` keeps its path
  (ext 12).
- Stays at root: `persist`, `proto`, `testing` (plumbing), `request` (ext 7), `punish` (ext 4,
  bans), `facts` (30 lines, seam-written facts every flow reads).
- Traps:
  - `draft.rs:17` `use crate::invite::{self, ...}` collides with the new mod line (E0255).
  - `match_state.rs:17` `use crate::{invite, join};` collides for `join` (E0255); `invite`
    becomes `crate::draft::invite`.
  - `events.rs:17` `crate::join::{self, ...}`, `request.rs:20` `crate::{MAX_WORLD_PLAYERS, join}`.
  - `lib.rs:54` bare `invite::finish`.
  - `invite.rs:8` `use crate::draft;` (child naming its parent, still valid).
  - `play/` already has its own `mp_battle`, which `match_state.rs:15` imports; unchanged.

#### `open-shen-feature-gacha` (11 -> 7)

- `wish/`: `wish` (mod), `roll`, `card`, `history`. A pull from check to record: the roll, the
  card the client sees, the history intents. `roll` and `history` are `pub` today (ext 0
  each), so `mod wish` becomes `pub mod wish`; `wish.rs` has no `pub` items
  (`on_do_gacha` is `pub(crate)`), so the public API gains only the path. `card` `pub(crate) mod`.
- Stays at root: `handlers`, `proto`, `save`, `testing` (plumbing), `banner` (the calendar
  side), `state` (per-player state), `types`.
- Boldest proposal of the batch: `roll` is read by `banner.rs:17`, `state.rs:9` and
  `handlers.rs:18` as much as by `wish`. Conservative fallback: `wish/` (`wish`, `history`)
  only, 11 -> 9.
- Traps:
  - `wish.rs:20`, `:25`, `:26` import its future children's items (path rewrites).
  - `lib.rs` `pub use history::{...}`, bare `history::on_get_authkey`.
  - `roll.rs` has a `Wish` struct, imported as `roll::Wish` in `handlers.rs:18`.

#### `open-shen-feature-craft` (11 -> 9)

- `cook/`: `cook` (mod), `compound` (the cooking pot's compound queues). `pub`. Ext 1:
  `src/open-shen-game/src/seam/exploration/fishing.rs:309`.
- Stays at root: `persist`, `proto`, `testing`, `watchers` (plumbing), `forge`, `combine`
  (peer crafts), `unlock` (spans all three crafts), `life` and `roll` (read by every craft).
  `life` + `roll` as an "output" folder is a stretch, and `yield` is a keyword.
- Traps:
  - `forge.rs:23` `crate::compound::now_secs`.
  - `lib.rs` bare `compound::` (5 lines).
  - `compound.rs:18` `crate::cook::item_params` keeps working.

#### `open-shen-feature-social` (10 -> 4)

- `friends/`: `friends` (mod), `cache` (the friend, asker and blacklist uids the head
  mirrors). `pub`. Ext 4, all in `src/open-shen-game`: `coop/home/entry.rs:178`,
  `multi/mp.rs:128`, `multi/push.rs:174` and `:400`, `seam/activity/mod.rs:277`.
- `profile/`: `profile` (mod), `showcase`. `pub`. Ext 1: `multi/social.rs:31`.
- `chat/`: `chat` (mod), `contact` (the server contact the chat commands talk through). `pub`.
  Ext 4: `preset.rs:106`, `console/frontend/chat.rs:4` and `:288`, `seam/intents.rs:485`,
  `seam/activity/mod.rs:278`.
- Stays at root: `proto`, `save`, `testing` (plumbing), `call` (ext 5, the multi intent every
  module uses).
- Traps:
  - `friends.rs:21` `use crate::cache::{self, CacheState}` collides (E0255).
  - `chat.rs:19` `use crate::contact::{self, ...}` collides (E0255).
  - `chat.rs:17` `use crate::cache;`.
  - `call.rs:9` `use crate::{cache, chat, friends, profile, showcase};` names two moved modules.
  - `contact` is also read by `cache.rs:9`, `friends.rs:23`, `profile.rs:22`.
  - `profile.rs:23` imports its future child `showcase`.
  - `contact.rs:146` `include_str!("../../../src/open-shen-dbgate/src/config.rs")` needs one
    more `../`.
  - `lib.rs` bare `cache::on_spawned`, `contact::init`, `showcase::on_*` (3).

### Batch D: core crates and binaries

Counts are root `mod` lines in `lib.rs` (folders count as one; `lib.rs` and `main.rs` excluded,
same as Phase 1's `dispatch (10 -> 8)`). "ext" = files outside the crate (own `tests/` and
`examples/` named separately) whose `open_shen_<crate>::<module>` paths change.

Cross-cutting traps for this batch:

- Tracing targets are module paths. Nothing outside `.rs` filters on any module moved here
  (checked: no `RUST_LOG`/`EnvFilter` strings name them; `open-shen-game/src/runtime/input_cost.rs`
  names `open_shen_ecs::plugin`, which stays; `open-shen-robot/src/recording/log.rs:149-152`
  parse `open_shen_gate::session::{inbound,outbound}`, which stay).
- `081_MESSAGE_CATALOGUE.md`: no path in the `ecs`, `gate`, `node`, `multi` or `script` sections
  names a file moved below. Nothing to rewrite there.
- `docs/CATALOGUE.md` `Crates:` lines that do change are listed per crate.

#### `open-shen-types` (11 -> 7)

- `ids/`: `ids.rs` (mod), `entity`, `item`. Children `pub(super) mod` (lib re-exports them:
  `pub use ids::entity::{...}`, `pub use ids::item::ItemCount`). ext 0 (every module is private,
  everything goes through root `pub use`).
- `codes/`: declarations-only: `enums`, `fight_prop`, `retcode` (the client code tables:
  `code_enum!` rows and `retcode.proto` numbers). Children `pub(super) mod`. ext 0.
- Stays at root: `macros` (`#[macro_use]`, must stay the first `mod` line so `id!`/`code_enum!`
  reach both folders), `math`, `permission`, `session`, `time` (each genuinely alone).
- Traps: none in code (no `crate::<module>::` paths inside the crate, `item.rs` uses
  `crate::ItemId`). No crate root `INDEX.md`; entries live in `src/INDEX.md`.

#### `open-shen-script` (11 -> 6)

- `call/`: `frame.rs` (mod: `CallFrame`, `CallStack`, `current_frame`), `exec` (nested
  `ExecuteGroupLua`), `gadget` (gadget and monster controller calls), `ability_lua` -> `ability`.
  Children `pub(crate) mod` (`fns/mod.rs:41,43` call `exec::install` and `gadget::install`;
  `lib.rs` re-exports `gadget::{...}` and registers `ability_lua::execute` at `lib.rs:37`).
- `bind/`: `bind.rs` (mod), `cx` (`pub(crate) mod`; 15 files import `crate::cx::ScriptCx`: every
  `fns/**` file plus `gadget.rs:20`; rewrite to `crate::bind::cx::ScriptCx`).
- `catalogue/`: `catalogue.rs` (mod, stays `pub mod`, so `tests/catalogue.rs` keeps its path),
  `unimplemented` -> `stub` (`pub(crate) mod`; `lib.rs:54` `new_script_lib` and the
  `lib.rs:95` test's `first_stub`).
- ext 0 (only `catalogue` is public, path unchanged).
- Stays at root: `error`, `testing` (plumbing), `fns/` (already a folder).
- Traps: `bind.rs:13` imports `crate::cx` (its future child, step 3); `bind/mod.rs` holds both
  `mod cx` and `fn bind`, so `crate::bind::bind` stays valid (fn and module live in different
  namespaces). `ability_lua.rs:13-14` and `exec.rs:15`, `gadget.rs:22,318` import `crate::frame`
  and `crate::gadget`, which become `super::`/`crate::call::`. `unimplemented.rs:7`
  `use crate::catalogue::{self, Fallback}` becomes `super::{...}`. `CATALOGUE.md` lines
  `script (`ability_lua.rs`)` and `script (`gadget.rs`)` change.

#### `open-shen-protobuf` (10 -> 7)

- `reflect/`: `reflect.rs` (mod), `json` (stays `pub mod`; path becomes
  `open_shen_protobuf::reflect::json`). ext 0 in code; `open-shen-robot/src/codec/json.rs:1`'s
  doc comment names `open_shen_protobuf::json` and needs rewording.
- `wire/`: `wire.rs` (mod, keeps `pub mod wire`), `decode`, `unknown` (both `pub(crate) mod`;
  lib re-exports `Reader` and the `Unknown*` types). ext 0.
- Stays at root: `encode`, `entity_id` (and `reflect` keeps its path as head): generated-code ABI
  (`protobuf-compiler/src/emit` writes `{RT}::encode` 25 times, `{RT}::entity_id` 5,
  `{RT}::reflect` 15, with `RT = "::open_shen_protobuf"`), plus 3/2/12 hand-written ext files.
  `mask` (used by `reflect` and, through the root `Mask`/`MaskStep` re-export, by the compiler;
  it is a value transform, not reflection), `message`, `error` (plumbing).
- Traps: `message.rs:3` `use crate::json`; `decode.rs:3` `use crate::wire::{self, ...}` is fine
  from a child. No `INDEX.md` in this crate; only `crates/INDEX.md` describes it.
- Doubt: `wire/` leaves `encode` at the root while `decode` moves in, because `encode` is ABI.
  If that asymmetry reads worse than 10 files, ship `reflect/` alone (10 -> 9).

#### `open-shen-ecs` (12 -> 12)

Nothing sensible groups: every root module is a foundation re-exported by `prelude` (1043 ext)
with heavy direct paths too (`world` 36, `persist` 33, `seam` 29, `ids` 12, `convert` 5); the
only plausible pair, `convert` + `motion` (protocol shape helpers), has no name except `proto`,
which is the plumbing name for an `OUT_DIR` include. Phase 2's `time/` already ran.

#### `open-shen-lua` (8 -> 4)

- `vm/`: `vm.rs` (mod), `sandbox`, `context` (both `pub(crate) mod`: lib re-exports
  `sandbox::{ConstTable, SandboxSpec, UNKNOWN_CONSTANT}` and `context::{...}`). ext 0.
- `cache/`: `cache.rs` (mod), `inline` (private `mod`, only `cache` uses it). ext 0.
- `config/` (exists, declarations-only) += `extract` (`pub(crate) mod`; `TableReader` is read by
  `config/group.rs:7`, `config/scene.rs:6` and `vm.rs:18`; lib re-exports it). ext 0.
- Stays at root: `error` (plumbing).
- Traps: `vm.rs:19` `use crate::sandbox::{self, SandboxSpec}` collides with the new
  `mod sandbox` (E0255), `vm.rs:16` imports `crate::context`, `cache.rs:16` imports
  `crate::inline` (step 3). Tests in `sandbox.rs:200`, `inline.rs:166`, `context.rs:90` use
  `crate::vm::test_vm`, which keeps its path.

#### `open-shen-kcp` (7 -> 4)

- `frame/`: declarations-only: `segment`, `handshake` (the datagram layouts: 28/32-byte segment
  headers, 20-byte handshake frames). Both `pub(crate) mod` (lib re-exports from both). ext 0.
- `server/`: `server.rs` (mod), `control` (the per-session ARQ the table owns; `pub(crate) mod`,
  lib re-exports `Control`), `clock` (6 lines, only `server` uses it). ext 0.
- Stays at root: `config`, `error` (plumbing).
- Traps: `server.rs:11` `use crate::clock;` collides with `mod clock` (E0255); `server.rs:13`
  `crate::control`, `server.rs:16` `use crate::segment::{self, ...}` and `control.rs:6` (same
  `self` import, now `crate::frame::segment`). `handshake.rs:1` and `error.rs:1` import
  `crate::server::{Conv, Token}`, which keeps its path.
- Doubt: `control` under `server/` is the bold half. Keeping it at root gives 7 -> 5.

#### `open-shen-multi` (18 -> 15)

- `store/`: declarations-only: `blobs` (dbgate blob client), `slots` (per-key cache that loads
  through it). Both `pub(crate) mod`; lib's `pub use crate::blobs::...` and `crate::slots::...`
  repath. About 10 files import `crate::blobs` (`activity`, `blueprint`, `gcg` x3, `mail`,
  `social`, `service.rs`, `slots.rs`, lib), 3 import `crate::slots`. ext 0.
- `service/`: `service.rs` (mod), `partition` (`pub(crate) mod`; only `lib.rs:88,90` call it).
  ext 0.
- `delivery/`: declarations-only: `push` (to the game a player is online on), `offline` (offline
  op append and `offline_op.add`). Both `pub(crate) mod`. ext 0.
- Stays at root: `config`, `proto` (plumbing), `metrics` (cross-cutting like config, 9 users),
  `limits` (pack caps for mail, social and match), `mp` (its own service, one file), `status`
  (node's player status follower feeding `mp` and `matching`), and the six service folders.
- Traps: `offline.rs:305` `include_str!("../../../crates/open-shen-transport/proto/offline_op.proto")`
  gains a `../`. `offline.rs:21` `use crate::push::Pusher` becomes `super::push`. `service.rs`
  imports `crate::blobs`. `CATALOGUE.md`: `multi (`lib.rs`, `service.rs`, `partition.rs`, ...,
  `offline.rs`, ...)` and `multi (`mp`, ..., `offline`, ...)` change.

#### `open-shen-node` (9 -> 4)

- `store/`: `store.rs` (mod: `NodeStore`), `online`, `homes`, `registry` (each an `impl
  NodeStore` half with its types), `epoch` (the login and home generations they hand out),
  `chooser` (least-loaded game pick, used by `online` and `registry`). `online`, `homes`,
  `registry`, `epoch` become `pub(crate) mod` (lib re-exports them, `service.rs` imports them);
  `chooser` stays a private `mod`. ext 0 (`all_in_one` and `main.rs` use root names only).
- Stays at root: `config`, `metrics`, `service` (the select loop over every `node.*` subject).
- Traps: `store.rs:9-12` import `crate::{epoch, homes, online, registry}` (step 3), tests at
  `store.rs:414-415,498` too. `crate::store::testing` (`store.rs:404`, used by `homes.rs:52`,
  `online.rs:343`, `registry.rs:363`) keeps its path. Children of `store` now see `NodeStore`'s
  private fields; no visibility change is needed, but don't narrow any either.

#### `open-shen-client` (11 -> 8)

- `scan/`: `scan.rs` (mod), `pattern`, `pe`, `sites` (signature resolving over the PE sections
  and the patch site table). Children stay `pub mod` (the example uses them). ext 0; in-crate
  `examples/scan.rs:8,10` change (`openshen::pe` -> `openshen::scan::pe`, `openshen::sites` ->
  `openshen::scan::sites`).
- Stays at root: `config` (plumbing), `proxy` (`build.rs:11` loads it by
  `#[path = "src/proxy.rs"]`, `build.rs:42` reruns on it), `keys`, `redirect`, `deadline`,
  `syscall` (each alone), `win/`.
- Traps: `scan.rs:3-4,104` import `crate::{pattern, sites}` (step 3); `pe.rs:5`, `sites.rs:161`.
  `win/hooks.rs:13-15` and `win/security.rs:15` sit behind `#[cfg(windows)]` (`lib.rs:14`): a
  Linux `cargo` run never compiles them, so the rewrite there is only checked by the
  `cargo xwin build --target x86_64-pc-windows-msvc` build.

#### `open-shen-dbgate` (7 -> 4)

- `service/`: `service.rs` (mod), `lanes`, `convert` (both private `mod`, only `service` uses
  them; `convert` reaches `crate::ops` and `crate::config`, unchanged). ext 0.
- `ops/`: `ops.rs` (mod, stays `pub mod`; `tests/ops.rs` keeps its path), `paging`
  (`pub(crate) mod`; `service.rs:36` imports `LoginPages`). ext 0.
- Stays at root: `config` (plumbing), `purge` (the hourly task `run` spawns; not an operation).
- Traps: `service.rs:33` `use crate::convert::{self, InvalidRequest}` collides with the new
  `mod convert` (E0255); `service.rs:34,1119` `crate::lanes`. `ops.rs:14` `use crate::paging;`
  collides (E0255); `ops.rs:15` `pub use crate::paging::BlockPage` becomes
  `pub use paging::BlockPage`. `paging.rs:110`
  `include_str!("../../../crates/open-shen-transport/src/wire/envelope.rs")` gains a `../`.

#### `open-shen-gate` (8 -> 7)

- `session/` (exists) += `table` (`pub(crate) mod`; lib's `pub use table::{SessionHandle,
  SessionTable}` becomes `session::table::...`). About 10 files import `crate::table`
  (`routing/*`, `udp.rs`, `session/*`). ext 0.
- Stays at root: `config`, `metrics` (plumbing), `proto_ops` (the stdin and broker proto
  commands), `udp` (the socket driver), `throttle` (28-line log gate used everywhere),
  `routing/`.
- Traps: `session/mod.rs:34,334,530` import `crate::table` (step 3); `table.rs` imports
  `crate::session`. `CATALOGUE.md`'s `gate (`session/`, `udp.rs`, `table.rs`, ...)` changes.
  Small win; skip it if the batch wants only clear moves.

#### `open-shen-admin` (6 -> 3)

- `service/`: `service.rs` (mod), `convert`, `status` (both private `mod`, only `service` uses
  them). ext 0.
- `security/`: declarations-only: `auth` (bearer tokens), `tls` (loopback plaintext rule, cert
  generation). `auth` `pub(crate) mod` (lib re-exports `TokenAuth`, `TokenCaller`), `tls`
  `pub(crate) mod` (`config.rs` imports it). ext 0.
- Stays at root: `config` (plumbing).
- Traps: `service.rs:13-14` import `crate::convert` and `crate::status::status` (step 3); the
  `status` module and `status` fn share a name, fine across namespaces but the import must
  become `use status::status`. `auth.rs` and `tls.rs` import `crate::config`, unchanged.
  `#[cfg(unix)]` lines in `tls.rs:164,253` are inside the file, not on a `mod` line.
- Doubt: `security/` is optional; `service/` alone gives 6 -> 4.

## Order, branches and commits

One agent at a time on branch `refactor/folder-modules`. Moves in different crates rewrite `use`
lines in the same caller files (`src/open-shen-game` above all), so parallel writers would break
each other's workspace check.

1. Phase 0 (with the builtin data folders) and `world-scene`.
2. `feature-activity` and `script-feature-activity`.
3. `resources` (root and subfolders).
4. `world-scene` (Phase 2), `world-gadget`, `world-combat`, `world-dungeon`, `world-home`, `world-group`,
   `world-ability` (root and `exec/actions/`), `world-play`.
5. `player-quest` (root, `exec/`, `content/`), `player-watcher`, `player-core`.
6. `feature-exploration`, `feature-gcg`, `gcg-engine`, `feature-match`, `feature-widget`,
   `feature-home`, `ecs`, `transport`, `bootstrap`, `data`, `protobuf-compiler`, the `script*`
   crates.
7. `src/` binaries, `seam/` last.

Commit when the human asks: one commit per crate, `refactor(<scope>): group root modules into
folders`, holding the moves, the path rewrites in every crate, and the `INDEX.md`, `081` and
`CATALOGUE.md` updates.

## Gate and checks

No behaviour changes, so no unit tests are added and no in-game check goes into
`docs/CATALOGUE.md`. The existing suite is the proof.

Before each commit, through `bq run`, on the whole workspace (`rust.md` forbids single-crate
runs; `-p` would also compile out the feature-gated seams):

- `cargo fmt --all --check`
- `cargo test --workspace`
- for `protobuf-compiler`, also CI's second job (the `open-shen-protobuf-compiler/runtime` and
  `open-shen-gate/runtime-schema` feature run from `.github/workflows/ci.yml`), since
  `runtime.rs` is feature-gated and imports `crate::ir` and `crate::load`
- `python3 .claude/skills/agent-index/scripts/check_index.py`

`cargo clippy --workspace --all-targets -- -D warnings` runs in the orchestrator's premerge step
for the branch, as for every other branch.

Done when every crate in Phase 1 is moved, the gate passes, and `rg` finds no old module path in
`crates/`, `src/`, any `INDEX.md`, `081` or `docs/CATALOGUE.md`.

## Checklist

- [x] Phase 0, builtin data folders, `world-scene`
- [x] `feature-activity`, `script-feature-activity`
- [x] `resources`
- [x] `world-scene` (Phase 2), `world-gadget`, `world-combat`, `world-dungeon`, `world-home`, `world-group`,
  `world-ability`, `world-play`
- [x] `player-quest`, `player-watcher`, `player-core`
- [x] `feature-exploration`, `feature-gcg`, `gcg-engine`, `feature-match`, `feature-widget`,
  `feature-home`, `ecs`, `transport`, `bootstrap`, `data`, `protobuf-compiler`, `script*`
- [x] `src/` binaries, `seam/`
- [x] Final gate, `INDEX.md` notes report for the human
- [x] Phase 3 batch A: `feature-exploration`, `script-feature-exploration`, `player-quest`,
  `feature-activity`, `gcg-engine`, `feature-gcg`
- [x] Phase 3 batch B: world crates, `script-world-gadget`
- [x] Phase 3 batch C: `transport`, `player-watcher`, `feature-*`
- [x] Phase 3 batch D: core crates and `src/` binaries
- [x] Phase 3 final gate

## Progress

- [12-08-2026] (01:20:30) Surveyed every crate with 12 or more root modules; decisions above settled
  with the human.
- [12-08-2026] (01:31:52) Two adversarial reviews applied: weak groups dropped (world-scene
  `movement/`, world-combat `statistic/` and `invoke/`, world-dungeon `settle/`, feature-activity
  `play/`, `effigy/`, `salesman/`, `treasure_seelie/`, `gcg/`), visibility, head-import and
  bare-path rules added, Phase 0 index work, per-section `081` rewrite, `CATALOGUE.md` paths,
  workspace gate.
- [12-08-2026] (02:25:37) Phase 0 (plus the builtin JSON sorted into `reactions/`, `effects/`,
  `rules/`) and `world-scene` done; checks green. Phase 2 added at the human's request.
- [12-08-2026] (10:00:19) Phases 1 and 2 done, each batch reviewed twice and fixed. Gate green:
  fmt, workspace clippy and tests, both runtime-schema runs, `check_index.py`. No `## Notes` line
  names a moved file. Nothing committed.
- [12-08-2026] (14:18:00) Phase 3 done: batches A-D written, each reviewed twice and fixed. Gate
  green: fmt, workspace clippy and tests, both runtime-schema runs, the client's Windows check,
  `check_index.py`. `src/open-shen-client` is a submodule: its `scan/` move needs its own commit
  and a pointer bump. Nothing committed.
