# Human - Client 7.3

The agent was given these instructions. Local-only names and machine paths that tracked files
may not carry are replaced by bracketed placeholders; nothing else is changed.

"Research task (read-only except one plan file): scope what moving Open Shen from client 7.2 to
client 7.3 takes. Context: the human's game auto-updated to 7.3.0 on 2026-12-13 (install
[local install path], read-only for agents: [shared drive] is never written to); the server,
client patch, protocol and resource pack all target 7.2 (`accept_versions = ["7.2"]` in the
dispatch config, pack `client_version = "7.2.0"`). Kobe chose "look into 7.3 support"; the demo
stays on 7.2 meanwhile."

"Read first: `[local repository]/AGENTS.md`, `AGENTS.local.md` (names you may use as
references but must never write into tracked files), the client patch plan
`docs/agents/077_CLIENT.md` and `src/open-shen-client` (signature scanning `src/scan/sites.rs`,
hooks), the protocol pipeline (submodule `crates/open-shen-proto`, its repo
[local protocol repository] and its README/plans; per-version proto crates like
`open-shen-proto-v65`; how 7.2's protos, cmd ids and obfuscated names were produced; memory notes
mention a reference-pipeline layout), the resource pack tool and sources
([local resources repository], `src/versions/7.2.0`, `tools/`), dispatch/version checks in the
server (`accept_versions`, region list, `ClientVersion` handling), the client keys and
`server.json`, and the [local skill] for what tooling exists for a new client build (IL2CPP dump,
metadata, [disassembler] databases under [local archive]/<version>/)."

"Answer, with evidence (paths, what you checked), for each layer: what changes between versions
and how it was produced for 7.2; whether the 7.3 inputs exist on this machine already (7.3
exe/metadata/dump, a 7.3 protocol source, 7.3 excel/binout data for the pack) or must be
obtained, and how; which parts are automatic (re-run a pipeline) vs manual (re-finding hook
signatures, re-mapping obfuscated names, new cmd ids); risks (e.g. 7.3 changing encryption keys,
login flow, anti-cheat, new mandatory packets); a step order with rough effort per step; and
whether the server can serve 7.2 and 7.3 clients at the same time (multi-version protocol support
exists? check the proto crate layout) so the demo can add 7.3 without dropping 7.2."

"Write the result as a plan file `docs/agents/<next free number>_CLIENT_7_3.md` per
`docs/agents/README.md` (formal, no em dashes, no forbidden names, no data-origin words; data you
can't name goes as "the 7.3 client data" etc.), on branch `docs/client-7-3-plan` in a worktree,
one signed commit (no Claude/Anthropic trailer), not pushed. Don't build, don't launch any game,
don't touch [shared drive]. Report a short summary: feasibility, biggest blockers, what Kobe must
provide, and the commit."

Update from the coordinator, relaying the human, during the task:

"Two updates from Kobe. (1) 7.3 is now the target: "The latest version is now 7.3. You'll need to
start working on upgrading to 7.3." Turn your scoping into an execution plan: concrete workstreams
(protocol, client patch, resource pack, server version handling, test client setup) with their
order, dependencies, which can start now in parallel, and the first task of each, so I can assign
them right after your report. (2) The game client currently belongs to [another session]: do not
launch, inject, or modify anything in the game install or any test copy. Reading files under
[local install path] for static analysis is fine (read-only, no writes); if a file there looks
mid-update, note it rather than relying on it."

---

# Agent - Client 7.3

## Scope

Move Open Shen from the 7.2 client to the 7.3 client: the client patch, the protocol, the resource
pack, the server's version handling and the local test clients. 7.3 is the target (human,
2026-12-14). Serving 7.2 beside 7.3 is a deployment choice, covered under "Serving 7.2 and 7.3 at
once"; nothing here removes 7.2 support from the code.

Not in scope: new 7.3 gameplay features. Content that 7.3 adds and the server does not implement
yet goes to `docs/CHECKLIST.md` the usual way once the pack shows it.

## Findings

Everything below was checked statically on 2026-12-14. Nothing was built and no client was
started.

### State of the 7.3 install

- The maintainer's install reads `game_version=7.3.0` in `config.ini`. `pkg_version`,
  `mhypbase.dll`, `global-metadata.dat`, `startup-metadata.dat` and `Plugins/Astrolabe.dll` are all
  dated 2026-12-13, and the executable has the same size (365,295,016 bytes) as the copy already
  placed in the local reverse-engineering archive. Nothing looked mid-update.
- The update replaced `Plugins/Astrolabe.dll` with the 7.3 original and removed
  `AstrolabeOrig.dll` from beside the executable, so the patch is no longer installed there.
- `HoYoKProtect.sys` is unchanged since 2026-09-22. `mhypbase.dll` changed on 2026-12-13.

### Client patch (`src/open-shen-client`)

A script port of `scan::resolve` (not the `scan` example, which was not built) ran every
`sites.rs` pattern over the `.text` and `il2cpp` sections of both executables. On 7.2 every site
resolves exactly as `INDEX.md` records. On 7.3:

| Site | Need | 7.3 result |
|---|---|---|
| `ServerKeyLoad` | Required | ok: prologue at `0x63eb0`, site bytes `41 8B 04 24 83 C0 9C` intact at `+0x2bf2` (`0x66aa2`) |
| `SignCheck` | Required | ok at `0x27db90` |
| `MakeInitialUrl` | Required | ok at `0xdfdb330` |
| `PtrToStringAnsi` | Required | MISSING |
| `SdkRsaEncrypt` | Required | MISSING |
| `BrowserLoadUrl` | Optional | MISSING |
| `ErrorDialog` | Optional | MISSING |
| `GoHome` | Optional | MISSING |
| `ClearOnBackHome` | Optional | MISSING |
| `Reconnect` | Optional | MISSING |

- The two native key sites hold, so the server key swap and the signature bypass need no new
  work beyond confirming them in-game.
- The 7.3 build is compiled differently: its `il2cpp` section is 24% smaller (`0xe6a8e35` against
  `0x136d4af0` bytes), `.00cfg` is gone, and the near-matches of `SdkRsaEncrypt` and
  `PtrToStringAnsi` show a different body shape (a lazy-init guard `80 3D ? ? ? ? 00 0F 84` right
  after the `SdkRsaEncrypt` prologue, and null paths ending in `call; int3`). Expect most managed
  sites to need a new candidate, and the optional sites embed field offsets (`A0 A0 00 00`,
  `90 39 02 00`) that move with class layouts.
- `Astrolabe.dll`'s exports are unchanged: the 7.3 original exports the same 47 `Astrolabe_*`
  names, and their sorted digest equals `CLIENT_EXPORTS_SHA256` in `src/proxy.rs`.
- `src/offline.rs` writes `accept_versions = ["7.2"]` into the offline edition's config.
- Each missing site gets a second `Candidate` appended (the table is oldest first), so one patch
  DLL keeps loading on both builds.

How 7.2's were found: method addresses from a metadata dump of the 7.2 client, then static
analysis of the binary for the two native sites (077, progress of 11-16-2026). No metadata dump of
7.3 exists on this machine yet, and no analysis database of the 7.3 executable either.

### Protocol (`crates/open-shen-proto`)

- One base schema with stable command ids, and one codec crate per client version (`v65`, `v66`,
  `v70`, `v72`) behind a Cargo feature each. The gate picks a session's version from the first
  packet and the dispatch ticket (`src/detect.rs`, `open-shen-gate/src/session/detect.rs`), and
  dispatch maps `ClientVersion` to a codec with `Version::from_client_version`. Adding `v73` is
  the documented "Adding a version" flow in the submodule's `README.md`.
- 7.2's input: `v72/raw/all.proto` is the maintainer-supplied obfuscated version dump (9,470
  messages, 4,012 of them with a cmd id). It came with names; `v72/raw/nameTranslation.txt` (6,174 lines) adds
  the names pinned on top, `names.toml` holds 416 Open Shen names keyed by their 7.2 obfuscated
  name with evidence, `mask.json` the masks, `extra.proto` two hand-kept packets (`GmTalkReq`,
  `GetUgcBriefInfoRsp`) with their 7.2 cmd ids, and `client_codes.toml` the post-3.4 enum codes.
  The comparer and `local-ci.ts` turn that into `autogenerated/` and `proto/`; 5,710 messages
  stay obfuscated in 7.2's output.
- No 7.3 dump exists on this machine, and none of the public reference trees has one yet (AstaPS
  is at "update to 7.2", 2026-11-06; Genshin-Reverse is at 7.1).
- Obfuscated identifiers are re-rolled every version, so every `v72` key in `names.toml`, every pin
  in `raw/nameTranslation.txt`, the cmd ids in `extra.proto` and the codes in `client_codes.toml`
  must be found again for 7.3. `protocol.toml`'s `first_packets`, `entity_id_shift`,
  `entity_index_bits` and `client_entity_mark` must be re-read from the 7.3 client; 7.2 changed
  the shift from 21 to 27, so it is not safe to copy.

### Resource pack (Open-Shen-Resources)

- 7.2's input: animegamedata2 at `a311cd77` (`CNRELWin7.2.0_R49411577_S49291486_D49419538`), synced
  by `tools/sync.sh`, with `src/names/` renaming the obfuscated keys the server reads, the 7.2
  `Server/` rows in `src/versions/7.2.0/`, the 3.4 seeds in `src/seeds/`, and the 7.1-era Lua.
- The 7.3 client data is published: animegamedata2's `main` has `ea9e3093`
  (`CNRELWin7.3.0_R49815652_S49615968_D49815652`, 2026-12-14). The local checkout is still at the
  7.2 commit; it needs a fetch.
- Obfuscated excel keys change per version (`AvatarExcelConfigData`'s two obfuscated keys differ
  between the 7.1 and 7.2 commits), so the 46 excel keys in `src/names/excel/` (26 tables) and the
  83 binout keys in `src/names/binout/7.2.0/` need their 7.3 keys. They are few, and most were
  located by value, so a value match against the 7.2 rows finds nearly all of them.
- `src/versions/7.2.0/` holds version rows (gacha schedule and pool tables, `QuestAccept.json`,
  `NewActivityCondGroupExcelConfigData.json`) that a 7.3 version folder starts from a copy of and
  then updates to 7.3's banners and quests.
- No 7.3 Lua exists. `lua_era` stays `7.1`, so 7.3 content groups are missing, as 7.2's are.

### Server version handling

- Dispatch matches `accept_versions` as `major.minor` text per region, and the region list only
  offers regions that accept the client's version (`region/list.rs`). `[[dispatch.hotfix]]` is
  per exact client version and optional, so 7.3 needs no entry to log in.
- The pack is one client version per server (`pack.toml` `client_version`).
- Production code hard-codes 7.2 in seven places, all outside tests:
  - `open-shen-player-watcher/src/client/mod.rs`: `CLIENT_VERSION = "v72"`
  - `open-shen-feature-activity/src/kind.rs`: `CLIENT_VERSION = "v72"`
  - `open-shen-feature-gacha/src/types.rs`: `client_codes("v72")`
  - `open-shen-world-play/src/multistage/hide_and_seek.rs`: `V72_PROTOCOL`
  - `open-shen-feature-gcg/src/tavern/mod.rs`: `V72_PROTOCOL`
  - `open-shen-feature-reunion/src/record.rs`: `GAME_VERSION = "7.2"`
  - `open-shen-robot/src/codec/mod.rs`: `VERSION = Version::V72`
- Each one should follow the pack's client version rather than a constant, so a 7.3 pack picks
  up 7.3's client codes without another edit.
- The client keys in `resources/keys/client/` (ids 2 to 5) and the server and SDK key pairs are
  not version-bound. A new key id in 7.3 would show as a failed `GetPlayerTokenReq` decrypt.

### Test clients

- The three test copies are symlink farms over the main install with their own copied 7.2
  executables. `Managed`, `Plugins` and `StreamingAssets` link to the install, which now holds
  7.3 data, and their `AstrolabeOrig.dll` links point at a file the update removed. A second
  local test install mixes the 7.3 executable and `global-metadata.dat` (linked) with 7.2
  `mhypbase.dll` and `startup-metadata.dat` (copied). None of them can start a client as they
  are.
- No 7.2 `global-metadata.dat` or full 7.2 install remains on this machine, so a 7.2 client can no
  longer run locally. The official launcher also updates players to 7.3, so 7.2 players will
  dwindle.

## Serving 7.2 and 7.3 at once

The protocol already supports it: one gate decodes each session with that session's codec, and
both features can be compiled in. Content is the limit. A game server runs one pack and reads one
version's client codes, and a 7.2 client handed 7.3 rows sees ids it does not know. The supported
shape is therefore two regions:

1. The current 7.2 stack keeps its region with `accept_versions = ["7.2"]` and the 7.2 pack.
2. A 7.3 stack (gate, game and the services it needs) gets its own region with
   `accept_versions = ["7.3"]` and the 7.3 pack. The region list shows each client only its own
   region.
3. Accounts can be shared. Player saves should not be: a save written on 7.3 can hold items and
   quests 7.2 lacks. Give the 7.3 stack its own database, or accept that saves only move forward.

Since no 7.2 client can run locally any more, 7.2 can no longer be tested here. Keep the demo on
7.2 only until 7.3 passes its login checks, then switch it.

## Workstreams

Five workstreams plus the inputs only the human can supply. `bq` builds everything; no
workstream launches a client until the session that owns the client releases it.

### H. Inputs from the human

- H1. The 7.3 version dump for the protocol: `all.proto` and the names that came with it, in the
  same form as 7.2's maintainer-supplied dump. Blocks P2.
- H2. A metadata dump of the running 7.3 client (type, method and field listing with RVAs). It
  needs a live 7.3 client with the dumper loaded, which only the session owning the client, or
  the human, can do; the dumper writes into the game folder. It speeds C2 and P4 up but blocks
  neither: static analysis of the executable alone can find the sites.
- H3. Decisions: whether the demo moves to 7.3 outright or runs both regions (see above), and
  whether to keep a 7.2 install backup for regression checks (none exists now).

### P. Protocol (Open-Shen-Protocol submodule)

- P1 (starts now): a re-keying script that carries names from one version's output to the next
  version's dump by structure: cmd id neighbourhood, field count, field types, nested type
  shapes and message references. Validate it on the two versions that both exist, by
  predicting `v72`'s names from `v70`'s output and scoring the result against `v72/autogenerated/`.
  It emits candidate `vNN/raw/nameTranslation.txt` pins and `names.toml` keys for review.
- P2 (after H1): add `v73`: `v73/raw/`, a `[[version]]` entry in `protocol.toml`, the crate files,
  and the feature in the root `Cargo.toml`; run `local-ci.ts v73`. Mostly automatic, about an
  hour.
- P3 (after P1 and P2): run the re-keying script over the 7.3 dump, review its pins, and add a
  `v73` key to every `names.toml` entry it confirms. Entries it cannot place get read from the
  client as in 7.2. 1 to 2 days.
- P4 (after P2): re-read for 7.3 the cmd ids of the two `extra.proto` packets, `mask.json` (a dump
  carries most masks), `client_codes.toml`, and the entity id layout (`entity_id_shift`,
  `entity_index_bits`, `client_entity_mark`, `first_packets`). 1 to 2 days.

### C. Client patch (Open-Shen-Client submodule)

- C1 (starts now): run the `scan` example through `bq` on the 7.3 executable to confirm the
  offline result above, and start an analysis database of the 7.3 executable (hours of machine
  time, so start it early).
- C2 (after C1): append a 7.3 `Candidate` for `PtrToStringAnsi` and `SdkRsaEncrypt` (Required),
  then for `BrowserLoadUrl`, `ErrorDialog`, `GoHome`, `ClearOnBackHome` and `Reconnect`. Read each
  method's arguments again, since a changed signature changes the detour type. Keep 7.2's
  candidates. Wildcard guard flags and field offsets where the site allows it. `scan` must report
  every site `ok` on both executables, and `INDEX.md` gets the 7.3 report. 1 to 2 days, less with
  H2.
- C3 (after C2): make `src/offline.rs`'s `accept_versions` follow the client the patch runs
  in, or list both, and reword the "7.2 client" doc lines that become "7.2 and 7.3".

### R. Resource pack (Open-Shen-Resources)

- R1 (starts now): fetch animegamedata2 to `ea9e3093`, create `src/versions/7.3.0/` from 7.2's
  (`sources.toml` pinned to the new commit) and `src/names/binout/7.3.0/`. Write a value-match
  script that finds each 7.2 key's 7.3 key, by table and row id, in `src/names/excel/` and
  `src/names/binout/`, and record the evidence in `src/names/SOURCES.md` as before. 1 day.
- R2 (after R1): `tools/sync.sh` for 7.3, `open-shen-pack validate --strict`, then update the
  7.3 version rows: gacha schedule and pools for 7.3's banners, and new `QuestAccept` rows. Open a
  079 entry for any 7.3 table the server needs and the 7.3 client data lacks. 1 day.
- R3 (after R2 and S1): run the server's tests and a headless start against the 7.3 pack. A
  loader failing on a renamed or removed column is a name map fix in R1, not a server change.

### S. Server version handling (open-shen)

- S1 (starts now): replace the seven 7.2 constants listed above with the pack's client version
  mapped to its codec name, through one helper beside `ResourcePack::client_version`. Test the
  mapping, not the call sites. Half a day.
- S2 (after P2): enable `v73` in the default features with `v72`, add `"7.3"` to the example
  dispatch config and the all-in-one default region, and add `v73` cases to the gate detection
  and dispatch version tests. Half a day.
- S3 (after H3): the deployment config for the chosen shape: one 7.3 region, or a second region
  with its own stack and database.

### T. Test clients (local machine)

- T1 (after the client's owner releases it): rebuild the three test copies against the 7.3
  install with copied 7.3 executables. Set `AstrolabeOrig.dll` up again from the 7.3
  `Plugins/Astrolabe.dll`, and repair the second test install the same way. Half a day.
- T2 (after C2 and T1): install the 7.3 patch build in one copy and run the client checks.

### V. Verification

- V1 (after T2, S2 and R2): untick and re-run `PLT-1` to `PLT-11` and `PLT-238` on 7.3, then the
  login, scene entry and movement checks of the catalogue. Each fix found goes back to its
  workstream. 1 to 2 days of in-game time.

## Order and dependencies

```text
now:      P1   C1   R1   S1          (no human input needed)
H1  ->    P2 -> P3, P4 -> S2
C1  ->    C2 -> C3                   (H2 makes C2 faster)
R1  ->    R2 -> R3 (with S1)
owner releases the client -> T1 -> T2 (with C2)
S2, R2, T2 -> V1
H3  ->    S3
```

The critical path is H1, then P2 to P4, then S2 and V1. H1 is the only hard blocker that no agent
can work around. Started together, the four "now" tasks keep four agents busy until H1 arrives.

## Risks

- Login flow: `SdkRsaEncrypt` moved and its body changed shape, so the SDK step must be
  re-checked in-game, not only by `scan`. A new packet the 7.3 client waits for at login shows as
  a hang on a waiting screen; trace it from the timeout message back to its condition.
- Protector: `mhypbase.dll` changed with 7.3. The patch's system call handling
  (`NtProtectVirtualMemory` stub rebuild, `PLT-11`) assumes the 7.2 protector's behaviour, and
  only an in-game run shows whether that still holds.
- Encryption: the server key site and `SignCheck` are byte-identical, which points to an unchanged
  key flow, but a new client key id or region key handling would show only at login.
- Cmd id collisions: 7.3's `GetPlayerTokenReq` cmd id may equal a 7.2 cmd id. `detect` then needs
  the ticket to decide, which dispatch already writes.
- Re-keying errors: a wrong structural match pins a wrong name silently. P3 reviews each pin and
  P1's score on `v70` to `v72` sets how far the script is trusted.
- New content with no Lua and no server rows: 7.3 quests, events and areas will be missing or
  partial until their data is found (079).

## Tasks

- [ ] H1: the 7.3 version dump (human).
- [ ] H2: a metadata dump of the 7.3 client (human, or the session that owns the client).
- [ ] H3: decide the demo shape and whether to keep a 7.2 backup (human).
- [x] P1: the re-keying script, validated `v70` to `v72`.
- [x] P2: `v73` added and generated.
- [x] P3: `names.toml` and pins re-keyed for `v73`.
- [x] P4: `extra.proto`, masks, client codes and entity layout for `v73`.
- [x] C1: `scan` on 7.3 confirmed; 7.3 analysis database started.
- [x] C2: 7.3 candidates for every site; `scan` `ok` on both builds.
- [x] C3: offline edition versions and doc wording.
- [x] R1: 7.3 version folder and re-keyed name maps.
- [ ] R2: 7.3 pack built and validated, version rows updated.
- [ ] R3: server tests and a headless start on the 7.3 pack.
- [x] S1: version constants follow the pack.
- [x] S2: `v73` enabled and accepted.
- [ ] S3: deployment config for the chosen shape.
- [x] T1: test copies rebuilt for 7.3.
- [ ] T2: patch installed in a 7.3 copy.
- [ ] V1: client and login checks re-run on 7.3.

## Progress

- [12-14-2026] (00:27:11) Plan written from a static survey: the install, both executables, the
  patch signatures, the protocol submodule, the pack sources and the server's version handling.
  Nothing built, no client started.
- [12-15-2026] (15:51:32) P3, C3 and S2 ticked with `v73` and client v0.1.3 merged. P3 leaves
  about 460 small `v72` packets without a 7.3 key, for client reads. S1 stays open: the robot
  still speaks `v72`. R2 and R3 wait on the 7.3 pack's own checks.
- [12-23-2026] (15:30:00) On `fix/client-7-3-server`. S1 ticked: the robot replays in the
  recording's own version and `swarm` takes `--version`, and the wish panel cut-off is 7.2's only.
  Left with 7.2 in them, none wrong on a 7.3 pack: warnings that name a 7.2 fallback, and
  `world-ability`'s list of damage mixins with no 3.4 hook (7.3 adds none).
  R3: the tests of the crates this branch touches pass on the 7.2 and the 7.3 pack, the real-pack
  ones included.
- [12-23-2026] (18:00:00) Map, on `fix/profile-map-friends`. The region switcher shows a nation
  only while its `MapTagDataConfigData` id is in `PlayerWorldSceneInfoListNotify`'s second list,
  which was never sent. The unlock rule (any area of the nation's city unlocked) is inferred: the
  client only reads the list. An `Unknown` label on a domain is the client's own text for an
  entrance in `to_be_explore_dungeon_entry_list` (its conditions met, not unlocked yet), so an
  account levelled by console shows every such domain; no server change.
- [12-23-2026] (18:30:00) Map requests the client sends without a name in the protocol, read from
  its map page, on `fix/profile-map-friends`: 156 the pin multi-delete (ACC-197), 26548 an
  offering's data for its map tip, answered on 6510 (FEA-141), 8236 the co-op exit onto a map
  point (MP-77), 21455 the teleports of the quest map of mirror dungeon scene 20374, onto its
  `VirtualTransPoint`s (DUN-121; its bool, always true, is not recovered). 3041 stays unanswered:
  it teleports inside a Miliastra Wonderland hall, which is not served. The names are Open Shen's.
