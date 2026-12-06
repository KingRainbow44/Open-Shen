# Human - Protocol v72

7.2: add V72 first

This is what Starlight uses. You will have to port it to a Rust-friendly format.

Ticket + first-packet fallback, mixed worlds allowed

Numbers derived from AstaPS, with credit

Regarding v7.2 messages, you might need to pull names during runtime or by static analysis. Is this
part of the plan, as necessary?

Add to base when a milestone needs it

Agent proposes, recorded as unofficial

---

# Agent - Protocol v72

## Scope

Produces `v72/` in Open-Shen-Protocol: the crate `open-shen-proto-v72` and its `proto/` files, the
7.2 client's messages under base names, with 7.2 field numbers, cmd ids and masks, plus its
manifest entry (entity id shift 27), so `open-shen-proto` builds with `--features v72` and the gate
can talk to the 7.2 client. Includes the tooling that generates it (`scripts/v72/`), golden tests,
the in-game checks with the patched client, and the record of what is still missing. A 7.2-only
message enters base only when a plan in the current milestone handles it (human; "Base gaps"
below).

Not in scope: the compiler (007_PROTOBUF_COMPILER), the repository, manifest and port
(008_PROTO_REPO), how the gate logs unknown fields (026_GATE_SESSION), and completing commands for
later milestones (each feature plan lists the commands it needs and fills them when it starts).

## Depends on

- 008_PROTO_REPO: ported `base/` and `v70/`, `protocol.toml`, the payload mapping annotations,
  the entity id marks, the dispatch messages in the base role, the stable command ids and
  `base/proto/schema.lock`, the version crate layout.
- 007_PROTOBUF_COMPILER: correlation rules (exact stripped names, `alts`, shape check), the
  bundled options, the per-version report file, `Version::remap` and `Version::load_schema`.
- 006_PROTOBUF_RUNTIME: mask direction and the masked presence rule this plan validates, the
  entity id transform.
- For the in-game checks: the patched 7.2 client (077_CLIENT, M0), 004_CRYPTO, 005_KCP,
  026_GATE_SESSION and enough of 031_GAME_LOGIN_SAVE and 041_WORLD_SCENE_ENTER to reach the world.
  The gate logs, at `trace`, the unknown field numbers of each decoded packet from 007's
  `Packet::unknown_field_numbers` (026 owns the exact line).

## Design

### Inputs

1. The maintainer-supplied 7.2 version dump, the primary input: 56 per-topic files already in
   Starlight-Protocol's version format (a `// CmdId: N` comment plus a nested
   `enum CmdId { NONE = 0; CMD_ID = N; }` on each command, real names where known, obfuscated
   names elsewhere, no masks), with `cmdids.json` (the command names), `defs.json` and
   `extra.proto`. It is correlated onto base by marker-stripped name exactly like v70 (008).
   The single-file export beside them is not an input (human): a cmd id only it holds stays
   unmapped and listed until it is recovered from the client (input 7), as `ChangeAvatarReq`'s
   4204 was. The same holds for field numbers: ids and field numbers only the single-file export
   holds are verified from the client before use (human, 11-21-2026).
2. Ported `base/proto/`: curated names and shapes. Some 7.2 commands are missing.
3. Ported `v70/proto/`: 7.0 numbers and cmd ids, and 27 masks. Numbers and cmd ids reshuffle every
   version, so only names and masks carry over.
4. AstaPS, a supplement only for base names the dump leaves obfuscated or lacks:
   `src/main/proto/` (7.2 numbers under mostly real names; unmatched fields parked at numbers
   20000 and up), `PacketOpcodes.java` (7.2 cmd ids by name, 0 meaning no 7.2 id),
   `docs/protocol-7.2-gaps.md`, and the packet classes that apply masks by hand on 7.2. Numbers
   taken from it are committed with credit in Open-Shen-Protocol's `README.md` (human: "Numbers
   derived from AstaPS, with credit").
5. Genshin-Reverse `versions/7.1.0-global/`: a 7.1 cmd id to type map. A cross-check only, never a
   source of 7.2 ids.
6. hk4e-sources: real 3.4 names, for naming obfuscated types, never for numbers.
7. The 7.2 client itself, as necessary and only after inputs 1 and 4: message, field and cmd id
   names and numbers recovered by runtime inspection of the running client or by static analysis
   of its binary (human, approved). Each recovered value goes into `overrides.json` with how it
   was obtained; the tools used are named only in untracked local instructions. A candidate
   number can be tried against the running client first through the gate's live remap or a
   runtime-loaded `.proto` file (007, 026), without a rebuild; only what the in-game check
   confirms is committed.

The obfuscated identifiers are re-rolled per client version, so nothing obfuscated from 7.0 or 7.1
matches 7.2 by name; inside 7.2 the dump and AstaPS share them, which is what lets AstaPS fill a
name the dump lacks. The dump's project and path are never named in tracked files.

### Open Shen names

When inputs 1, 4 and 7 yield only an obfuscated name for a message, field or enum that enters base,
the agent derives a descriptive name from how the client uses it, in official naming style
(`PascalCase` messages, commands ending in `Req`, `Rsp` or `Notify`, `snake_case` fields, enum
values in upper case with the enum's prefix), and records it in 008's `names.toml` as an Open Shen
name with its obfuscated 7.2 name and the evidence (human: "Agent proposes, recorded as
unofficial"). When an official name turns up later, base takes it and the old name moves to the
entry's `aliases`, so nothing keyed by the old name breaks; the tool then regenerates `v72/proto/`.

### Tool (`scripts/v72/`, bun)

```
scripts/v72/
  model.ts      Schema, Message, Field, Enum types shared by every step
  load.ts       parse a proto tree into the model (protobufjs 8.8.1 parse, keepCase)
  dump.ts       read the dump: cmd id comments, nested CmdId enums, cmdids.json
  opcodes.ts    read AstaPS's PacketOpcodes.java into name -> cmd id
  names.ts      read 008's names.toml: each Open Shen name and its obfuscated v72 name
  correlate.ts  dump messages and fields onto base, then AstaPS for what is left
  cmdids.ts     assign and cross-check cmd ids
  masks.ts      carry v70 masks over and check them against the hand-applied list
  shared.ts     check shared types keep their numbering in 7.2
  audit.ts      compare every emitted field with the 7.2 client class that reads it
  readers.ts    read readers.json: the 7.2 classes no cmd id reaches
  emit.ts       write v72/*.proto
  report.ts     print the gap summary
  overrides.json  hand-checked values, each naming its source: dump, AstaPS, or the 7.2
                  client (runtime or static), with how it was obtained: a field number, a
                  cmd id, a 7.2 mask, the dump message a base message is renamed to, or
                  `unpaired` when the dump's message of the same name is another message
  readers.json  the obfuscated export class the 7.2 client reads or writes for each ability
                  and combat invoke argument, and for each message sent outside a packet,
                  each with how it was read
  main.ts       bun scripts/v72/main.ts --dump <dir> [--astaps <dir>] [--export <file>]
                  --out v72/proto [--check]
```

`v72/proto/` is only ever the tool's output: every hand-recovered value goes into
`overrides.json` first, then the tree is regenerated whole. `--check` writes nothing; it lists
each file a fresh run would change and exits 1, so a hand edit or a dump change shows before
commit. It refuses to run without `--astaps`, since the committed tree holds AstaPS values, and a
missing `--out` folder reads as empty. Run `bun install` once from the protocol repository's root, the bun workspace over
`scripts/`.

Check protobufjs's `parse` options against its 8.8.1 documentation before writing `load.ts`; if it
rejects the dump or the AstaPS tree, fall back to a line scanner like Starlight-Protocol's
`scripts/info.ts`.

### Algorithm

1. **Load** base, v70 and the dump; the AstaPS tree and its opcodes only when `--astaps` is given.
   In the dump, each `// CmdId: N` above a message becomes its cmd id; the nested `CmdId` enum is
   dropped after checking it carries the same `N`, and a disagreement fails the run.
2. **Messages by name.** Pair each dump message with the base message of the same
   marker-stripped name, top level and nested by parent, as 008's port does for v70. A
   `names.toml` entry pairs its obfuscated v72 name with its Open Shen base name the same way.
3. **Messages through fields.** For every paired message, a base field and a dump field with the
   same normalised name (lower case, underscores removed) whose types are a base type `T` and an
   unpaired dump type `X` pair `X` with `T`. Repeat until nothing changes. A type pulled towards
   two base types is reported and left unpaired. Enums pair the same way.
4. **Fields.** In each pair, a base field takes the dump field of the same normalised name and is
   written with the base spelling, so 007's exact match succeeds. A shape mismatch (type,
   repeatedness, map) is reported and the field is left out rather than failing the build.
5. **AstaPS supplement.** For a base message or field still unpaired, an AstaPS message or field
   of the same name gives the 7.2 number, and its obfuscated 7.2 type name gives the matching dump
   type. AstaPS numbers of 20000 and up are parked fields and count as absent. Anything taken this
   way is listed in the report as AstaPS-sourced.
6. **Cmd ids.** A base command takes the dump's cmd id for its name, cross-checked against
   `cmdids.json`. A command only AstaPS names takes the AstaPS opcode when non-zero, and the dump
   message carrying that cmd id must have the same set of (field number, wire type) pairs as the
   AstaPS message; on a mismatch the cmd id is left out and reported.
7. **Masks.** Copy each v70 mask whose message and field both exist in v72. Then compare against
   the masks AstaPS applies by hand on 7.2 (list below); a disagreement fails the run, since
   AstaPS's values are known to work against the 7.2 client.
8. **Shared check.** For every shared message (`define.proto`, `packet_head.proto`), the dump's
   numbering must equal the shared numbering. A mismatch is reported; a shared number 7.2 gives
   a field of the same shape under another name is reported as a rename. Shared keeps only the
   types every version numbers identically (human): a shared type 7.2 numbers differently, or
   that carries an entity id, moves to base by a hand edit (below, "Shared types moved to
   base"), and the fix for a new mismatch is the same move. Shared enums are compared by number
   only, since the dump spells values its own way. A shared type the dump has no counterpart for
   cannot be compared and is listed as such in the report; it stays shared, since nothing shows
   its numbers differ (open question 2). A shared enum number 7.2 lacks is additive, not a
   mismatch: the enum stays shared and the report lists the number apart (open question 2).
   `RegionInfo` and `QueryCurrRegionHttpRsp` are base already (008), so the dump's copies
   correlate like any other base message and land in `v72/proto/dispatch.proto`; the region list
   bodies and the messages they reference stay shared and go through this check. Their existing
   fields keep today's numbers in v72, as in every ported version; a mismatch the dump shows is
   reported and goes into `overrides.json` only after the in-game login check. `RegionInfo`'s
   unnamed 7.2 string fields after 36 (37 to 47 in v70) enter base under the "Base gaps" rule when
   a dispatch check (025) shows the client needs one.
9. **Base gaps.** A 7.2 command or message base lacks is reported in the gap report; the tool
   never adds it. It enters base by a hand edit only when a plan in the current milestone handles
   it (human: "Add to base when a milestone needs it"): under its recovered name, or an Open Shen
   name when only an obfuscated one is recoverable, with structural field numbers 1 to n in the
   order of its 7.2 fields (base numbers are structural, as in Starlight-Protocol),
   `(open_shen.command) = N` with the next stable command id after the highest in
   `base/proto/schema.lock` for a command, and `(open_shen.entity_id) = true` on every entity id
   field. A field added to an existing base message takes the next unused number in it. Each
   base edit blesses the lock in the same commit (008). An older version that lacks the message
   encodes it as `ProtoError::NotInVersion` (007); one whose Starlight-Protocol dump has it maps
   it by hand (068's take-all forge messages in v65, v66 and v70). A 7.2 message no current plan
   handles stays out. What M1 added is under "Base additions decided for M1". Already known for M4,
   each command with a stable command id:
   - 056_PLAYER_AVATAR: `AvatarChangeWeaponSkinReq`/`Rsp`, `AvatarWeaponSkinDataNotify`,
     `AvatarChangeTraceEffectReq`/`Rsp`, `AvatarChangeTraceEffectNotify`,
     `AvatarGainTraceEffectNotify`, `AvatarExtraLevelUpgradeReq`/`Rsp`; the new `AvatarInfo`
     fields for the trace effect and the weapon skin. Names and fields from the dump. No
     `AvatarInfo` field holds an extra level state: the 7.2 client reads levels 95 to 100 from
     `PROP_LEVEL` (open question 3, settled from the client). The owned trace effect list is base's existing
     `AvatarDataNotify.owned_trails_list`, which v72 maps at 14.
   - 057_PLAYER_TEAM_PROGRESS: none. The 7.2 client has no `AddCustomTeamReq`/`Rsp`,
     `RemoveCustomTeamReq`/`Rsp` or `CustomTeamListNotify`; its custom teams are the backup team
     messages base already has (057, 11-19).
   - 068_FEATURE_CRAFT: `TakeAllForgeOutputReq` (no fields) and `TakeAllForgeOutputRsp`
     (`output_item_list`, `extra_output_item_list` and `return_item_list` of `ItemHint`,
     `retcode`, and one repeated `int32` AstaPS leaves unnamed, given an Open Shen name). The
     dump has them only obfuscated, so the AstaPS names go into `names.toml` as Open Shen names
     with the obfuscated 7.2 names and AstaPS as evidence.
   Known for M8 and later, added when that plan starts:
   - 069_FEATURE_EXPLORATION (`tribal`): the tribe info and data notify, the level-up notify,
     and the three claim requests (level, explore, parent quest). The 7.2 schema names none of
     them, only their retcodes (`TRIBAL_REPUTATION_*`, 7115 to 7119, 7201, 7202, 7210, and
     `CITY_REPUTATION_NOT_OPEN_TRIBAL`, 7203), so names, cmd ids and fields are recovered from
     the 7.2 client (069's recovery task) and enter base under Open Shen names in `names.toml`.
10. **Emit** `v72/proto/<base file>.proto` for every base file with counterparts:
   `package open_shen.proto.v72;`, imports of `open_shen/options.proto` and the shared files used,
   enums referenced by fields copied from base, messages in base order with
   `option (open_shen.cmd_id) = N;` and `[(open_shen.mask) = "..."]`.
11. **Build** `cargo build -p open-shen-proto --features v72`, then `all-versions`; fix every
    error in the tool or by a base edit, never by hand in `v72/proto/`.
12. **Report.** `report.ts` prints counts and lists: commands without a cmd id, base fields absent,
    dump types left unpaired, values taken from AstaPS, commands base lacks. The summary goes in
    this file's progress notes; the full list is regenerated, not committed.
13. **Field audit** (`audit.ts`, PRO-148). Every emitted field is compared with the 7.2 client
    class that reads it: its number must exist there with the same shape (scalar type, enum,
    message, repeated, map key), and an enum-typed field's client enum must hold every value
    number base emits. A run reaches the client classes from three seeds: each v72 command's cmd
    id in the single-file export (`--export <file>`; read by the audit alone, never by the
    generator), the reader rows below, and each base message paired with a dump message, unless
    it is a command whose v72 cmd id is not that dump message's (an override moved it to another
    class). A cmd id the export gives to several classes seeds nothing. From each seed the audit
    follows every message-typed field into the client's type at that number, so nested types are
    compared through the field that holds them; a shared message is compared at its base
    numbers. The dump seed only re-checks the pairing (pairing already required equal shapes), so
    it catches override and AstaPS numbers that differ from the dump and nothing else.
    The reader rows (`readers.json`) reach what no cmd id does: for each argument value of a
    payload carrier enum (`AbilityInvokeArgument`, `CombatTypeArgument`) the class the client's
    invoke dispatch reads for it (its parse switch case) or, for a payload the client only sends,
    the class its sender allocates beside that argument; and for a message sent outside a packet
    (`QueryCurrRegionHttpRsp`) the class its reader allocates. Each base enum value with an
    `(open_shen.payload)` seeds that payload with its row's class in the obfuscated export. A
    row no such value ties, or one naming a base type that is not a message, fails the run.
    The report counts the commands and reader rows the export seeded and the emitted messages it
    reached, and lists each emitted field that differs, each shared message no seed reaches, each
    cmd id the export shares, and each emitted message no export seed reaches with its reason: a
    command with no 7.2 cmd id, a cmd id the export lacks or gives to several classes, a payload
    argument with no 7.2 class, or what holds it (nothing emitted, or only messages that are
    themselves listed). Not compared: two same-typed fields at swapped numbers, enum value names,
    oneof membership (base plain fields the client groups in one oneof, or the reverse), and
    client numbers base never emits. The export is not an input (input 1): a mismatch it shows is
    fixed only from the client (input 7), through `overrides.json`.

The tool is re-runnable: `v72/proto/` is its output, and any hand fix goes into the tool, into
`overrides.json` or into `base/proto/`. The crate files around it (`v72/Cargo.toml`, `build.rs`,
`src/lib.rs`) are written once by hand in the shape 008 gives.

### Shared types moved to base

The human rule above, applied once to the first run's 30 shared mismatches and the 18 shared
entity ids, moves 22 top-level `define.proto` messages to the new base file
`base/proto/define_base.proto`, nested types and order kept:

- Numbered differently in 7.2 (a field absent, at another number, or its number held by a field
  of another shape): `AbilityAppliedModifier`, `AbilityAttachedModifier`,
  `AbilityMixinRecoverInfo`, `AbilityScalarValueEntry`, `Quest`, `SceneEntityAiInfo`,
  `SceneGadgetInfo`, `SceneMonsterInfo`.
- Carrying an entity id: `AbilityGadgetInfo`, `ClientGadgetInfo`, `CurVehicleInfo`,
  `EntityMoveInfo`, `PlayTeamEntityInfo`, `SceneEntityInfo`, `SceneFishInfo`, `SceneWeaponInfo`,
  `ScreenInfo`, `ServantInfo`, and their 18 entity id fields take `(open_shen.entity_id) = true`.
  Two more ids the name patterns miss are marked by hand in `define_base.proto`:
  `SceneMonsterInfo.attack_target_id` and the keys of `SceneEntityAiInfo.ai_threat_map`. Their
  client-side sources `EvtSetAttackTargetInfo.attack_target_id` and `AiThreatInfo.ai_threat_map`
  are marked through the port's hand list, which also lists the two `define_base.proto` fields
  but only checks them. hk4e-sources reads each as an entity id.
- Shared types referring to a moved one, since a shared file cannot import a base file:
  `AbilityAppliedAbility`, `AbilitySyncStateInfo`, `EntityAuthorityInfo`, `SceneAvatarInfo`.

The rest of the 30 are renames, the same number and shape under another name, which the shared
check reports as such; their types stay shared unless moved for another reason (`AvatarInfo`,
`ProfilePicture`, `ContentAuditInfo`, `UgcTowerLevelUpGadgetInfo` and the `unknown_*`
placeholders of `MirrorAvatarInfo`, `MixinRecoverDrawPlayInfo`, `RenameCooldownInfo` and
`TrifleGadget`). The base numbers are today's shared numbers, so the lock does not
change. Each version gets counterparts in its own `define_base.proto`: v65, v66 and v70 copy the
shared definitions unchanged, since Starlight-Protocol held them as one numbering for those
clients; v72 gets them from the tool. As in any base message, a moved field the dump pairs by
name takes its 7.2 number, and one 7.2 lacks or retypes is left out of v72. Inside a moved type,
a rename with evidence keeps its shared number through `overrides.json`, so the 7.2 wire does
not change for it: `CurVehicleInfo.enter_pos` 4 and `enter_rot` 6 (source AstaPS, which names
them `_vehicle_pos` and `_vehicle_rot`). Starlight's `cand_skill_depot_id_list` is the one wire
field the 7.2 client names `unlocked_skill_depot_id_list` and treats as the set of depots the
avatar has unlocked (`AvatarInfo` 36, `SceneAvatarInfo` 30, `AvatarSkillDepotChangeNotify` 4);
base takes that name in all three, every version file with it, so the three pair by name and
`AvatarInfo` stays shared.

### Base additions decided for M1

Made by hand under the "Base gaps" rule, with the lock blessed (human):

- The 63 dump commands whose message base held as a plain message (`LeaveSceneRsp`,
  `PlayerLogoutNotify`, ...) become base commands, stable command ids 1661 to 1723 in name order;
  v65, v66 and v70 have no cmd id for them.
- `PlayerEnterSceneNotify` gains `create_player_uid` 17, `template_loading_id` 18,
  `dungeon_difficulty_type` 19 and `extra_pos_scene_id` 20, all `uint32` (human: "Add all of
  them now"). Their 7.2 numbers are 957, 2008, 941 and 46, recovered from the 7.2 client with
  their masks ("Masks expected in v72"); AstaPS swaps 941 with `prev_scene_id`, which is 5.
  Field 46 has no known real name: the client unmasks it as a scene id and reads it with the
  `Vector` at 763, so it takes the guessed Open Shen name `extra_pos_scene_id`, marked
  `guessed = true` in `names.toml` (human: "Create a guessed name for the extra name."). The
  placeholders `unknown_5` to `unknown_8` (5003 to 5006) stood for exactly these four, in an
  order nothing recovers; they are removed and the numbers reserved. v70 pairs its
  `template_loading_id` 673 and `dungeon_difficulty_type` 831, masked with Starlight V70
  `mask.json`'s `_`-keyed values as the 7.0 client reads them, and `create_player_uid` 1669 with
  Starlight V70's inline mask, which the 7.0 client reads too. Starlight-Protocol also has v65's
  three (`_dungeon_difficulty_type` 1427, `_template_loading_id` 395, `create_player_uid` 497)
  and v66's `create_player_uid` 983, each with an inline mask, and the masked field 46 under
  obfuscated names (v65 `DLIPFDELMII` 1467, v66 `FCKJJGAHHLI` 1416, v70 `BGICEPHCGEO` 904).
  The port dropped or left these; since open question 1 (human) they come back masked as the
  mask tables give them: v65's three and field 46, v66's `create_player_uid` and field 46, v66's
  `template_loading_id` 344 and `dungeon_difficulty_type` 1292 (unmasked in Starlight V66, masked
  with its `mask.json`'s `_`-keyed values), and v70's 904, each field 46 as `extra_pos_scene_id`
  with the `(value - 7304) ^ 7061` mask (v70's `mask.json` keys it under v66's obfuscated name).
  No 6.5, 6.6 or 7.0 binary was read for them.
- Batch 4 (`fix/proto-v72-batch-4`), each owned by a plan and recovered from the 7.2 client:
  `WeaponAwakenReq` gains the 7.2 shape's `item_guid_list` 4 and `awaken_material_count` 5 beside
  the old fields (055); `TakeCompoundOutputReq` gains `is_claim_all` 3 (068);
  `AvatarExtraLevelUpgradeReq` and `AvatarExtraLevelUpgradeRsp` become commands 1738 and 1739
  (056); `DailyTaskFilterCityReq` becomes command 1740 (060).
- `fix/proto-v72-gcg-home-ids`, owned by 074 and recovered from the 7.2 client: the 23 GCG deck
  system, duel and growth reward messages base held as plain messages (`GCGAskDuelReq`,
  `GCGStartChallengeReq`, `GCGDSDeleteDeckReq`, ...) become commands 1741 to 1763 in name order.
- `feat/proto-v72-map-layer-and-time-lock`, owned by 059 and recovered from the 7.2 client:
  `MapLayerInfo` (layers and groups) at `SceneDataNotify` 3 and `PlayerWorldSceneInfo` 4,
  `GetGameTimeLockedQuestListReq` becomes command 1893, and `UnlockMapLayerGroupReq` (1894,
  `map_layer_group_id` 1) and `UnlockMapLayerGroupRsp` (1895, `retcode` 1) are added.
- `feat/proto-v72-gcg-pve-artistry-cook`, owned by 074 and 068, from the 7.2 dump and its
  single-file export: `GCGGameBusinessType` 16 to 18, `GCGLevelType` 12 and 13 and
  `GCGPhaseType` 13 to 15; `GCGPveInfiniteActivitySettle` at `GCGSettleNotify` 11 (7.2 188);
  `GCGPveInfiniteDetailInfo`, `GCGPvePuzzleDetailInfo` and `GCGAutoBattleCardDetailInfo` at
  `ActivityInfo` 103 to 105 (7.2 1059, 1374, 1700); `GCGMsgElementMasteryChange` at `GCGMessage`
  39 (7.2 1884); `GCGPlayerField.refresh_count` 18 (7.2 623); `PlayerCookReq`'s
  `cooking_gadget_config_id` 5 and `cooking_gadget_group_id` 6 (7.2 13 and 2).

### Entity ids

The 7.2 shift is 27 (human: "The entity ID bitshift is 27 for 7.2"), written as
`entity_id_shift = 27` and `entity_index_bits = 27` on the `v72` manifest entry. It equals the
neutral shift (006), so the v72 codecs carry entity ids unchanged; a session on a narrower version
in the same world gets them shifted by its own codec. `client_entity_mark` is 0x7E00000, an any-bit
mask over the peer field: the 7.2 client's own id allocator sets no constant mark, only its peer
and a networked bit (048's Open questions), and official requires the peer non-zero.

### Client codes

Enum codes the 7.2 client defines and the 3.4 server never had are per-version client facts, so
they live with the version: `v72/client_codes.toml`, one entry per code with its family and how
it was read. Each is recovered from the 7.2 client and marked as such, never inferred from a
neighbouring code:

```toml
[[code]]
family = "activity_type"         # or "activity_cond_type", "gacha_type"
name = "NEW_ACTIVITY_EXAMPLE"    # the client enum member name
code = 0
read = "static analysis of the client's activity type enum; in-game check of 062"
```

- `activity_type`: the 128 activity types of the 7.2 table without a 3.4 code (062), found by
  member name in the client metadata (Genshin-Reverse's 7.1 list as the starting point) and read
  by static analysis.
- `activity_cond_type`: the post-3.4 `NewActivityCondType` codes 062's `eval_item` answers
  (`REGISTER_DAYS_LESS_EQUAL`), read from the client's activity cond type enum by static
  analysis.
- `gacha_type`: the chronicled wish (063), read from the client's gacha type enum by static
  analysis.
- A type not yet recovered has no entry; its consumer treats it as unknown (062, 063).
- The base part generates `open_shen_proto::client_codes(version) -> &'static [ClientCode]` from
  every manifest version's file (007), so the game reads them without version features.

### Masks expected in v72

From v70, unchanged since 6.5 in Starlight-Protocol. The first list is applied by hand in AstaPS's
7.2 packet classes with the same values; the second is validated only in-game.

Confirmed by AstaPS:

- `PlayerEnterSceneNotify`: `scene_id`, `scene_begin_time`, `target_uid`, `enter_scene_token`,
  `world_level`, `enter_reason`, `dungeon_id`.
- `EnterSceneReadyRsp` and `EnterSceneDoneRsp`: `enter_scene_token`, `retcode`.
- `SetUpAvatarTeamReq`: `team_id`.
- `SetUpAvatarTeamRsp`: `team_id`, `cur_avatar_guid`, `retcode`.

Recovered from the 7.2 client by static analysis, as `overrides.json` entries with their mask
(server-side encode; the client's decode is the inverse):

- `PlayerEnterSceneNotify` `create_player_uid` 957 `(value - 50775) ^ 38388`,
  `template_loading_id` 2008 `(value - 3554) ^ 2221`, `dungeon_difficulty_type` 941
  `(value ^ 60001) + 6461`, `extra_pos_scene_id` 46 `(value - 7304) ^ 7061`. Each equals Starlight
  V70 `mask.json`'s value; v70 now carries the first three, and the tool fails the run when a
  carried mask and an override's disagree. `prev_scene_id` 5 and `world_type` 157 keep the
  carried v70 masks, which the client's decode matches. `UNKNOWN_MASKS` in `masks.ts` still
  leaves any of the four out of v72 should its mask go missing: a value the game sets never
  reaches a 7.2 client unmasked, since the game cannot know the session's version.

Validated only in-game:

- `EnterSceneReadyReq`, `EnterSceneDoneReq`, `SceneInitFinishReq`, `PostEnterSceneReq`:
  `enter_scene_token`.
- `SceneInitFinishRsp`, `PostEnterSceneRsp`: `enter_scene_token`, `retcode`.
- `SetUpAvatarTeamReq`: `cur_avatar_guid`.

The client-to-server entries confirm the decode direction; the server-to-client ones confirm the
presence rule from 006 (a masked zero retcode is written). If the enter-scene sequence stalls with
masks that agree with AstaPS, the presence rule is the first suspect.

### M1 command set

This set is validated in-game before M1 work counts as done; every other command is whatever the
tool produces, and each later milestone fills and validates the commands its plans list when it
starts. Exact order and contents are owned by 031_GAME_LOGIN_SAVE and 041_WORLD_SCENE_ENTER; this
list is what v72 must cover for them:

- Session: `GetPlayerTokenReq`/`Rsp`, `PlayerLoginReq`/`Rsp`, `PingReq`/`Rsp`, `UnionCmdNotify`,
  `PlayerLogoutReq`.
- Login burst: `PlayerDataNotify`, `OpenStateUpdateNotify`, `StoreWeightLimitNotify`,
  `PlayerStoreNotify`, `AvatarDataNotify`, `PlayerEnterSceneNotify`.
- Scene entry: `EnterSceneReadyReq`/`Rsp`, `EnterScenePeerNotify`, `SceneInitFinishReq`/`Rsp`,
  `EnterSceneDoneReq`/`Rsp`, `PostEnterSceneReq`/`Rsp`, `SceneEntityAppearNotify`,
  `SceneTeamUpdateNotify`.
- Movement: `CombatInvocationsNotify` with the `EntityMove` payload, `AbilityInvocationsNotify`,
  `ClientAbilityInitFinishNotify`, `EntityFightPropUpdateNotify`.
- Team: `SetUpAvatarTeamReq`/`Rsp`, `ChangeAvatarReq`/`Rsp`.

### Known gaps at the start

From AstaPS's own accounting, before this plan's tool runs; the dump is expected to close some of
them (it names `GetPlayerTokenReq.account_type` and `sub_channel_id`, for example):

- 92 commands without a 7.2 cmd id, among them co-op (`PlayerApplyEnterMpReq`,
  `PlayerApplyEnterMpResultReq`), mail (`DelMailReq`, `GetMailItemReq`), home, tower and the ice
  creature and music game activities. They block M6 (co-op), M7 (tower) and M8 features, not M1.
- 105 messages with no 7.2 counterpart and 290 fields parked in 95 messages, including
  `AttackResult` (26 fields, M3 combat), `EvtBeingHealedNotify` heal amounts and seven
  `GadgetInteractReq` fields (M2).
- The gate ticket, base `GetPlayerTokenReq.ticket` (v70 986), is 7.2 field 965, a string the dump
  labels `ticket`; the client recovery agrees by elimination over the request's strings (human:
  "gate ticket is field 965; verified at the first in-game login"). An unticked in-game check
  confirms it from the first `GetPlayerTokenReq` in the gate trace. With only v72 enabled
  detection has one candidate; with `all-versions` v70's `GetPlayerTokenReq` is 25580 and v72's
  is 24604, so there is no ambiguity.
- `GetPlayerTokenReq.account_type` is 15, recovered from the client: the dump's `account_type`
  label on 793 is wrong, and 793 is `lang` (AstaPS). `account_ext` and `psn_region` are the
  strings 1 and 5 in an order nothing recovers, so both stay out. Several `GetPlayerTokenRsp`
  fields (`gm_uid`, `reg_platform`, `account_type`, `is_proficient_player`,
  `is_login_white_list`, `is_watchdog_uid`) are unmapped. Login may work without them; the
  in-game check says.

A gap the dump and AstaPS cannot fill is recovered from the 7.2 client (input 7) when a feature
needs it; until then the feature that needs it is blocked on it. A value is fixed by hand only
through `scripts/v72/overrides.json` (message, field, number or cmd id, which input it came from
and, for the client, how it was obtained), never in `v72/proto/`.

### Base gap lists (M1 and M4)

Every message the M1 plans for login, scene entry, movement and team handle, and every message
and field listed for M4 under "Base gaps", checked against the protocol on main (Open-Shen-Protocol
`effe852`: `base/proto`, the generated `v72/proto`, `names.toml`, `scripts/v72/overrides.json`).
Pairs in parentheses are (base command id, 7.2 cmd id). A field is in one of three states:
entered base (a 7.2-only message or field added by hand under the "Base gaps" rule), mapped in
v72 (a base field the generated v72 message carries under its 7.2 number), or missing, with what
recovering it needs. `unknown_*` fields are base placeholders the server does not read or write;
they are counted, not listed. Whether the server reads or writes a missing field was checked in
the code on main.

#### M1

The M1 set is this plan's "M1 command set", plus the rest of the Packets sections of 031 (login),
041 (scene entry and its burst), 040 (appear, disappear and moves) and 057's M1 slice (active
team), and the login burst ranks 100 to 500 of 031's table (rank 600 is M4).

Fully mapped, every base field carrying its 7.2 number:

- Session and login (031, 026, 027): `PingReq` (1053, 26605), `PingRsp` (1054, 25763),
  `UnionCmdNotify` (1553, 24007), `PlayerLogoutReq` (1116, 22252), `PlayerForceExitReq`
  (1097, 22134, empty), `PlayerForceExitRsp` (1098, 6417), `SetPlayerBornDataReq` (1374, 8541),
  `SetPlayerBornDataRsp` (1375, 414), `DoSetPlayerBornDataNotify` (338, 5008, empty),
  `PlayerSetLanguageReq` (1142, 9823), `PlayerSetLanguageRsp` (1143, 5892),
  `JoinPlayerFailNotify` (1692, 5129; entered base with the 63 M1 commands).
- Login burst (054, 055, 056): `PlayerDataNotify` (1089, 7193), `PlayerNicknameAuditDataNotify`
  (1122, 7718), `PlayerLevelRewardUpdateNotify` (1113, 26146), `OpenStateUpdateNotify` (1036,
  5804), `PlayerSignatureAuditDataNotify` (1147, 24086), `PlayerStoreNotify` (1151, 20892),
  `AvatarDataNotify` (89, 20143), `StoreWeightLimitNotify` (1426, 22609; two `unknown_*`, the
  uint32s 4 and 7 the 7.2 handler never reads).
- Scene entry (041): `EnterSceneReadyReq` (431, 5046), `EnterSceneReadyRsp` (432, 9948),
  `EnterScenePeerNotify` (430, 28392), `SceneInitFinishReq` (1288, 4905), `SceneInitFinishRsp`
  (1289, 21392), `EnterSceneDoneReq` (428, 1017), `EnterSceneDoneRsp` (429, 298),
  `PostEnterSceneReq` (1154, 1696), `PostEnterSceneRsp` (1155, 26760), `GuestPostEnterSceneNotify`
  (796, 3660), `SceneTeamUpdateNotify` (1314, 1144), `PlayerEnterSceneInfoNotify` (1093, 21761),
  `SyncTeamEntityNotify` (1435, 28486), `SyncScenePlayTeamEntityNotify` (1434, 25445),
  `ScenePlayerInfoNotify` (1309, 29039), `HostPlayerNotify` (904, 3672),
  `WorldPlayerLocationNotify` (1654, 486), `ScenePlayerLocationNotify` (1310, 20584),
  `AvatarFollowRouteNotify` (111, 7558), `ServerTimeNotify` (1347, 8392), `WorldDataNotify`
  (1648, 7828), `LevelTagDataNotify` (952, 25174), `SceneForceUnlockNotify` (1285, 20389),
  `SceneTimeNotify` (1315, 2094), `PlayerGameTimeNotify` (1102, 2518), `SceneAreaWeatherNotify`
  (1266, 25995), `DelTeamEntityNotify` (327, 22143), and with placeholders only
  `WorldPlayerInfoNotify` (1653, 20401; one `unknown_*`), `PlayerWorldSceneInfoListNotify` (1153,
  29592; one) and `SceneDataNotify` (1272, 3377; two). `PlayerEnterSceneNotify` (1094, 27748)
  maps its 20 named fields; `create_player_uid`, `template_loading_id`, `dungeon_difficulty_type`
  and `extra_pos_scene_id` (17 to 20) entered base for M1 and carry 957, 2008, 941 and 46 with
  their masks; six `unknown_*`.
- Entities and movement (039, 040): `SceneEntityAppearNotify` (1276, 4469),
  `SceneEntityDisappearNotify` (1277, 1530), `ScenePlayerBackgroundAvatarRefreshNotify` (1308,
  9170), `SceneEntityMoveNotify` (1280, 1647; one `unknown_*`), `EntityMoveRoomNotify` (447,
  8527), `CombatInvocationsNotify` (283, 5791), `AbilityInvocationsNotify` (4, 4433),
  `ClientAbilityInitFinishNotify` (262, 20121), `EntityFightPropUpdateNotify` (443, 23211).
- Team (057, 032): `SetUpAvatarTeamReq` (1385, 28691), `SetUpAvatarTeamRsp` (1386, 4254),
  `ChangeAvatarReq` (199, 4204), `ChangeAvatarRsp` (200, 23219).

With missing fields:

| Message | Mapped | Missing |
|---|---|---|
| `GetPlayerTokenReq` (743, 24604) | 19 of 21 | `account_ext`, `psn_region`: not read; strings 1 and 5 in an unrecovered order |
| `GetPlayerTokenRsp` (744, 27808) | 30 of 41 | `is_login_white_list`, `is_watchdog_uid`: not written; three large bools not told apart. Nine `unknown_*` |
| `PlayerLoginReq` (1114, 23172) | 31 of 43 | Not read: `environment_error_code`, `checksum`, `ua_pc`, `extra_bin_data`, `security_library_version`, `security_library_md5`, `tracking_io_info`, `adjust_tracking_info`. Overwritten by the gate before the game reads the request (027): `country_code`, `client_port`, `target_home_param`, and `client_token`, which the gate fills with the session's KCP token; 7.2 logins carry none of its five candidates |
| `PlayerLoginRsp` (1115, 20835) | 32 of 44 | `is_new_player`: **written by the game and dropped on the 7.2 wire**; the client's unnamed bools 2 and 15 are not told apart (PRO-17, client recovery). Not written: `is_login_rsp_split`, `is_use_ability_hash`, `is_enable_client_hash_debug`. Eight `unknown_*` |
| `PlayerEyePointStateNotify` (1095, 28986) | 9 of 12 | `region_config_id`, `region_entity_id`, `region_group_id`: **written by 040 and dropped on the 7.2 wire**; the client keys its eye points by 15 and leaves 13 and 14 unread (PRO-34, client recovery) |

The non-shared types these messages carry (47, `SceneEntityInfo` and the moved `define_base`
family among them) map every field the server writes. Their absent base fields are ones 7.2 does
not have: `SceneGadgetInfo.trifle_item` (048), `SceneMonsterInfo.kill_num` (049) and
`monster_route` (7.2 carries it in `SceneEntityAiInfo` at 9), and `AbilityScalarValueEntry`'s
`value_type` and non-float values (7.2 carries only the float at 3). The shared types they carry
(94, `AvatarInfo` among them) keep the shared numbering the shared check confirmed; the types it
could not compare are open question 2. `SceneEntityInfo.interpolate_move_info` entered base (24,
7.2 25).

Result: no message an M1 plan handles is missing from base, and none of the dump commands base
lacks was in an M1 plan when the gap report last named them (11-16), so the M1 "Base gaps" task is
complete. Two
fields the server writes still miss their 7.2 numbers, `PlayerLoginRsp.is_new_player` and
`PlayerEyePointStateNotify`'s three region fields; both wait on client recovery, and the M1 gap
task stays open on them alone.

#### M4

- 056_PLAYER_AVATAR, all entered base and mapped:
  `AvatarChangeWeaponSkinReq` (1725, 25745: `avatar_guid_list` 9, `weapon_skin_id` 12),
  `AvatarChangeWeaponSkinRsp` (1726, 9892: `retcode` 10, `avatar_guid_list` 1, `weapon_skin_id`
  4), `AvatarWeaponSkinDataNotify` (1727, 26932: `weapon_skin_info_list` 2,
  `record_weapon_skin_id_list` 14; `WeaponSkinInfo` `weapon_skin_id` 10,
  `equipped_avatar_guid_list` 3, `expire_time` 2), `AvatarChangeTraceEffectReq` (1728, 23711:
  `avatar_guid` 4, `trace_effect_id` 6), `AvatarChangeTraceEffectRsp` (1729, 25284: `retcode` 15,
  `avatar_guid` 10, `trace_effect_id` 14), `AvatarChangeTraceEffectNotify` (1730, 1453:
  `entity_info` 9), `AvatarGainTraceEffectNotify` (1731, 29672: `trace_effect_id` 9),
  `AvatarExtraLevelUpgradeReq` (1738, 3595: `avatar_guid` 12, `from_level` 7; an Open Shen name
  in `names.toml`, since the dump lacks the class) and `AvatarExtraLevelUpgradeRsp` (1739, 5936:
  `retcode` 2, `avatar_guid` 1, `old_level` 8, `cur_level` 13). The avatar fields: the shared
  `AvatarInfo` holds `trace_effect_id` 31 and `weapon_skin_id` 32 at the shared numbers, the
  moved `SceneAvatarInfo` holds them at 23 and 24 in base and v72, and `AvatarDataNotify`'s owned
  trace effects are `owned_trails_list` (base 10, 7.2 14). No extra level field exists (open
  question 3).
- 057_PLAYER_TEAM_PROGRESS: the 7.2 client has no `AddCustomTeamReq`, `RemoveCustomTeamReq`,
  their responses or `CustomTeamListNotify` (057's 11-19 progress); its custom teams are the
  backup team messages, all mapped: `AddBackupAvatarTeamReq` (37, 29601, empty),
  `AddBackupAvatarTeamRsp` (38, 25919: `retcode` 7), `DelBackupAvatarTeamReq` (322, 2864:
  `backup_avatar_team_id` 5), `DelBackupAvatarTeamRsp` (323, 25323: `backup_avatar_team_id` 2,
  `retcode` 14) and `AvatarTeamAllDataNotify` (129, 1108: all four). Nothing enters base.
- 068_FEATURE_CRAFT, entered base and mapped: `TakeAllForgeOutputReq` (1732, 20915, no fields;
  an Open Shen name in `names.toml`) and `TakeAllForgeOutputRsp` (1733, 5436: `retcode_list` 3,
  `return_item_list` 8, `extra_output_item_list` 13, `output_item_list` 14, `retcode` 12; the
  four lists in `names.toml`), with the v65, v66 and v70 mappings (20654 and 24431, 5734 and
  2198, 25566 and 21083). The batch 4 field `TakeCompoundOutputReq.is_claim_all` is base 3, 7.2
  10.

Result: every M4 message and field listed under "Base gaps" is in base and mapped, or does not
exist in 7.2; the M4 task is complete.

## Persistence

None.

## Events and intents

None.

## Packets

No handlers. The M1 set and the masks above are what this plan makes decodable. The client
watermark is a v72 command AstaPS maps explicitly (`_PlayerNormalLuaShellNotify`, cmd id 21002,
payload field 15); it is carried over like any other.

## Data

None. animegamedata2 matches the 7.2 client's data revisions but holds no protocol.

## Tests

Tool tests (bun, in `scripts/v72/`):

- `dump_cmd_id_comment_and_nested_enum_must_agree`
- `messages_pair_by_marker_stripped_name`
- `an_obfuscated_type_is_inferred_through_a_named_parent_field`
- `a_type_inferred_towards_two_base_types_is_left_unpaired`
- `fields_pair_by_name_ignoring_case_and_underscores`
- `astaps_fills_only_names_the_dump_lacks`
- `parked_field_numbers_are_left_out`
- `a_command_base_lacks_is_reported_and_not_added`
- `an_open_shen_name_pairs_its_obfuscated_dump_type`
- `an_open_shen_name_without_evidence_fails_the_run`
- `cmd_id_with_a_fingerprint_mismatch_is_dropped_and_reported`
- `mask_disagreeing_with_the_hand_checked_list_fails_the_run`
- `emitted_files_use_the_base_spelling_of_field_names`
- `an_override_without_its_source_fails_the_run`
- `a_commented_out_opcode_is_not_read`
- `astaps_numbers_of_a_stale_message_are_not_used` (AstaPS's gaps document lists the messages
  still on 7.1 numbers)
- `an_astaps_opcode_on_a_differently_named_dump_command_is_not_taken`
- `every_alt_of_a_base_field_matches`
- `a_shared_field_7_2_numbers_differently_is_reported`
- `a_shared_number_7_2_holds_under_another_name_with_the_same_shape_is_reported_as_a_rename`
- `a_shared_enum_number_7_2_lacks_is_reported`
- `a_shared_type_without_a_7_2_counterpart_is_reported_as_not_compared`
- `a_dump_command_paired_with_a_non_command_base_message_is_reported`
- `an_override_fills_a_message_the_dump_lacks`
- `the_generator_writes_only_to_a_folder_of_its_own`
- `an_override_mask_fills_or_matches_the_carried_one`
- `an_override_pairs_a_base_command_with_a_renamed_dump_command`
- `an_unpaired_override_keeps_the_same_named_dump_message_off`
- `a_generated_tree_differing_from_the_committed_one_is_listed`
- `check_compares_against_the_committed_tree_only_with_astaps`
- `an_emitted_field_the_client_class_lacks_or_types_differently_is_reported`
- `a_command_is_compared_with_the_export_class_of_its_cmd_id_and_its_nested_types`
- `a_dump_pair_on_another_cmd_id_is_not_compared`
- `a_cmd_id_the_export_gives_to_several_classes_is_listed_and_seeds_nothing`
- `an_emitted_message_no_client_class_reaches_is_listed`
- `a_shared_message_is_compared_at_its_base_numbers`
- `each_reader_kind_the_client_disagrees_on_is_reported`
- `an_enum_value_the_client_enum_lacks_is_reported`
- `a_nested_type_two_fields_hold_is_compared_with_both_client_classes`
- `a_message_reached_only_through_its_own_dump_pair_is_listed_apart`

Golden tests in Open-Shen-Protocol `v72/tests/golden.rs`, against the version crate directly, with
bytes built by hand from the v72 schema once it exists (no real traffic: it holds account
tokens):

- `v72_ping_req_decodes_hand_built_bytes`
- `v72_get_player_token_req_decodes_hand_built_bytes`
- `v72_enter_scene_done_rsp_writes_the_masked_token_and_retcode`
- `v72_set_up_avatar_team_req_unmasks_the_team_id`
- `v72_entity_move_payload_decodes_as_entity_move`
- `v72_scene_entity_info_entity_id_is_carried_unshifted`
- `v72_scene_entity_ai_info_reads_is_ai_open_at_11`
- `v72_entity_fight_prop_update_notify_entity_id_is_carried_unshifted` (a marked field, so it
  fails on any shift but 27)
- `v72_query_curr_region_http_rsp_uses_the_7_2_numbering` (existing `RegionInfo` fields at
  today's numbers)
- `v72_avatar_skill_depot_change_notify_carries_the_unlocked_depots_at_4`
- `v72_get_player_token_req_reads_lang_at_793_and_account_type_at_15`
- `v72_client_set_game_time_req_is_the_7_2_skip_player_game_time_pair`
- `v72_change_avatar_req_takes_the_client_numbering`
- `v72_monster_alert_change_notify_takes_the_client_numbering`
- `v72_store_weight_limit_notify_carries_every_count_limit`
- `v72_player_enter_scene_notify_carries_the_first_login_flag_at_12_and_skip_ui_at_1345`
- `v72_player_enter_scene_notify_masks_the_prev_scene_id_at_5`, and one each for
  `dungeon_difficulty_type` 941, `create_player_uid` 957, `template_loading_id` 2008 and
  `extra_pos_scene_id` 46, each against the wire value the client's decode inverts
- `v72_get_player_friend_list_req_is_the_empty_class_at_1684`
- `v72_friend_and_blacklist_requests_carry_the_target_uid`
- `v72_social_list_requests_are_the_empty_classes`
- `v72_update_player_show_avatar_list_req_reads_the_list_at_4_and_the_flag_at_15`
- `v72_player_report_req_reads_the_client_numbering`
- `v72_get_shop_req_reads_the_shop_type_at_12`
- `v72_get_shopmall_data_req_is_27698`
- `v72_tower_requests_read_the_client_numbering`
- `v72_set_player_head_image_req_reads_the_profile_picture_at_3`
- `v72_set_open_state_req_reads_the_key_at_11_and_the_value_at_14`
- `v72_map_module_requests_read_the_client_numbering`
- `v72_scene_entry_pathfinding_requests_read_the_scene`
- `v72_client_ai_state_notify_reads_the_entity_at_2_and_the_tactic_at_1`
- `v72_investigation_and_reputation_map_requests_read_the_client_numbering`
- `v72_get_all_unlock_name_card_req_is_the_empty_class_at_812`
- `v72_profile_picture_data_messages_read_the_client_numbering`
- `v72_get_friend_show_avatar_info_req_reads_the_uid_at_8`
- `v72_obstacle_modify_notify_reads_the_removed_ids_at_15`
- `v72_obstacle_info_reads_the_shape_at_4`
- `v72_tower_cur_level_record_reads_the_floor_at_8_and_the_level_at_3`
- `v72_tower_level_end_notify_reads_the_continue_state_at_10_and_the_next_floor_at_5`
- `v72_tower_level_star_cond_data_reads_the_value_at_14_and_the_index_at_5`
- `v72_tower_record_handbook_req_is_the_empty_class_at_25739`
- `v72_tower_brief_data_notify_reads_the_client_numbering`

`v70/tests/golden.rs` pins v70's masked `template_loading_id` and `dungeon_difficulty_type`.

In-game checks live in `docs/CATALOGUE.md` (15, the PRO features) under the feature each proves:
PRO-15 (a fresh login with the unknown field report), PRO-16 (`GetPlayerTokenReq`), PRO-19
(`PingReq`), PRO-20 (the bag's limits in the login burst), PRO-23 (`CombatInvocationsNotify`),
PRO-24 (the enter-scene sequence), PRO-25 (`PlayerEnterSceneNotify`), PRO-35
(`SceneEntityAppearNotify`), PRO-36 (`is_ai_open`), PRO-37 (`MonsterAlertChangeNotify`), PRO-52
(party setup and `ChangeAvatarReq`) and PRO-56 (`owned_trails_list`).

## References

- The maintainer-supplied 7.2 version dump (primary input; not named further).
- The 6.7 client (binary and its name translation), the named side every static 7.2 recovery
  matches a class's senders and callers against (input 7).
- AstaPS: `docs/protocol-generation-7.2.md` (how its 7.2 tree was built),
  `docs/protocol-7.2-gaps.md`.
- AstaPS: `src/main/proto/` (7.2 tree),
  `src/main/java/emu/grasscutter/net/packet/PacketOpcodes.java`.
- AstaPS: `tools/protocol/remap/remap_71_to_72.py`, `recover_lost_72.py`, `export_proto_72.py`.
- AstaPS: `src/main/java/emu/grasscutter/server/packet/send/PacketEnterSceneReadyRsp.java`,
  `PacketEnterSceneDoneRsp.java`, `PacketPlayerEnterSceneNotify.java`,
  `PacketSetUpAvatarTeamRsp.java`, and `.../packet/recv/HandlerSetUpAvatarTeamReq.java` (masks).
- Starlight-Protocol: `Starlight.Protocol.V70/mask.json`, `Starlight.Protocol.V70/cmd_scene.proto`,
  `Starlight.Protocol.V70/cmd_player.proto` (`gate_ticket = 986`, `GetPlayerTokenReq` cmd id 25580).
- Starlight-Protocol: `scripts/info.ts` (fallback proto line scanner).
- Genshin-Reverse: `versions/7.1.0-global/windows-x64/registry/registry.csv`,
  `versions/7.1.0-global/windows-x64/proto/message-shapes.json`.
- hk4e-sources: `gateserver/src/service/login_handler.cpp` (login packet order),
  `gameserver/src/handler/player_handler.cpp`.

## Tasks

- [x] Write `scripts/v72/model.ts`, `load.ts`, `dump.ts` and `opcodes.ts`; load all inputs and
  print counts.
- [x] Write the correlation tests, then `correlate.ts` (dump first, AstaPS supplement second).
- [x] Write the cmd id and mask tests, then `cmdids.ts` and `masks.ts`.
- [x] Write `shared.ts`; resolve any shared numbering change by a base edit.
- [x] Write `v72/Cargo.toml`, `build.rs` and `src/lib.rs` in 008's shape; add `v72` to
  `protocol.toml` with `entity_id_shift = 27`, `entity_index_bits = 27` and
  `client_entity_mark = 0`.
- [x] Write `emit.ts` and `report.ts`; generate `v72/proto/`; build with `--features v72` and
  `all-versions` until clean.
- [x] Set `default = ["v72"]` (008_PROTO_REPO).
- [x] Write the golden tests in `v72/tests/golden.rs`.
- [x] Credit AstaPS for the numbers taken from it in Open-Shen-Protocol's `README.md`.
- [x] Apply the first static client recovery: the `PlayerEnterSceneNotify` numbers and masks,
  `GetPlayerTokenReq.account_type`, the `unlocked_skill_depot_id_list` rename, the
  `ClientSetGameTime` pair and `ChangeAvatarReq`'s cmd id and certain fields; mask v70's two
  fields; replace the enter scene placeholders and regenerate.
- [ ] For each gap an M1 command still has after the tool runs, recover it from the 7.2 client
  (input 7), try it live through a remap where the gate allows, commit it into `overrides.json`
  with its source, and regenerate. Blocked (client recovery, PRO-13): the last one,
  `GetPlayerTokenRsp`'s `is_login_white_list` and `is_watchdog_uid` (PLT-92), is mapped by agent
  guesses (Progress, 11-30-2026), neither recovered nor tried live.
  - [x] Left by "Base gap lists": `PlayerEyePointStateNotify`'s `region_config_id` and
    `region_group_id`, mapped at 14 and 13 as 7.2 sends them (079 "Eye point region ids", Progress
    12-02-2026). `PlayerLoginRsp.is_new_player` (15) and
    `region_entity_id` (15) are mapped.
- [x] Add the base additions decided for M1 (63 stable command ids, three
  `PlayerEnterSceneNotify` fields), bless the lock and regenerate.
- [x] For each 7.2-only message an M1 plan handles, add it to base by hand ("Base gaps"), with an
  Open Shen name in 008's `names.toml` where only an obfuscated name is recoverable, a stable
  command id, its entity id marks and a blessed lock, and regenerate.
- [x] At M4, add the messages and fields listed under "Base gaps" (056, 057, 068), with the
  `names.toml` entries for the forge messages, and regenerate.
- [x] Recover the 128 activity type codes and the post-3.4 activity cond type codes
  (`REGISTER_DAYS_LESS_EQUAL`) of 062, and the chronicled wish gacha type code (063), from the 7.2
  client; write each into `v72/client_codes.toml` with how it was read.
- [x] Recover the 7.2 `BeginCameraSceneLookNotify` fields the dump leaves out (`look_pos`,
  `follow_pos`, `is_force`, `is_recover_keep_current`, `is_allow_input`, `is_set_follow_pos`,
  `is_force_walk`, `is_change_play_mode`, `screen_x`, `screen_y`, `is_set_screen_xy`,
  `custom_radius`, `is_abs_follow_pos`, `disable_protect`, `blend_type`, `blend_duration`) and
  `BeginCameraSceneLookWithTemplateNotify`'s `look_pos` and `follow_pos`; until then a 053 look
  by position reaches the 7.2 client with no target.
- [x] Write `audit.ts` (algorithm step 13, PRO-148) and its tests; run it with `--export` and
  fix each mismatch it shows from the client, listing the rest under Progress.
- [x] Check against the 7.2 client the numbers only the single-file export gives (input 1):
  `GCGSettleNotify` 188 with `level_id` 7, `score` 13 and `is_new_record` 12, and
  `GCGPlayerField` 623 (12-01-2026 entries). feature-gcg sends 188 (074). 188's numbers and types
  are checked; which uint32 is the score is the export's naming.
- [x] Check that the 7.2 client's duel load copies `GCGPlayerField` 623 into the side's property
  the refresh count step sets (12-01-2026 entry). It does: the duel load (0x14F5BFFD0) copies 623
  into the side's property at 92 through its setter (0x14D2370B0), the one the refresh count
  step (0x14C4EDC60) and the discover refresh step (0x14864F490) write; 62 and 1164 go to other
  properties. Progress 12-03-2026.
- [x] Recover from the 7.2 client `GCGSettleNotify`'s Automatic Artistry detail
  (`auto_battle_card_activity_settle`): the client reads it at 1843, a class of two uint32 fields
  at 1 and 3 (12-01-2026 entry), but what the two hold cannot be obtained statically (7.2
  behaviour): the notify keeps the detail through its setter (0x1510217B0) and its getter
  (0x151021F60) has no native caller, so only the client's scripts read it. Base has no message
  for it, and the settle carries none (076 "Automatic Artistry (7.2)"). Progress 12-03-2026.
- [ ] Run the in-game checks (PRO-15 in `docs/CATALOGUE.md`, where their state lives); tick only
  what the screenshots show; record the unknown field report and every blocked gap in this file's
  progress notes.

## Open questions

1. The port's other masked `PlayerEnterSceneNotify` drops: v65's `_dungeon_difficulty_type`
   1427, `_template_loading_id` 395 and `create_player_uid` 497, v66's `create_player_uid` 983,
   and field 46's counterpart in each (v65 `DLIPFDELMII` 1467, v66 `FCKJJGAHHLI` 1416, v70
   `BGICEPHCGEO` 904), plus v66's unmasked `template_loading_id` 344 and
   `dungeon_difficulty_type` 1292. Bring them back masked as `mask.json` gives them? Only v70's
   673, 831 and 1669 were settled; no 6.5 or 6.6 binary was read, and v70's 904 was not read.
   Until then those versions lack the fields or write them as today. Answered (human,
   11-28-2026): "Yes, as the mask tables give them (recommended)", no note. Built as above
   ("Base additions decided for M1"); PRO-26. v70's 904 mask rests on the 6.6 table alone:
   Starlight-Protocol's V70 `mask.json` is byte for byte V66's, so it is no 7.0 evidence; the
   port's fix table keeps the rename and mask, so a re-port holds them.
2. The shared check cannot compare shared types the dump has no counterpart for: 36 messages
   (`ClientMassiveEntity`, `ServerMassiveEntity`, `AbilityFloatValue`, `HashedString`, the
   `*MuipData` family, ...) and 48 enums. Of the compared enums, 7.2 lacks
   `ProtEntityType.PROT_ENTITY_TYPE_MASSIVE_ENTITY` (10) and 434 `Retcode` numbers the dump's
   `Retcode` does not list. Do the unpaired types stay shared until shown to differ, and does an
   enum number 7.2 lacks move the enum (and every shared type using it) to base? Nothing moves
   until answered. Answered (human, 11-28-2026), no option picked, note: "Some messages, like
   protentitytype and retcode, are additive and belong in base. If the underlying field numbers
   of a message change, that is grounds to keep per-version". Read with this plan's words, the
   note's "base" is the one numbering every version shares and "per-version" is
   `define_base.proto`: an enum only grows, so `ProtEntityType` and `Retcode` stay shared and a
   number 7.2 lacks is reported apart, not as a mismatch; a type moves to `define_base.proto`
   only when its field numbers are shown to change. None of the 36 messages and 48 enums the dump
   has no counterpart for shows that, so all stay shared (PRO-149).
3. Which `AvatarInfo` field carries the extra level state that the `AvatarExtraLevelUpgradeReq`
   handler (056) must update? Settled from the 7.2 client (11-22-2026 progress entry): none.
   The client's extra level check reads only `PROP_LEVEL` and `PROP_BREAK_LEVEL` with the
   promote and extra level tables; 29 is the special state bitmask and 30 a packed animator
   state, so 056's handler sends the level through `AvatarPropNotify` alone.
4. Which 7.2 command, if any, is `SaveCoopDialogReq` (and its `Rsp`)? Base gives it no command id
   and batch 4 found no coop request carrying a main coop id and a dialog id. 060's handler waits
   on this. Candidate: 9800, the hangout module's one unmapped request with two uint32s (13 and
   14), sent from a page's two record fields unless a saved check on the pair already passes. No
   earlier client names it, so it stays unmapped. Answered (human, 11-24-2026): recover it from
   the 7.2 client statically first; an unmatched 7.2 counterpart counts as refactored (11-21).
   Settled from the 7.2 client (11-27-2026 progress entry): 9800, answered on 25449; base gains
   commands 1866 and 1867 for the pair.
5. The co-op requests no server handler takes are not recovered: `PSPlayerApplyEnterMpReq`,
   `PlayerSetOnlyMPWithPSPlayerReq`, `MpPlayOwnerCheckReq` and `MpPlayOwnerStartInviteReq`. Map
   each when a plan handles it? `PlayerApplyEnterHomeResultReq` was mapped in batch 7 (7623,
   `apply_uid` 3, `is_agreed` 10); 033 still registers no handler. Answered (human, 11-28-2026):
   "Recover all four now", no note. `MpPlayOwnerCheckReq` (29037) and `MpPlayOwnerStartInviteReq`
   (8549) were already mapped, and 071's feature-match already answers them (FEA-215).
   `PSPlayerApplyEnterMpReq` and `PlayerSetOnlyMPWithPSPlayerReq` are not recovered (11-28-2026
   progress entry): client recovery, PRO-81. Live trace wanted: whether 25607 or 26588 (each a
   lone string under `target_psn_id`'s key) is the PlayStation apply. No 7.2 code builds either class
   (11-30-2026 progress entry), so the pair is built on base commands 1991 to 1993 alone (033).
6. Is 4838 `StopReminderNotify`? It is mapped on the maintainer's 2026-11-21 ruling, but its 7.2
   handler fires the same show reminder event as 5471's (4838 only skips id 0) and no stop
   handler was found. Keep the mapping, or treat 4838 as a second show reminder notify and leave
   `StopReminderNotify` unmapped? Agent recommendation: keep it mapped but let nothing send it
   until answered; 053's `StopReminder` stays unbound. Answered (human, 11-23-2026): keep 4838
   mapped as `StopReminderNotify` and keep looking for the real stop notify. Looked again
   (11-29-2026 progress entry): no 7.2 command reaches a stop; the cmd-less reminder class shows
   a reminder too, so 4838 stays mapped and nothing sends it.
7. Is `BackMyWorldReq` 6686 or 28289? Settled from the 7.2 client and a gate trace (11-25-2026
   progress entry): 28289 is `BackMyWorldReq`, the realm's own leave, and 6686 is
   `ChangeWorldToSingleModeReq`, the co-op menu's leave; 033 answers both. Re-checked on the
   human's q133 note (11-28-2026): "Are you sure that is the proper name? Re-check the name. The
   7.2 client should send backmyworldreq". The 7.2 client does not: its co-op menu leave sends
   the `ChangeWorldToSingleModeReq` lineage for a guest too (11-28-2026 progress entry), so the
   mapping and 033's handler stay as they are.
8. Is 7.2 `ActivityInfo` field 10 `is_play_open_anim` rather than `is_banner_cleared`? AstaPS gives
   10 as `is_banner_cleared`, but the 7.2 client sets that bool on its own copy when it sends
   `ActivityPlayOpenAnimNotify` (1920), and activity pages read it to decide whether to play the
   opening (11-27-2026 second pass). Nothing found reads it for the banner, which
   `ActivityBannerNotify` drives. Remapping 10 makes a cleared banner stop the opening and
   leaves `is_banner_cleared` unmapped; 062's played state has no 7.2 field until answered.
   Settled from the 7.2 client (11-27-2026 third pass entry): 10 is `is_play_open_anim`. No
   banner path reads an `ActivityInfo` field, so `is_banner_cleared` stays unmapped and the
   banner state lives on the server alone, as official `tryNotifyBanner` keeps it.

## Progress

- [11-16-2026] (09:34:27) M1 slice. `scripts/v72/` (bun, protobufjs 8.8.1 parses all three trees,
  no line-scanner fallback needed) generates `v72/proto/`; `open-shen-proto-v72` builds with
  `--features v72` and `all-versions`, and `default = ["v72"]`. `overrides.ts` was added for
  the `overrides.json` rules. No `names.toml` entries, no overrides. No M1 plan read so far
  names a 7.2-only message (031, 056 and 057 put theirs at M4), so no base edit was made for M1.
  Every AstaPS hand-applied mask agrees with the carried v70 mask.
- [11-16-2026] (10:01:52) Review fixes; the counts below replace the first run's, which read
  AstaPS's commented-out opcodes and its stale 7.1 numbers as 7.2 values.
  - Tool: opcodes are read only from live lines; AstaPS messages its gaps document lists as
    still on 7.1 give no numbers; an AstaPS opcode landing on a dump command with another real
    name is reported, not taken; every `alts` of a field counts; the shared check reports a
    shared field 7.2 lacks or gives to another field; dump commands paired with a base message
    that is no command are reported; an override can fill a base message the dump lacks and
    fails on a name base lacks; `--out` refuses any repository folder but `v72/proto`. The 8
    new tool tests were seen failing first, and so were the dump and `names.toml` tests the
    first run wrote after their code.
  - Golden: the marked `EntityFightPropUpdateNotify.entity_id` test fails with a shift of 21;
    the region test now decodes its bytes back through base (no version decodes a standalone).
  - Inputs: base 3906 types, v70 3460, the dump 3151 types with 1134 cmd ids (comments and
    nested enums all agree), AstaPS 2180 types, 1316 live non-zero opcodes, 105 stale messages.
  - Gap summary: 1058 of 1660 base commands have a 7.2 cmd id; 1928 of 3457 base messages are
    present; 1188 base fields are absent from present messages; 913 dump types stay unpaired;
    314 values come from AstaPS. The compiler counts 1127 absent base fields and 602 missing
    commands. Of the 602, 161 have a live AstaPS opcode; 3 of those land on a dump message, each
    one the dump names otherwise (`SkipPlayerGameTimeReq`/`Rsp`, `HomeCreateBlueprintRsp`), so
    none is taken. `ClientSetGameTimeReq` lost the 792 the first run gave it.
  - Dump and AstaPS disagree on 4 cmd ids (`AddBackupAvatarTeamRsp`,
    `AvatarExpeditionGetRewardReq`, `SceneCreateEntityRsp`, `UgcNotify`; dump kept). 13 field
    shape mismatches are left out (base `UnknownMessage` placeholders, the `Channeller`
    spelling, renamed referents such as `ShareCDBriefInfo`). Commands base lacks: 76, of which
    63 pair with a base message that is no command (a question since answered: they enter
    base). `RegionInfo` and `QueryCurrRegionHttpRsp` keep today's numbers in the dump; the
    7.2-only `RegionInfo` strings stay out.
  - M1 command set: every command has its 7.2 cmd id except `ChangeAvatarReq`: no message in the
    dump's 56 per-topic files carries AstaPS's 4204, though its single-file export does (a question
    since answered: the export is not an input). Absent fields: `GetPlayerTokenReq` `account_ext`,
    `lang`, `psn_region` (and `gate_ticket`, which base does not have); `GetPlayerTokenRsp`
    `account_type`, `gm_uid`, `is_login_white_list`, `is_proficient_player`, `is_watchdog_uid`,
    `reg_platform` and the `unknown_*` fields; `PlayerLoginReq` 18 fields (`checksum`,
    `client_token`, `security_library_md5`, ...); `PlayerLoginRsp` `is_new_player`,
    `is_use_ability_hash`, `player_data_version` and 13 more; `StoreWeightLimitNotify` all four
    count limits; `AvatarDataNotify.owned_trails_list` (mapped since, at 14);
    `PlayerEnterSceneNotify` `is_first_login_enter_scene`, `is_skip_ui` and the `unknown_*`
    fields. `PlayerEnterSceneNotify`
    will also show unknown fields 957, 5 and 2008 (`create_player_uid`, `dungeon_difficulty_type`,
    `template_loading_id`), which base lacks (answered since: they enter base);
    `SceneEntityAppearNotify` and `AvatarDataNotify` carry the shared mismatches (answered since:
    those types move to base).
  - Not done: the shared base edit, waiting on the human then.
    `v72_entity_move_payload_decodes_as_entity_move` waits on the payload mapping annotations
    (006 open questions 1 and 2); the other seven golden tests pass. Client recovery (input 7), the activity, cond and gacha client codes and
    the in-game checks need the running client and were not attempted.
- [11-16-2026] (10:14:24) Cross-branch critique verdicts.
  - Shared mismatches under the default `v72` feature: confirmed by a rerun of the tool (30, the
    tree regenerates unchanged), not fixed. The fix is the base edit the shared question waits on;
    reverting the default would leave the 7.2 client with no codec at all, and a golden test of
    today's numbers would pin the wrong value. The shared question now states the wire consequence.
  - Protocol commits made on Open-Shen-Protocol `main`: rejected. This run was told to commit
    there and push `HEAD:main`; Open Shen `main` still pins 7bf7715, which a plain
    `git submodule update` checks out, so only `--remote` picks up the v72 commits.
- [11-16-2026] (12:46:47) Shared types moved to base, base additions for M1. The human answered
  open questions 1 to 4 (single-file export not an input; shared types numbered differently or
  carrying an entity id move to base; the three `PlayerEnterSceneNotify` fields and the 63 plain
  commands enter base); they are deleted and question 5 is now 1. Two new questions (2, 3).
  - Tool: the shared check marks a same-shape holder under another name as a rename (new test,
    seen failing first). `overrides.json` holds the three renames inside moved types.
  - Base: 22 `define.proto` messages in `define_base.proto` with their 18 entity ids marked;
    `entity_ids.rs` lost `UNMARKED_SHARED` and the v70 shift test now uses `SceneEntityInfo`, both
    seen failing before the move. v65, v66 and v70 carry unchanged copies; the move left the lock
    as it was. Then the three fields (17 to 19) and the 63 command ids (1661 to 1723), each blessed.
    The port script still writes the old `define.proto`; rerunning it would undo the move.
  - Gap summary after the rerun: 1121 of 1723 base commands have a 7.2 cmd id (the 63 all do;
    seven are missing from `cmdids.json`, noted, still taken); 1950 of 3479 base messages present;
    1201 base fields absent, 13 more than before, the moved fields 7.2 lacks or retypes; 317
    values from AstaPS (the three new fields); 12 shared mismatches remain, all renames; 13
    commands base lacks, none in an M1 plan. The compiler counts 1140 absent fields and 602
    missing commands for v72, and 1075, 83 for v70.
  - M1 command set: `ChangeAvatarReq` still has no 7.2 cmd id and stays listed (client recovery).
    `PlayerEnterSceneNotify` now carries 957, 2008 and 5, unmasked (open question 2).
  - Not done: `v72_entity_move_payload_decodes_as_entity_move` still waits on the payload
    annotations; client recovery, client codes and the in-game checks need the running client.
- [11-16-2026] (13:18:16) Review fixes. Two new questions (4, 5).
  - Tool: the shared check compares shared enums by number and the report lists the shared
    types the dump has no counterpart for (two new tests, seen failing first); the rename test
    now covers the message-typed branch (it fails with that comparison inverted). The rerun
    shows 447 shared mismatches: the 12 renames, `ProtEntityType` 10 and 434 `Retcode` numbers
    the dump lacks; 36 shared messages and 48 shared enums are not compared (open question 5).
    "Only renames remain" held only for the compared messages.
  - Overrides: `SceneAvatarInfo.cand_skill_depot_id_list` 30 is gone (open question 3), so v72
    leaves it out; the `CurVehicleInfo` pair names AstaPS as its source.
  - Base: `EvtSetAttackTargetInfo.attack_target_id` and the `ai_threat_map` keys of
    `AiThreatInfo` are marked through the hand list; `SceneMonsterInfo.attack_target_id` and the
    keys of `SceneEntityAiInfo.ai_threat_map` are marked by hand in `define_base.proto`, which the
    port only checks. The lock does not change. The shift-21 test moved into the v70 crate, so
    the default `cargo test --workspace` runs it.
  - Gap summary: 1202 base fields absent (the dropped override), other counts unchanged. The
    compiler counts 1141 absent fields and 602 missing commands for v72.
  - Not taken: the port's masked `PlayerEnterSceneNotify` drops for v65, v66 and v70 and the v72
    masks on the three fields (open question 2); the `unknown_5` to `unknown_8` placeholders
    (open question 4). Commits already on Open-Shen-Protocol `main` and this branch keep their
    messages, since rewording them would need a force push.
- [11-16-2026] (13:29:47) Cross-branch critique verdicts, second round.
  - `PlayerEnterSceneNotify`'s three new fields written unmasked by v72: fixed. The tool leaves a
    field 7.2 masks out of v72 while no mask is carried (new test, seen failing first), so 957,
    2008 and 5 are gone from `v72/proto/`. The old guard, no handler setting them for a v72
    session, could not hold: the game never sees a client version (001). Gap summary: 1205 base
    fields absent; the 317 AstaPS values still count the three.
  - The port script does not write `define_base.proto`: rejected. It is the one-off port (008),
    and `base/proto/` has been edited by hand since (payload tables, the move, the M1 additions);
    `base/tests/entity_ids.rs` checks every hand list entry is marked, so the four new entries
    are enforced, not decorative. 008 now says so.
  - Shared `AvatarInfo` writing 36: rejected. Same number and shape under another name is a
    rename by the shared check, which the human's rule leaves shared; open question 3 states
    this interim, and moving it now would answer that question.
- [11-17-2026] (16:20:12) First static client recovery applied. The human answered field 46
  ("Create a guessed name for the extra name."), the placeholders ("Add all of them now") and the
  ticket ("gate ticket is field 965; verified at the first in-game login"); open questions 1, 3
  and 4 are settled and deleted, question 2 shrinks to the drops nobody read a binary for (now
  1), question 5 is now 2, and `is_move` is new as 3.
  - Tool: an override can carry a 7.2 mask, which must equal a mask carried from v70, and can
    pair a base message with a dump message of another name; both tests seen failing first.
  - Base: `unlocked_skill_depot_id_list` replaces `cand_skill_depot_id_list` (one wire field;
    the lock keeps the numbers); `unknown_5` to `unknown_8` give way to `extra_pos_scene_id` 20,
    5003 to 5006 reserved. Each blessed. `names.toml` holds its first entry, the guessed field.
  - v70: `template_loading_id` 673 and `dungeon_difficulty_type` 831 masked, `v70/tests/golden.rs`
    seen failing first.
  - v72 overrides: `PlayerEnterSceneNotify` `prev_scene_id` 5, `dungeon_difficulty_type` 941 and
    the four masks; `GetPlayerTokenReq` `account_type` 15 and `lang` 793; `ClientSetGameTimeReq`
    and `Rsp` paired with the dump's `SkipPlayerGameTimeReq` and `Rsp` (792, 3517; AstaPS's 7.1
    ids for a separate pair are stale, so there is none to remove); `ChangeAvatarReq` cmd id 4204
    with `move_pos` 5, `skill_id` 6 and `guid` 7. Every new golden test was seen failing before
    the regeneration that turned it green.
  - Not mapped: `ChangeAvatarReq.is_move` (open question 3; answered since: mapped at 14);
    `ClientSetGameTimeRsp` field 5,
    `game_time_locked_quest_list`, which base lacks (no M1 plan needs it); `GetPlayerTokenReq`
    strings 1 and 5 (`account_ext`, `psn_region`, order unknown).
  - Gap summary: 1124 of 1723 base commands have a 7.2 cmd id; 1952 of 3479 base messages
    present (the report counts dump pairs, so `ChangeAvatarReq` is not among them); 1196 base
    fields absent; 911 dump types unpaired; 314 values from AstaPS; 11 commands base lacks; 1
    fingerprint mismatch left.
- [11-17-2026] (19:44:54) Review fixes. v70 `create_player_uid` 1669 is restored with its mask
  (the 7.0 client reads it masked), so v72's override mask for it is now checked against v70; open
  question 1 keeps only the drops nobody read a binary for. The tool leaves overridden fields out
  of the AstaPS values, refuses a mask on an override that sets no field and reads `names.toml`
  `guessed` as a boolean; the game time overrides say which facts came from the client. New
  unticked in-game checks: the v70 enter scene masks in `v70/INDEX.md`, the 7.2 game time pair in
  `v72/INDEX.md`. Regenerated `v72/proto/` is unchanged; the gap summary above now counts 314
  values from AstaPS, the four overridden enter scene fields no longer among them.
- [11-17-2026] (22:01:52) 069 knock-on: the "Base gaps" step lists the tribal reputation
  messages 069 needs at M8 and later, unnamed in the 7.2 schema and recovered from the client.
- [11-17-2026] (22:14:11) Review fix: the tribal message list now uses 069's own wording.
- [11-18-2026] (00:03:46) Correction to the 11-16 entry, which stays as written: base now has the
  token request field as `GetPlayerTokenReq.ticket` (v72 965, v70 986), so `gate_ticket` there
  names what was absent at the time. The Starlight-Protocol reference above keeps its own name,
  `gate_ticket = 986`.
- [11-18-2026] (20:00:35) `v72_entity_move_payload_decodes_as_entity_move` landed on
  `feat/protobuf-compiler-runtime-schema`: hand-built `CombatInvocationsNotify` (cmd 5791) bytes,
  `invoke_list` 14 holding `combat_data` 8 (`EntityMoveInfo` with `entity_id` 1, `motion_info` 2,
  `scene_time` 3) and `argument_type` 6 = 7, decode to `CombatData::EntityMove` and round-trip.
  Seen failing with v72's `combat_data` moved to 9 (the bytes land in `unknown_fields`). Every
  golden test listed above now exists.
- [11-18-2026] (21:23:34) Second static client recovery, after the 7.2 bag showed its capacity
  as `/0` and would not close. Every new golden test was seen failing before the regeneration.
  - `StoreWeightLimitNotify`: `reliquary_count_limit` 1, `material_count_limit` 14,
    `weapon_count_limit` 9 and `furniture_count_limit` 5. The client's limit handler files each
    uint32 under an `ItemType` (3, 2, 4, 6) in its per item type limit table. The other two
    unnamed uint32s, 4 and 7, are not read by that handler; base has only placeholders for them.
  - `PlayerEnterSceneNotify`: `is_skip_ui` 1345, which the client turns into its
    DirectlySetPos loading mode (hk4e-sources sets it for a Lua transfer that skips the UI), and
    `is_first_login_enter_scene` 12 by elimination, the only other unnamed bool.
  - `ChangeAvatarReq.is_move` 14 (open question 3 reworded): only the builder that fills
    `move_pos` sets it, always true; bool 10 is a caller argument base lacks.
  - Still unrecovered: `PlayerLoginRsp` `is_new_player`, `player_data_version` and the other
    absent fields. The client's login handler reads the unnamed bools 2 and 389 and uint32s
    259 and 1331, but only into unnamed state, so nothing ties a number to a base name.
    `GetPlayerTokenRsp` (`gm_uid`, `reg_platform`, `account_type`, `is_proficient_player`,
    `is_login_white_list`, `is_watchdog_uid`) and `GetPlayerTokenReq` `account_ext` and
    `psn_region` were not read further: the earlier size and token deductions still give pairs,
    not one number each. `PlayerLoginReq` is client-to-server and the gate fills its base
    fields itself. `AvatarDataNotify` has one unpaired list, 14; whether it is base's
    `owned_trails_list` is a naming question, so it stays out (answered since: it is).
    Nested login types still lack `AbilityScalarValueEntry`'s four fields, `is_serverbuff_modifier`
    in three ability types, `SceneEntityAiInfo.is_ai_open`, `SceneGadgetInfo.trifle_item` and
    `SceneMonsterInfo` `kill_num` and `monster_route`; none was attempted.
  - Gap summary: 1189 base fields absent; other counts unchanged.
- [11-18-2026] (21:45:22) Review fixes to the second recovery. `ChangeAvatarReq.is_move` is
  unmapped again and question 3 restored, since nobody answered it; the client reading stays
  noted there. `SceneEntityAiInfo.is_ai_open` is now 11, the class's only unnamed bool, and the
  client reads `born_pos` 12 only when it is set; its golden test was seen failing first. Gap
  summary: 1189 base fields absent.
- [11-18-2026] (22:41:22) Human answers. Open question 3: "Map 14, verify in-game later";
  `ChangeAvatarReq.is_move` is mapped at 14 again with its golden test, and the question is
  deleted. The trace effect list M4 adds and base's `AvatarDataNotify.owned_trails_list` are the
  same field under the base name; v72 maps it at 14, AstaPS's `_owned_trace_effect_list`, with a
  golden test. Both tests were seen failing before the regeneration; the in-game checks for both
  stay unticked. Gap summary: 1187 base fields absent.
- [11-18-2026] (22:50:15) Review fixes to the human answers. The 11-16 absent-field list and the
  11-17 "Not mapped" line are annotated with the answers, and plan 056 now names
  `AvatarDataNotify.owned_trails_list` where it said `owned_trace_effect_list`.
- [11-18-2026] (23:53:45) `MonsterAlertChangeNotify` (049) recovered from the 7.2 client: the
  dump lacks it, and the client class's cmd id getter returns 1568, AstaPS's id. Its writer puts
  the packed `monster_entity_list` at 5, `avatar_entity_id` at 2 (the obfuscated name
  `AvatarEnterElementViewNotify.avatar_entity_id` has) and `is_alert` at 10, as AstaPS numbers
  them; all four values are `overrides.json` entries with a golden test, seen failing first.
  Gap summary: 1187 base fields absent, 598 commands without a cmd id.
- [11-19-2026] (00:03:13) The design lists now name the `MonsterAlertChangeNotify` golden test
  and its unticked in-game check, as `v72/INDEX.md` words it.
- [11-19-2026] (00:58:24) From 046's sweep: `ExecuteGroupTriggerRsp` has no recoverable 7.2 cmd
  id. The client sends `ExecuteGroupTriggerReq` (28215) fire and forget and dispatches responses
  by cmd id, so no code ties a class to the Rsp; 314 unmapped commands carry only `retcode`.
  AstaPS lists it as unknown and the dump lacks it. It stays unmapped.
- [11-19-2026] (02:48:54) From 056: three avatar requests recovered from the 7.2 client, each an
  `overrides.json` entry with a golden test seen failing first. `AvatarUpgradeReq` 25279: its
  writer puts `avatar_guid` at 2 and a repeated `ItemParam` at 8, which base now has as
  `item_param_list` (human answer: base keeps the 3.4 pair beside it). `AvatarPromoteReq` 6528:
  `guid` at 3; the class that sends it also handles `AvatarPromoteRsp`, and AstaPS's 12 is wrong.
  `AvatarSkillUpgradeReq` 5959: `old_level` 6, `avatar_skill_id` 9, `avatar_guid` 12, as AstaPS
  numbers them. Gap summary: 1184 base fields absent, 594 commands without a cmd id. Regenerating
  also reorders `ChallengeRecord`'s `challenge_index` and `challenge_id` in `cmd_dungeon.proto`
  against the committed file; that file was left as committed.
- [11-19-2026] (03:50:00) From 046: `ExecuteGroupTriggerRsp` mapped to 1665 after all, with
  `retcode` at 12 (`fix(proto-v72)`), and base gives it command 1724 (`feat(proto-base)`, lock
  blessed). The class is the only client message with a string, a repeated int32 and an int32;
  its string field carries the Req's `source_name` obfuscated name. Golden test
  `v72_execute_group_trigger_rsp_is_1665_with_its_retcode_at_12`, seen failing before the
  regeneration. The regeneration also reorders `ChallengeRecord`'s fields against the committed
  file; that hunk is left out, being another change's.
- [11-19-2026] (04:05:00) Open task added: the 7.2 camera look notifies map only part of their
  fields (`BeginCameraSceneLookNotify`: `other_params`, `keep_rot_type`, `entity_id`,
  `duration`), so 053's looks by position wait on recovering the rest.
- [11-19-2026] (04:40:00) For 049's monster routes (M2), under the "Base gaps" rule: base
  `SceneEntityAiInfo` gains `monster_route` (`MonsterRoute`, 9, lock blessed), and v72 maps it to 9
  (`overrides.json`, source AstaPS, which holds a `MonsterRoute` there; the 7.2 `SceneMonsterInfo`
  has no route field). Not read from the 7.2 client. Golden test
  `v72_scene_entity_ai_info_carries_the_monster_route_at_9`.
- [11-19-2026] (21:35:44) From 048's client gadgets (the human's "monster arrows deal no damage"):
  `EvtCreateGadgetNotify` mapped to 3100 with `init_pos` 12, `init_euler_angles` 10,
  `owner_entity_id` 2, `prop_owner_entity_id` 3, `config_id` 9, `entity_id` 7, `forward_type` 4
  and `target_entity_id` 13. Read from 3563 creates the 7.2 client sent (hilichurl arrows and
  pebbles, abyss mage fields), each value matching its meaning there; AstaPS gives the same
  numbers, the dump lacks the class. The packets also carry 1 (a uint 1 in a few), 5 (always 2),
  14 (4001 or 9001), 914 (always 1), 1480 (a small int, AstaPS `local_id`) and 1496 (a message
  holding the ability gadget name); none proves a base field, so `room_id`, `camp_type`,
  `camp_id`, `is_peer_id_from_player`, `guid`, `sight_group_with_owner`,
  `is_true_life_time_by_owner` and the rest stay unmapped. Golden test
  `v72_evt_create_gadget_notify_is_3100_with_the_recorded_numbering`, seen failing first. Gap
  summary: 1151 base fields absent, 578 commands without a cmd id.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): 7.2 cmd ids
  the 079 sweep met unmapped: `ReliquaryDecomposeReq`, `TeamMoonPhaseChangeNotify` (named in the 7.2
  name translation, no cmd id) and `TeamHexenzirkelChangeNotify`; and fields: the base
  `meet_cond_list` and `expire_cond_list` of `ActivityCondStateChangeNotify`, which v72 lacks.
- [11-19-2026] (22:23:51) Third static client recovery, for the requests the 7.2 client sends
  that the gate logged as undecodable and for the social, profile, shop and tower requests. Each
  class is named by its cmd id getter and by its senders: the sending class's method set and the
  callers of the sending method match the 6.7 client's sender of the named message. Fields come
  from the writer's tags and from field names shared with mapped messages. Every value is an
  `overrides.json` entry with a golden test seen failing first; the new in-game checks are
  unticked in `v72/INDEX.md`.
  - Social: `AskAddFriendReq` 29876, `DeleteFriendReq` 29990, `AddBlacklistReq` 27219 and
    `RemoveBlacklistReq` 20093 with `target_uid` (4, 7, 7, 1); `GetPlayerAskFriendListReq`
    21795, `GetPlayerBlacklistReq` 20276, `GetRecentMpPlayerListReq` 3402 and
    `GetChatEmojiCollectionReq` 27745, all empty; `UpdatePlayerShowAvatarListReq` 21087 (list 4,
    `is_show_avatar` 15); `PlayerReportReq` 27416 (content 10, module name 2, uid 5, subtype 4,
    module id 14, reason 15). The pushes were already mapped.
  - `GetPlayerFriendListReq` moves from 20856 to 1684: the class on 20856 is sent by the map
    module, where the 6.7 client sends `GetMapMarkTipsReq`, which now takes 20856.
  - Profile: base `SetPlayerHeadImageReq` gains `profile_picture_id` (2, lock blessed), v72 maps
    the request to 22526 with it at 3; `GetAllUnlockNameCardReq` 812. The other profile requests
    were already mapped.
  - Shop: `GetShopReq` 8825 (`shop_type` 12) and `GetShopmallDataReq` 27698, the empty request the
    shop button sends.
  - Tower: `TowerAllDataReq` 22477 (`is_interact` 7), `TowerEnterLevelReq` 24552
    (`enter_point_id` 4) and `TowerSurrenderReq` 5339.
  - Logged ids: 20353 `SetOpenStateReq` (key 11, value 14), the tutorial popup candidate; 2375
    `PathfindingEnterSceneReq`, 6191 `ToTheMoonEnterSceneReq`, 2330 `ObstacleModifyNotify`, 868
    `ClientAIStateNotify` (entity 2, tactic 1), 8137 `GetAreaExplorePointReq`, 6912
    `GetDailyDungeonEntryInfoReq`, 29386 `GetInvestigationMonsterReq`, 29401
    `GetCityReputationMapInfoReq`.
  - Not mapped: 6949 (a widget request, `GetWidgetSlotReq` or the quick slot list, not told apart),
    9775 and 4111 (avatar requests base lacks), 3486 (map module, no unique match), 1724 (one entity
    id; `SceneEntityDrownReq` matches one caller of three), 9194 and 23630 (no 6.7 counterpart), and
    the lobby ids 1591, 4918, 4639 and 5315. `TowerRecordHandbookReq` has no 6.7 name to match.
    `ProfilePictureChangeNotify` was not found: no 7.2 message holds a lone `ProfilePicture`.
    `GetProfilePictureDataRsp`, which base lacks, is 27386 with `retcode` at 12 as AstaPS has it,
    its list at 5 or 14; AstaPS's 21795 for the request is not taken, since the friend page and both
    red point holders send 21795 exactly where the 6.7 client sends `GetPlayerAskFriendListReq`. The
    red point holders' other empty request, 23169, is new since 6.7 and unnamed. The tower fields
    7.2 lacks (`TowerAllDataRsp` daily, skip and record counts, `TowerCurLevelRecord` floor and
    level, `TowerLevelEndNotify` and `TowerLevelStarCondData`) are unique to their classes and were
    not read; the `ObstacleModifyNotify` remove list and the tower and pathfinding version fields
    are not told apart from their siblings.
  - Gap summary: 1182 of 1733 base commands have a 7.2 cmd id; 1158 base fields absent (the new
    messages bring their unmapped base fields); other counts unchanged.
- [11-19-2026] (22:27:48) Review of 048's client gadgets: the `init_euler_angles` evidence in
  `overrides.json` now says what the packets hold (y the heading, and in a few packets x and z a
  small pitch and roll), not "only y"; the mapping is unchanged. The 7.2 client's life rule for a
  client gadget is `life_by_owner_type` (base field 500, AstaPS 126), unconfirmed for a 7.2
  create, so 3.4's `is_true_life_time_by_owner` stays unmapped and 048's `ByOwner` is inactive on
  7.2 until server-only data or a gate trace of a create carrying 126 confirms it. The 7.2 client id
  mark has two candidates (bit 31, or the index bits 0x300000), recorded in 048's Open questions
  for the human.
- [11-19-2026] (23:12:50) Review fixes to the 22:23:51 recovery, each an `overrides.json` entry
  with a golden test seen failing first:
  - Base gains `GetProfilePictureDataReq` and `GetProfilePictureDataRsp` (1734, 1735, lock
    blessed, `names.toml` entries). v72 maps the request to 21907, the empty class the profile
    picture page sends from its setup, and the response to 27386 (`special_profile_picture_list`
    5, `retcode` 12). 23169 is not it: the social module answers it through 24836, whose notify
    the profile tab waits on. The response's other repeated uint32, 14, has no base field (the
    7.0 reference shape carries a frame list beside the picture list).
  - `GetFriendShowAvatarInfoReq` 5651 (`uid` 8). `GetFriendShowNameCardInfoReq` stays unmapped:
    neither the 6.7 nor the 7.2 client handles `GetFriendShowNameCardInfoRsp` or sends a request
    for it, and base gives the request no command id.
  - `ObstacleModifyNotify.remove_obstacle_ids` 15 (every logged removal carries only 15, each id
    one an earlier add carried; 6 and 7 never appear) and `ObstacleInfo.shape` 4 (the dump's
    nested shape enum).
  - Tower: `TowerCurLevelRecord` `cur_floor_id` 8 and `cur_level_index` 3, `TowerLevelEndNotify`
    `continue_state` 10 and `next_floor_id` 5, `TowerLevelStarCondData` `star_cond_index` 5 and
    `cond_value` 14, and `TowerRecordHandbookReq` 25739 (the abyss page's record button, which
    opens the handbook when the response's notify arrives). `TowerBriefDataNotify` (8853, which
    070 needs too): `tower_schedule_id` 13, `next_schedule_change_time` 4 and
    `schedule_start_time` 7 (the obfuscated names `TowerAllDataRsp`'s fields have),
    `last_floor_index` 12 and `last_level_index` 5 (the first and second argument of the setter
    the 6.7 client calls with them), `total_star_num` 6 (the one count stored on its own);
    its 10 goes to a method the 6.7 client calls with an unnamed field, so base's `unknown_1`
    stays out.
  - Tower fields still unmapped, with what was tried: `TowerAllDataRsp`'s uint32s 1, 12 and 15 are
    `commemorative_reward_id`, `valid_tower_record_num` and `skip_to_floor_index` in some order
    (the 6.7 client's handler stores exactly those three, named by its name translation, and the
    7.2 handler stores exactly 1, 12 and 15), but the 7.2 module reads them only through getters
    and setters no code calls directly, and no other message shares their obfuscated names. Its
    4 and 13 are `daily_floor_id` and `daily_level_index` in some order:
    `TowerDailyRewardProgressChangeNotify` (23625) carries the same two obfuscated names at 9
    and 4, but its 7.2 handler is empty and nothing reads either field. `TowerMonthlyCombatRecord`'s
    five single `TowerFightRecordPair`s (12, 11, 1, 10, 6) stay unmapped: the 6.7 name translation
    names only `most_reveal_avatar_list` of that class.
  - `AskAddFriendReq`'s 13 (the request source) and `UpdatePlayerShowAvatarListReq`'s bool 10 stay
    unmapped (no base field) and are now named in their evidence and checks; the shop, profile
    picture, friend card and tower checks wait on their handlers.
  - Rejected: v65 already reads `SetPlayerHeadImageReq.profile_picture_id` at 12, since the
    compiler strips the `_` marker of `_profile_picture_id`.
  - Gap summary: 1186 of 1735 base commands have a 7.2 cmd id; 1144 base fields absent.
- [11-20-2026] (01:26:10) Second review fixes, no mapping changed: the tower end screen check now
  clears floor 9 chamber 3 with the floor finished, since official sends `continue_state` 2 and
  `next_floor_id` only then (a cleared chamber that leaves the floor open sends 1 and no floor id);
  054's head image doc comment and index entry name the 22526 `profile_picture_id` the handler
  ignores, and its design no longer cites official `setProfilePicture` for the picture id path.
- [11-20-2026] (07:09:30) `fix/gate-openstate-burst`: 6949 is `GetWidgetQuickSlotListReq`, mapped by
  an override: the empty class's cmd id getter returns 6949, the widget manager's sender of it is
  inlined into the quick-use module's refresh, and the manager's `GetWidgetQuickSlotListRsp`
  (9610) handler feeds that same module; AstaPS agrees. The 7.2 client sends it in a burst after
  an `OpenStateChangeNotify` that opens many states (026's Progress). Its other empty widget
  request, 20085, which AstaPS names `GetWidgetSlotReq`, stays unmapped. Regenerating today also
  reorders fields in unrelated messages of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no
  number change; those were left out of the commit.
- [11-20-2026] (08:10:39) `fix/proto-v72-batch-3`, from static analysis of the 7.2 client unless
  said otherwise; each mapping's evidence is in `overrides.json`.
  - `ToTheMoonQueryPathReq` is 6111: nine of base's ten fields mapped (`use_full_neighbor` has no
    7.2 field; the class's only bool is `refined` at 7); the repeated int32 at 13 stays out (no
    base field); the repeated Vector at 10 and option 2 were added in the review fixes below.
  - `QueryPathReq.OptionType` 3 is `OPTION_FIRST_CAN_GO_SUCCESS_ONLY` (the 7.2 version dump),
    added to base. Official 3.4 lacks it; the seam still answers it `FAIL`.
  - `QuestUpdateQuestTimeVarNotify` has no 7.2 cmd id: every cmd id getter of the 7.2 client has
    a class in the dump, and none but `ParentQuest` carries the obfuscated `time_var_map`; the 6.7
    client registered the class and never read it. Time vars reach 7.2 only on `ParentQuest`.
  - Quest vars: the 7.2 client copies exactly 40 slots from both `ParentQuest.quest_var` and
    `QuestUpdateQuestVarNotify.quest_var` (a loop bound of 40, missing slots read as 0), so the
    quest crate's `QUEST_VAR_COUNT` is now 40.
  - Mapped from the gate's undecodable lines: `SceneEntityDrownReq` 1724 (resent while
    unanswered), `AvatarEnterElementViewNotify` 948, `EnterTransPointRegionNotify` 25959,
    `ExitTransPointRegionNotify` 3410, `ClientLockGameTimeNotify` 4743, `ChangeGameTimeReq` 9625,
    `TakePlayerLevelRewardReq` 8154, `QuestTransmitReq` 8227,
    `ClientLoadingCostumeVerificationNotify` 23544, `EntityForceSyncReq` 25153,
    `WatcherEventTypeNotify` 27620, `DestroyMaterialReq` 26446, and the empty
    `GetWidgetSlotReq` 20085, `PersonalLineAllDataReq` 23596, `GetAllActivatedBargainDataReq`
    26676, `GetRegionSearchReq` 29966, `ReunionBriefInfoReq` 4610 and `GetHomeExchangeWoodInfoReq`
    4386.
  - Gaps base lacks in those: `EntityForceSyncReq` 25153 field 13 (`parent_quest_id` in the dump
    and Starlight-Protocol's 7.0; some 7.2 frames carry it), and `QuestTransmitReq`
    8227 uint32 field 2 (`template_loading_id` in Starlight-Protocol's 7.0 and AstaPS) and bool
    field 13. They enter base under the Base gaps rule when 032 or 059 needs them.
  - Named but not mapped, base lacks them: the character screen's `GetAvatarRecommendationReq`
    9775 (the dump's name) and a reliquary recommendation request 4111 (unnamed; its response is
    9326), so 026's check that the character screen drops no frame as undecodable stays open on
    them; `UiSettingInputTypeNotify` 1419, `GetBeyondPlayerSocialInfoReq` 6368,
    `QuestQuickLaunchReq` 20326, `GetShopBatchReq` 24181, `GetBeyondPlayerInfoReq` 25656 and
    `AnecdoteGetDataReq` 29625 (named by AstaPS or the dump; not checked against the client).
    AstaPS names alone, left unmapped: 346, 498, 3966, 9546 and 28799.
  - Unnamed: 9194 (one entity id, sent by an ability mixin with no 6.7 counterpart found), 1591,
    2280, 3385, 3486, 4639, 4918, 5315, 5863, 7253, 9469, 9526, 22134, 22361, 23630, 23788, 25332,
    28013 and 28563.
- [11-20-2026] (08:39:46) Review fixes on `fix/proto-v72-batch-3`:
  - The 7.2 `ToTheMoonQueryPathReq` option enum has `OPTION_FIRST_CAN_GO` (2), which base and
    official 3.4 lacked, and its only repeated Vector, at 10, is taken to hold that option's
    candidates (guessed from the shape). Base gained `OPTION_TYPE_FIRST_CAN_GO` and
    `destination_pos_list` (an Open Shen name, guessed, in `names.toml`), mapped to 10; the
    repeated int32 at 13 stays out. The seam (032) answers option 2 like `QueryPathReq`'s
    `FIRST_CAN_GO`: a straight line to the first listed destination, 6002 on an empty list.
  - `GetAvatarRecommendationReq` and the reliquary recommendation request left base and v72 under
    the Base gaps rule, since no current plan handles them; base command ids 1736 and 1737 stay
    reserved in the lock.
  - The `ChangeGameTimeReq` in-game check names its trigger, the Paimon menu clock.
- [11-20-2026] (08:58:27) Second review fixes on `fix/proto-v72-batch-3`: the `ChangeGameTimeReq`
  check now says to turn the clock's hour hand, which reaches the sender through
  `GlobalActor.ChangeDay24TimeClock`; the time slider class belongs to an environment editor view.
  The batch 3 `ToTheMoonQueryPathReq` line and 079's scene nav entry match the code again.
- [11-20-2026] (11:31:00) `fix/proto-v72-batch-4`, from static analysis of the 7.2 client; each
  mapping's evidence is in `overrides.json`, each with a golden test seen failing first.
  - Confirmed as pinned: `SceneEntityAiInfo.monster_route` 9 (049) and `ReliquaryUpgradeRsp`
    `old_level` 7 and `cur_level` 15 (055).
  - `ShowTemplateReminderNotify` `is_revoke` 15 and `is_need_cache` 12 (053).
  - `WeaponAwakenReq` 21900 (`target_weapon_guid` 3, `item_guid_list` 8, `awaken_material_count`
    10; 055).
  - Expeditions (056): `AvatarExpeditionAllDataReq` 8434, `AvatarExpeditionCallBackReq` 6802
    (`avatar_guid` 8), and `AvatarExpeditionGetRewardReq` 20594 (`avatar_guid` 14). The dump's
    `AvatarExpeditionGetRewardReq` label on 25701 is wrong.
  - `AvatarExtraLevelUpgradeReq` 25701 (`avatar_guid` 13), sent from the level break confirm, and
    `AvatarExtraLevelUpgradeRsp` 5936 (`old_level` 8, `cur_level` 13; 056). 6735 and 28743 are not
    it: they carry an avatar special state bitmask, the same value as `AvatarInfo` 29.
  - `DailyTaskFilterCityReq` 4468 (`city_id` 14; 060).
  - `WatcherChangeNotify` 682: `new_watcher_list` 4, `removed_watcher_list` 12 (AstaPS has 3; 061).
  - `TakeCompoundOutputReq.is_claim_all` 10 (068).
  - `SceneEntityDrownRsp` 21549 (`entity_id` 10, `retcode` 4; 043), picked by elimination, not
    read from a client reader: of the six 7.2 commands holding only an entity id and a retcode,
    3800 and 20461 are mapped to other messages and 26119, 1003 and 28220 have client readers.
    The 6.7 client never read the response either.
  - Not recovered: `StopReminderNotify` (4838 is a candidate by elimination only),
    `SetLimitOptimizationNotify` (no 7.2 command carries a lone `is_active`),
    `AvatarChangeElementTypeRsp` (one of 21521, 7958, 24165 and 34656, retcode-only responses the
    client does not tell apart), `SaveCoopDialogReq` and `Rsp`, and `AvatarInfo` 30. The 20594
    claim-all bool at 4 has no base field.
  - The 1724 drown check now lures a hilichurl near Starfell Lake, since the traced entity id was
    a monster's.
- [11-20-2026] (11:31:00) Correction to the 11-19-2026 (23:12:50) entry: `GetProfilePictureDataRsp`
  27386 carries `special_profile_picture_list` at 14, not 5. The client's profile picture dialog
  merges field 5 with the default frame const into its frame set and builds its picture set from
  14, so 5 is the head frame list. v72 now maps the list to 14; `names.toml` and the in-game check
  match.
- [11-20-2026] (11:54:52) Review fixes on `fix/proto-v72-batch-4`: the `SceneEntityDrownRsp` 21549
  line above and its v72 in-game check name the six candidates it was picked from by elimination;
  043 says the client has no reader for it, so it cannot end the 1724 resends. The Base gaps 056
  "extra level tier" premise is disproved for `AvatarInfo` 29 (a special state bitmask); which
  field carries the extra level state is open question 3. The `WatcherChangeNotify` check names
  quest 35725 and row 1026; 054, 061, the player-watcher index and `on_filter_city`'s doc
  comment match the batch 4 mappings.
- [11-20-2026] (12:12:35) `SaveCoopDialogReq` is still unmapped after batch 4; recorded as open
  question 4 for 060. The batch 4 `DailyTaskFilterCityReq` and `TakeCompoundOutputReq.is_claim_all`
  mappings now have handlers (060, 068).
- [11-20-2026] (12:41:56) Base names `TakeCompoundOutputRsp.retcode_list` (5000, was
  `unknown_1`) and v72 maps it to 8528 field 11: in the maintainer-supplied 7.2 version dump the
  class's only repeated int32 carries the obfuscated name of `TakeAllForgeOutputRsp.retcode_list`,
  and AstaPS has a repeated int32 at 11. 068's claim all sends one retcode per compound it could not take in it. Golden test
  `v72_take_compound_output_rsp_reads_the_retcode_list_at_11`; the v72 in-game check is unticked.
- [11-20-2026] (12:16:44) `feat/game-coop-player-search`, the co-op screen's three empty requests,
  from static analysis of the 7.2 client checked against the 6.7 client's senders; each is an
  `overrides.json` entry with a golden test seen failing first:
  - `GetOnlinePlayerListReq` is 22361: the player module sends it, called from the co-op lobby
    page's refresh, as the 6.7 player module's sender is.
  - `GetWorldMpInfoReq` is 3966: the mp module's sender zeroes the field its `GetWorldMpInfoRsp`
    (5681) handler fills, called from the lobby page's setup, as in 6.7. AstaPS's
    `GetOnlinePlayerListReq` label on 3966 is wrong.
  - `GetPlayerMpModeAvailabilityReq` is 3902: six UI senders at the six call offsets of the 6.7
    client's six senders.
- [11-20-2026] (13:44:26) Correction to the 11-20-2026 (11:30:16) not-recovered list, from the 7.2 client:
  4838 is not `StopReminderNotify`; the client handles it and shows a reminder from its id, like
  5471 and `DungeonShowReminderNotify`. The 7.2 client does hold both messages, with no command
  id: `StopReminderNotify` is the obfuscated message with only `reminder_id` at 1, reached by no
  command, and `SetLimitOptimizationNotify` the one with only `is_active` at 1, which the level
  module reads at command id 0, so nothing on the wire reaches it. Neither joins v72 (008); 053
  keeps `StopReminder` and `SetLimitOptimization` unbound.
- [11-20-2026] (15:55:01) The 13:44:26 entry's `SetLimitOptimizationNotify` is unconfirmed.
  7.0 sent it at command 21715 with `is_active` at 10 (`v70/proto/cmd_activity.proto`); 7.2
  reshuffles both, so that neither ties nor rules out the 7.2 message picked, the only one
  holding a lone bool at 1. No 7.2 handler or class name has been found for it, so whether 7.2
  dropped the command or the pick is the wrong message stays open. 053's open question reads it
  that way.
- [11-20-2026] (14:01:51) `fix/proto-v72-mp-requests`, the co-op and hangout requests v72 lacked,
  from static analysis of the 7.2 client checked against the 6.7 and 7.1 clients; each is an
  `overrides.json` entry with a golden test seen failing first:
  - `PlayerApplyEnterMpReq` is 9526, `target_uid` at 12, the request the 7.2 client sent on
    Request to Join (`6086c2d72f` decodes to 100000006). Its sender is the mp module's.
  - `PlayerApplyEnterMpResultReq` is 4544, `apply_uid` at 10 and `is_agreed` at 14: the type 1
    (Multiplayer) case of the mp module's apply type switch, the case the 7.1 client sends
    AstaPS's 7.1 id 28491 from. 9447 stays the dump's `Rsp`; its class holds the two uint32s, the
    int32 and the bool the dump gives it.
  - `BackMyWorldReq` is 6686 (AstaPS agrees), sent by an mp module method matching the 7.1
    client's sender of 24714 instruction for instruction.
  - `SceneKickPlayerReq` is 21380, `target_uid` at 4: the kick confirm callback sends it outside a
    home and `HomeKickPlayerReq` (27541) in one, as in 6.7. AstaPS's 7.1 id 29095 has no getter in
    the 7.1 client.
  - Hangout: `UnlockCoopChapterReq` 687 (`chapter_id` at 2), `CancelCoopTaskReq` 26546 (4),
    `SetCoopChapterViewedReq` 29066 (13) and `TakeCoopRewardReq` 2646 (`reward_config_id` at 9),
    each told apart by its callers as in 6.7. `SaveCoopDialogReq` stays open (question 4, with
    a candidate); the requests no handler takes are open question 5.
- [11-20-2026] (16:08:11) `fix/proto-v72-mp-requests` review fixes: `JoinPlayerSceneReq` is 5840,
  `target_uid` at 1, the request the guest's client sends after an agreed apply. Its sender
  matches the 6.7 client's mp module sender instruction for instruction and is called from the
  matches of the 6.7 handlers of `PlayerApplyEnterMpResultNotify` and
  `PlayerMatchAgreedResultNotify`; 5538 stays the dump's `Rsp`. Golden test seen failing first.
  The hangout check is split into one item per request.
- [11-21-2026] (09:15:00) `fix/proto-v72-recovered-ids`, from static analysis of the 7.2 client,
  the 7.2 obfuscated dump and AstaPS; each mapping's evidence is in `overrides.json`, each with a
  golden test seen failing first:
  - `ShopGoods`: `buy_limit` 11, `single_limit` 1983 and `disable_type` 8 from the client's
    sold-out check and buy count cap; `pre_goods_id_list` 14 is likely (a goods method walks it as
    goods ids). Not recovered: `mcoin` and `scoin` (9 and 10, order unknown), `secondary_sheet_id`
    and `discount_id` (among 263, 695, 1411, 1473 and 1739); the bool at 441, which makes the
    client read bought as the limit, has no base field.
  - `UgcNotify` is 27319, `is_ugc_feature_closed` at 8; the dump's `UgcNotify` label on 23209 is
    wrong. `is_ugc_publish_ban`, `is_ugc_publish_feature_closed` and
    `is_ugc_link_button_feature_closed` are among its bools 2, 6, 9, 12, 14 and 15, not recovered.
  - Requests: `TakeInvestigationRewardReq` 9056 (`id` 3), `TakeInvestigationTargetRewardReq` 29063
    (`quest_id` 15), `GetCityReputationInfoReq` 26100 (`city_id` 4), `GetCityHuntingOfferReq`
    26957 (`city_id` 10), `InterruptGalleryReq` 29535 (`gallery_id` 13), `GetAllSceneGalleryInfoReq`
    346, `GetBlossomBriefInfoListReq` 27168 (`city_id_list` 9), `OpenBlossomCircleCampGuideNotify`
    26611 (`circle_camp_id_list` 4, `refresh_id` 14), `OfferingInteractReq` 8367 (`offering_id`
    2), `PlayerOfferingReq` 148 (`offering_id` 3), `GetUgcReq` 24446 (all six fields, AstaPS's
    numbers) and `SaveUgcRsp` 8131 (`ugc_guid` 11, `retcode` 6, `ugc_type` 12, `is_new_ugc` 8,
    the last likely).
  - Corrections: `UgcMusicBriefInfo.ugc_guid` is 5 and `import_from_ugc_guid` 8 (the dump swaps
    their labels); `GetUgcRsp.ugc_guid` is 8, which the dump labels `import_from_ugc_guid`.
  - Base gaps, base left unedited: `LanV5CardBriefInfo` 5 is `ugc_guid`, which base lacks, so v72
    still maps `import_from_ugc_guid` there; `SaveUgcRsp`'s brief infos (music 15, card 13) and
    its rename enum at 4; `InterruptGalleryReq`'s bool at 9.
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1238 of 1738 base commands have a 7.2 cmd id;
    1137 base fields absent.
- [11-21-2026] (10:19:10) Review fixes on `fix/proto-v72-recovered-ids`: the
  `UgcMusicBriefInfo.ugc_guid` and `GetUgcRsp.ugc_guid` overrides cite AstaPS (5 and 8) instead
  of the dump; regenerated `v72/proto/` is unchanged. sdk's price tiers skip non-canonical ids
  (`Tier_05`), a quoted `{{price_tiers}}` override fails start, and the all-in-one defaults
  `[sdk] pack_path` to `[resources] path`. Whether the dump-only field numbers may stay waits on
  the human (Inputs 1).
- [11-21-2026] (12:26:53) `fix/proto-v72-gcg-home-ids`, from static analysis of the 7.2 client and
  the single-file export; each mapping's evidence is in `overrides.json`, each with a golden test
  seen failing first. Card game (074), confirmed: `GCGAskDuelRsp` 27205 and
  `GCGSettleOptionReq`/`Rsp` 27669 and 25780; likely: `GCGSettleNotify` 2722, `GCGAskDuelReq` 21866
  (28302 and 23793 are the other branches of its sender, picked by a flag not recovered),
  `GCGInitFinishReq`/`Rsp` 28305 and 6879, `GCGBackToDuelReq`/`Rsp` 1562 and 25883,
  `GCGOperationRsp` 27313, `GCGGameBriefDataNotify` 8691, `GCGStartChallengeReq` 28796,
  `GCGDSChangeDeckNameReq` 2004, `GCGDSDeleteDeckReq`/`Rsp` 27455 and 25230,
  `GCGDSChangeCurDeckReq`/`Rsp` 3159 and 9624, `GCGDSChangeCardBackReq`/`Rsp` 25566 and 22760,
  `GCGDSChangeFieldReq`/`Rsp` 258 and 4848, `GCGDSCardBackUnlockNotify` 8953,
  `GCGDSFieldUnlockNotify` 8809, `GCGDSChangeCardFaceReq` 27268, `GCGDSCardFaceUnlockNotify` 25533,
  `GCGDSCurDeckChangeNotify` 25816, `GCGDSDeckUnlockNotify` 21163,
  `GCGGrowthLevelTakeRewardReq`/`Rsp` 5850 and 25925, and `GCGDSDeckData`'s `card_back_id` 3 and
  `field_id` 12. Home (052): `HomeGetGroupRecordReq` 26657 and `HomeClearGroupRecordReq` 25578,
  `group_id` at 6. Left out: `GCGAskDuelRsp.duel` and `GCGSettleNotify`'s settle oneof (`GCGDuel`,
  `GCGArenaSettle` and `GCGPVEActivitySettle` have no 7.2 numbering), `GCGGameBriefData`'s
  `player_brief_list` (same) and `game_uid` and `verify_code` (3 and 15, order not recovered), the
  new bools of the card back and field requests and replies, `GCGSettleNotify` 13, and
  `GCGStartChallengeByCheckRewardReq` 834 (no base command). `HomePlantInfoReq` stays unmapped: its
  reply 26057 has no client handler or sender. Regenerating also reorders fields of `cmd_dungeon`,
  `cmd_fight` and `cmd_item` with no number change; left out of the commits. Gap summary: 1269 of
  1761 base commands have a 7.2 cmd id; 1141 base fields absent.
- [11-21-2026] (13:07:53) Review fixes on `fix/proto-v72-gcg-home-ids`, against the 12:26:53
  entry, which stays as written. `GCGSettleNotify` 2722 and `GCGDSChangeDeckNameReq` 2004 are
  unmapped again with all their fields: no per-topic file of the dump holds either, only the
  single-file export, which is not an input (Inputs 1), and no client evidence was recorded for
  them. `GCGGameBriefData`'s `game_id` 7, `business_type` 9 and `platform_type` 14 come from the
  single-file export too; unmapped since by the human ruling now in Inputs 1 (13:30:42 entry). From the per-topic dump: `GCGDSChangeCardFaceRsp`
  625 `card_id` 12 (the one obfuscated name `GCGDSCardNumChangeNotify` and
  `GCGDSCardProficiencyNotify` share, base's `card_id` in both) and `face_type` 13 (by
  elimination), and `GCGDSChangeDeckNameRsp` 24095 `is_only_check` 5 (the class's only bool, the
  other three fields pairing by name). Two golden tests, seen failing first. The
  `GCGStartChallengeReq` check now expects `GCGStartChallengeByCheckRewardReq` (834, `level_type`
  8, `level_id` 9, `config_id` 13) first; base gives 834 no command, so it stays unmapped. Gap
  summary: 1267 of 1761 base commands have a 7.2 cmd id; 1136 base fields absent.
- [11-21-2026] (13:30:42) Second review fixes on `fix/proto-v72-gcg-home-ids`, applying the
  Inputs 1 ruling. No disassembly session was free, so nothing new was recovered from the client.
  Unmapped: `GCGGameBriefData`'s `game_id` 7, `business_type` 9 and `platform_type` 14; the
  replies `GCGDSChangeCardBackRsp` 22760, `GCGDSChangeFieldRsp` 4848 and
  `GCGGrowthLevelTakeRewardRsp` 25925 and the notifies `GCGDSCardBackUnlockNotify` 8953 and
  `GCGDSFieldUnlockNotify` 8809, all with their fields (no client handler or sender, only the
  export's shared field names); and the fields `GCGAskDuelRsp.retcode` 6, `GCGInitFinishRsp.retcode`
  10, `GCGBackToDuelReq.is_back` 10, `GCGBackToDuelRsp.retcode` 1, `GCGSettleOptionReq.option` 2,
  `GCGSettleOptionRsp` `option` 9 and `retcode` 14, and `GCGGameBriefDataNotify` `gcg_brief_data`
  15 and `is_new_game` 6, whose numbers only the export gave. Those commands keep their cmd ids
  and go out empty. The other field numbers on this branch's commands are the export's too, under
  a cmd id with a client handler or sender; their `overrides.json` entries now say so, and whether
  they may stay is a question to the human. Golden tests adjusted, seen failing first. Gap
  summary: 1262 of 1761 base commands have a 7.2 cmd id; 1142 base fields absent.
- [11-21-2026] (13:13:32) `fix/proto-v72-seal-battle-fields`, from static analysis of the 7.2
  client; each mapping's evidence is in `overrides.json`, each with a golden test seen failing
  first. `SealBattleBeginNotify` (7320) maps `seal_max_progress` to 2 and `seal_radius` to 6;
  `SealBattleProgressNotify` (7291) maps `max_progress` to 3 and `seal_radius` to 13. The client's
  seal gadget component divides progress by the maximum for its ring and shows both, and starts a
  battle from a progress notify with 13 where a begin passes 6; the dump gives 6 and 13 one
  obfuscated name. `end_time` is in seconds on the server clock: the seal UI subtracts the
  client's server time in whole seconds and shows hours, minutes and seconds, so the unix seconds
  the server sends stand. Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and
  `cmd_item` with no number change; left out of the commit. Gap summary: 1238 of 1738 base
  commands have a 7.2 cmd id; 1133 base fields absent.
- [11-21-2026] (14:58:18) `feat/proto-v72-avatar-requests`, from the human answers of 2026-11-21,
  each with a golden test seen failing first. `StopReminderNotify`, `is_claim_all` and the
  reliquary pair were read from the 7.2 client into `overrides.json`; the avatar recommendation
  and Beyond pairs took the per-topic dump's values by name (client checked at 15:30:48):
  - `StopReminderNotify` is base command 1764 and v72 maps it to 4838 (human: map it now): the
    cmd id getter returns 4838 and the parser reads one uint32 on field 14. Its client handler
    shows the reminder by id through the same event as 5471's handler (4838 skips id 0), and no
    stop handler was found, so the 11-20-2026 (13:44:26) doubt stands; nothing sends it yet (053).
  - `AvatarExpeditionGetRewardReq.is_claim_all`, base 2, v72 4: the expedition view's two senders
    send the selected guid at 14 and set the bool at 4 to true and to false. v65, v66 and v70 pair
    it by name now.
  - 056's character screen requests return to base as new commands (1736 and 1737 stay
    reserved): `GetAvatarRecommendationReq` 1765 (9775, `avatar_id_list` 8) and
    `GetAvatarRecommendationRsp` 1766 (7342, `retcode` 10), both named by the per-topic dump;
    `GetReliquaryRecommendationReq` 1767 (4111, `avatar_id` 1, `element_type` 7) and
    `GetReliquaryRecommendationRsp` 1768 (9326, `retcode` 4, `avatar_id` 9, `element_type` 6),
    Open Shen names in `names.toml`. Their recommendation lists stay out of base.
  - 066's `GetBeyondPlayerInfoReq` 1769 (25656, `player_uid_list` 5, `reason` 11) and
    `GetBeyondPlayerInfoRsp` 1770 (22697, `reason` 2, `retcode` 10), from the per-topic dump; the
    `BeyondPlayerInfo` list stays out.
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1269 of 1768 base commands have a 7.2 cmd id;
    1138 base fields absent.
- [11-21-2026] (15:30:48) Review fixes on `feat/proto-v72-avatar-requests`: base names
  `AvatarExpeditionGetRewardRsp.retcode_list` (5000, was `unknown_01`) and v72 maps it to 23263
  field 5: the class's static constructor builds a repeated int32 codec for tag 0x2A beside its
  map (0x4A, 9) and item data list (0x72, 14), and the dump gives 5 the obfuscated name of
  `TakeAllForgeOutputRsp.retcode_list`. 056's claim-all lists each refusal in it. Golden test
  `v72_avatar_expedition_get_reward_rsp_reads_the_retcode_list_at_5`; the v72 in-game check is
  unticked. The 14:58:18 dump values are now checked in the 7.2 client and recorded in
  `overrides.json` with no change to `v72/proto/`: cmd id getters return 9775, 7342, 25656 and
  22697; the 9775 writer's repeated uint32 codec is tag 0x42 (8); 7342's parser reads its int32
  on 0x50 (10); the 25656 writer puts its repeated uint32 codec on 0x2A (5) and its uint32 on
  0x58 (11); 22697's parser reads 0x10 (2) and 0x50 (10). Open question 6 records the 4838
  doubt. Gap summary: 1137 base fields absent.
- [11-21-2026] (17:00:37) `fix/proto-v72-gacha-info-codex-read`, from static analysis of the 7.2 client; each
  mapping's evidence is in `overrides.json`, each with a golden test seen failing first.
  `GetGachaInfoReq` 1481 (empty; sent by the wish module) and `SetCodexPushtipsReadReq` 594
  with `type_id` 14 and `codex_id` 5 (its writer's tags; a logged request carried a tutorial
  codex id at 5). AstaPS's opcode table agrees on both ids. `ViewCodexRsp`'s lists at 12 and 3
  are `push_tips_reward_list` and `push_tips_read_list` in some order: the client's handler
  only checks that the two match, so they stay unmapped. Regenerating also reorders fields of
  `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number change; left out of the commits.
- [11-21-2026] (18:04:10) `feat/player-quest-tribal-chapters`, from static analysis of the 7.2
  client; evidence in `overrides.json` and `names.toml`, golden test
  `v72_tribal_chapter_notifies_take_27792_and_20150` seen failing first. Base gains Open Shen
  names: `TribalChapterDataNotify` (command 1771, v72 27792, `chapter_list` 1),
  `TribalChapterUpdateNotify` (1772, v72 20150, `chapter` 8), `TribalChapterInfo`
  (`tribal_chapter_id` 2, `start_time` 9, `state` 14) and `TribalChapterState` (the client's
  member names, 0 to 4). Both cmd ids were first seen only in the single-file export; the cmd id
  getters return them (`mov ax,6C90h`, `mov ax,4EB6h`). Field 2 is looked up by id in the
  client's `TribalQuestChapterExcelConfigData` table; `start_time` is a guessed name, nothing reads
  field 9. Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no
  number change; left out of the commits. Gap summary: 1273 of 1770 base commands have a 7.2 cmd
  id; 1137 base fields absent.
- [11-21-2026] (21:36:33) Camera looks recovered from the client (domain 1001 looked at the wrong
  rooms: the 7.2 body carried only `duration`). `BeginCameraSceneLookNotify` (7050): follow_pos 3,
  look_pos 4, other_params 12, blend_type 1543, is_allow_input 2, is_set_screen_xy 15,
  is_abs_follow_pos 2009, is_set_follow_pos 9, keep_rot_type 8, screen_y 10, custom_radius 13,
  disable_protect 705, screen_x 14, entity_id 1483, is_force 5, is_change_play_mode 6,
  is_recover_keep_current 7, is_force_walk 1, duration 11, blend_duration 1234, none masked.
  Read from the class's parser and its handler, which feeds the same look routine as
  `BaseActor.EnterSceneLookCameraByParam`, whose `EnterCameraLookParam` keeps the real names.
  `BeginCameraSceneLookWithTemplateNotify` (20452): look_pos 4, follow_pos 11 the same way.
  Its floats 5, 8 and 12 are mapped by the next entry; the two messages at 7 and 10 and the
  bools 3, 6 and 13 match base's `unknown_2`..`unknown_7` placeholders in count only and stay
  unmapped. `EndCameraSceneLookNotify` (29293) is empty in 7.2 too. Golden tests
  `v72_camera_scene_look_*`.
- [11-21-2026] (22:37:00) Review fix: the template look's floats are its timing. Base's
  `unknown_8`..`unknown_10` are renamed `duration`, `blend_duration` and `exit_duration` (5005 to
  5007, names.toml entries) and mapped at 5, 8 and 12 from client evidence: the parser reads tags
  0x2D, 0x45 and 0x65, and the handler passes them where `EnterCameraLookParam.duration`,
  `blendDuration` and `exitDuration` go (offsets 0x10, 0x44, 0x48 read back through the Lua
  getters), taking the camera template's own value for each when it is negative. 0 means an
  instant look with no input lock, so 053's builder now sends -1 for all three. v65, v66 and v70
  already name a template `duration`, which now pairs with base too. Golden test
  `v72_camera_scene_look_with_template_reads_its_timing_at_5_8_and_12`.
- [11-21-2026] (22:56:41) `fix/proto-v72-field-audit`: audit of the v72 numbering the server
  uses, for swapped or missing fields like `ResinChangeNotify` and `BeginCameraSceneLookNotify`
  had (human ruling of 11-21-2026: what only the dump or the single-file export gives is checked
  in the 7.2 client). "Used" means a command named in Rust outside the proto crate, plus every
  nested type such code names, 877 in all. Each 7.2 class was matched by cmd id and nested field
  type to the export, whose tag-to-offset pairs the client's parsers confirm; a swap can only hide
  among fields of one type, so each message is graded by its groups of same-typed fields.
  - Fixed, golden test seen failing first: `GetScenePointRsp` (28627) `unhide_point_list` 14 -> 9
    and `locked_point_list` at 14; `ScenePointUnlockNotify` (9454) `unhide_point_list` 10 -> 7
    and `locked_point_list` at 10. Both handlers pass the 9/7 list to the scene point hide setter
    with the flag clear (the 4/2 list with it set) and treat 14/10 as known but locked points.
    The server's unhidden points therefore reached the client as locked, and its locked points
    not at all.
  - Checked, no change: `GadgetStateNotify` (entity id 2, the handler's lookup key; state 3) and
    `ServerCondMeetQuestListUpdateNotify` (14 added to the met set, 15 removed).
  - Not read: `GetScenePointRsp`'s `group_unlimit_point_list` 2 (a per-point flag the handler
    passes on; meaning not settled) and `unlock_area_list` 11 (the handler never reads 11);
    fields 3, 5 and 10 are lists base leaves out. `ItemAddHintNotify`'s parser puts 6 and 9 in
    two lists; which one the hint shows was not followed.
  - Status of every used message (`overrides.json` holds the evidence for the first group):
  - client-checked: every mapped field has client evidence in `overrides.json` (77):
    `AddBackupAvatarTeamRsp`, `AddBlacklistReq`, `AskAddFriendReq`, `AssociateInferenceWordReq`,
    `AvatarChangeTraceEffectReq`, `AvatarChangeTraceEffectRsp`, `AvatarExpeditionCallBackReq`,
    `AvatarExpeditionGetRewardReq`, `AvatarGainTraceEffectNotify`, `AvatarPromoteReq`,
    `AvatarSkillUpgradeReq`, `AvatarUpgradeReq`, `AvatarWeaponSkinDataNotify`,
    `BeginCameraSceneLookNotify`, `BeginCameraSceneLookWithTemplateNotify`, `BuyResinRsp`,
    `CalcWeaponUpgradeReturnItemsReq`, `CancelCoopTaskReq`, `ChangeAvatarReq`, `ChangeGameTimeReq`,
    `DailyTaskFilterCityReq`, `DeleteFriendReq`, `DungeonEntryInfoReq`, `ExecuteGroupTriggerRsp`,
    `ForgeStartReq`, `GetActivityInfoReq`, `GetActivityInfoRsp`, `GetAreaExplorePointReq`,
    `GetAvatarRecommendationReq`, `GetAvatarRecommendationRsp`, `GetBeyondPlayerInfoReq`,
    `GetBeyondPlayerInfoRsp`, `GetFriendShowAvatarInfoReq`, `GetInvestigationMonsterReq`,
    `GetProfilePictureDataRsp`, `GetReliquaryRecommendationReq`, `GetReliquaryRecommendationRsp`,
    `GetShopReq`, `InterpretInferenceWordReq`, `JoinPlayerSceneReq`, `PathfindingEnterSceneReq`,
    `PlayerApplyEnterMpReq`, `PlayerApplyEnterMpResultReq`, `PlayerCompoundMaterialBoostReq`,
    `PlayerCookArgsReq`, `PlayerReportReq`, `QuestTransmitReq`, `ReliquaryUpgradeReq`,
    `RemoveBlacklistReq`, `ResinChangeNotify`, `SceneEntityDrownReq`, `SceneEntityDrownRsp`,
    `SceneKickPlayerReq`, `ServerCondMeetQuestListUpdateNotify`, `SetCodexPushtipsReadReq`,
    `SetCoopChapterViewedReq`, `SetOpenStateReq`, `SetPlayerHeadImageReq`, `SignInInfoRsp`,
    `SubmitInferenceWordReq`, `TakeAllForgeOutputRsp`, `TakeCompoundOutputReq`, `TakeCoopRewardReq`,
    `TakePlayerLevelRewardReq`, `ToTheMoonEnterSceneReq`, `ToTheMoonQueryPathReq`,
    `TowerAllDataReq`, `TowerEnterLevelReq`, `TribalChapterDataNotify`, `TribalChapterInfo`,
    `TribalChapterUpdateNotify`, `UnlockCoopChapterReq`, `UpdatePlayerShowAvatarListReq`,
    `WatcherChangeNotify`, `WeaponAwakenReq`, `WeaponSkinInfo`, `WeaponUpgradeReq`
  - unshuffled: numbering equals the official 3.4 numbering (and v66/v70 for later fields), no
    binary check (15):
    `AbilityAppliedAbility`, `AbilityAttachedModifier`, `AbilityGadgetInfo`,
    `AbilityMixinRecoverInfo`, `AbilitySyncStateInfo`, `EntityAuthorityInfo`, `GetBargainDataRsp`,
    `Quest`, `QuestUpdateQuestVarNotify`, `SceneAvatarInfo`, `SceneEntityInfo`, `SceneGadgetInfo`,
    `SceneMonsterInfo`, `SceneWeaponInfo`, `SocialShowAvatarInfo`
  - pinned: every group of same-typed fields is settled by client evidence, a 7.2 field name
    shared with a client-checked field, official numbering or elimination, and the shape check
    covers the rest; meaning not read in the binary (572):
    `AbilityInvocationsNotify`, `AbilityScalarValueEntry`, `AcceptCityReputationRequestRsp`,
    `AchievementAllDataNotify`, `AchievementUpdateNotify`, `ActivityBannerClearRsp`,
    `ActivityCondStateChangeNotify`, `ActivityInfoNotify`, `ActivityScheduleInfoNotify`,
    `ActivitySelectAvatarCardReq`, `ActivitySelectAvatarCardRsp`, `ActivityTakeWatcherRewardRsp`,
    `ActivityUpdateWatcherNotify`, `AddBlacklistRsp`, `AddFriendNotify`,
    `AddNoGachaAvatarCardTransferItem`, `AddQuestContentProgressRsp`, `AllMarkPointNotify`,
    `AllWidgetBackgroundActiveStateNotify`, `AranaraCollectionDataNotify`, `AranaraCollectionSuite`,
    `AskAddFriendNotify`, `AskAddFriendRsp`, `AssociateInferenceWordRsp`, `AvatarAddNotify`,
    `AvatarChangeCostumeNotify`, `AvatarChangeCostumeReq`, `AvatarChangeCostumeRsp`,
    `AvatarChangeWeaponSkinReq`, `AvatarChangeWeaponSkinRsp`, `AvatarDelNotify`,
    `AvatarDieAnimationEndReq`, `AvatarDieAnimationEndRsp`, `AvatarEquipAffixStartNotify`,
    `AvatarExpeditionAllDataRsp`, `AvatarExpeditionCallBackRsp`, `AvatarExpeditionDataNotify`,
    `AvatarExpeditionGetRewardRsp`, `AvatarExpeditionStartRsp`, `AvatarFetterDataNotify`,
    `AvatarFetterLevelRewardReq`, `AvatarFightPropNotify`, `AvatarFightPropUpdateNotify`,
    `AvatarFollowRouteNotify`, `AvatarGainCostumeNotify`, `AvatarPromoteGetRewardReq`,
    `AvatarPromoteRsp`, `AvatarPropNotify`, `AvatarSatiationDataNotify`, `AvatarSkillChangeNotify`,
    `AvatarSkillMaxChargeCountNotify`, `AvatarSkillUpgradeRsp`, `AvatarTeam`,
    `AvatarTeamAllDataNotify`, `AvatarTeamUpdateNotify`, `AvatarUpgradeRsp`, `BackMyWorldRsp`,
    `BargainOfferPriceRsp`, `BargainSnapshot`, `BargainStartNotify`, `BargainTerminateNotify`,
    `BatchBuyGoodsRsp`, `BattlePassAllDataNotify`, `BattlePassBuySuccNotify`,
    `BattlePassCurScheduleUpdateNotify`, `BattlePassMissionDelNotify`,
    `BattlePassMissionUpdateNotify`, `BattlePassRewardTakeOption`, `BlossomBriefInfoNotify`,
    `BonusActivityInfoRsp`, `BuyGoodsParam`, `BuyGoodsReq`, `BuyGoodsRsp`,
    `CalcWeaponUpgradeReturnItemsRsp`, `CanUseSkillNotify`, `CancelCityReputationRequestRsp`,
    `CancelCoopTaskRsp`, `CancelFinishParentQuestNotify`, `ChangeAvatarRsp`, `ChangeGameTimeRsp`,
    `ChangeMailStarNotify`, `ChangeMpTeamAvatarReq`, `ChangeMpTeamAvatarRsp`, `ChangeTeamNameReq`,
    `ChangeTeamNameRsp`, `ChangeWidgetBackgroundActiveStateReq`,
    `ChangeWidgetBackgroundActiveStateRsp`, `ChapterStateNotify`, `ChatInfo.SystemHint`,
    `CheckAddItemExceedLimitNotify`, `ChildQuest`, `ChooseCurAvatarTeamReq`,
    `ChooseCurAvatarTeamRsp`, `CityInfo`, `CityReputationDataNotify`, `CityReputationExploreInfo`,
    `CityReputationLevelupNotify`, `CityReputationQuestInfo`, `CityReputationRequestInfo`,
    `CityReputationRequestInfo.RequestInfo`, `CityReputationSimpleInfo`,
    `ClientCollectorDataNotify`, `ClientReconnectNotify`, `CodexTypeData`, `CombineDataNotify`,
    `CombineFormulaDataNotify`, `CompoundDataNotify`, `CompoundQueueData`, `CookDataNotify`,
    `CookRecipeData`, `CookRecipeDataNotify`, `CoopChapterUpdateNotify`, `CoopDataNotify`,
    `CoopProgressUpdateNotify`, `CutSceneBeginNotify`, `CutSceneEndNotify`, `CutSceneExtraParam`,
    `CutSceneFinishNotify`, `DailyTaskFilterCityRsp`, `DailyTaskProgressNotify`,
    `DailyTaskScoreRewardNotify`, `DailyTaskUnlockedCitiesNotify`, `DealAddFriendReq`,
    `DealAddFriendRsp`, `DelBackupAvatarTeamReq`, `DelBackupAvatarTeamRsp`, `DelMailRsp`,
    `DeleteFriendNotify`, `DeleteFriendRsp`, `DraftInviteResultNotify`, `DraftOwnerStartInviteReq`,
    `DraftTwiceConfirmResultNotify`, `DropHintNotify`, `DungeonWayPointActivateReq`,
    `DungeonWayPointActivateRsp`, `DungeonWayPointNotify`, `EnterSceneDoneReq`, `EnterSceneDoneRsp`,
    `EnterSceneReadyReq`, `EnterSceneReadyRsp`, `EnterTrialAvatarActivityDungeonRsp`,
    `EntityFightPropUpdateNotify`, `EntityPropNotify`, `EntityTagChangeNotify`,
    `ExecuteGadgetLuaRsp`, `FinishedParentQuestNotify`, `FinishedParentQuestUpdateNotify`,
    `FinishedTalkIdListNotify`, `FireworksLaunchDataNotify`, `FireworksLaunchParam`,
    `FireworksLaunchSchemeData`, `FireworksReformData`, `FireworksReformDataNotify`,
    `FireworksReformParam`, `FishCastRodReq`, `ForceDragAvatarNotify`, `ForgeDataNotify`,
    `ForgeFormulaDataNotify`, `ForgeGetQueueDataRsp`, `ForgeQueueDataNotify`,
    `ForgeQueueManipulateReq`, `ForgeQueueManipulateRsp`, `ForgeStartRsp`,
    `FurnitureCurModuleArrangeCountNotify`, `FurnitureMakeBeHelpedData`,
    `FurnitureMakeBeHelpedNotify`, `FurnitureMakeCancelRsp`, `FurnitureMakeRsp`,
    `FurnitureMakeSlot`, `FurnitureMakeStartRsp`, `GCGMatchInfo`, `GachaTransferItem`,
    `GachaUpInfo`, `GadgetStateNotify`, `GadgetTalkChangeNotify`, `GalleryStopNotify`,
    `GetActivityShopSheetInfoRsp`, `GetAllActivatedBargainDataRsp`, `GetAllMailResultNotify`,
    `GetAllUnlockNameCardRsp`, `GetAreaExplorePointRsp`, `GetBargainDataReq`,
    `GetBlossomBriefInfoListReq`, `GetBlossomBriefInfoListRsp`, `GetBonusActivityRewardRsp`,
    `GetChatEmojiCollectionRsp`, `GetCityHuntingOfferReq`, `GetCityReputationInfoReq`,
    `GetCityReputationInfoRsp`, `GetCityReputationMapInfoRsp`, `GetCompoundDataRsp`,
    `GetFriendShowAvatarInfoRsp`, `GetHomeExchangeWoodInfoRsp`,
    `GetHomeExchangeWoodInfoRsp.HomeExchangeWoodInfo`, `GetHuntingOfferRewardRsp`,
    `GetInvestigationMonsterRsp`, `GetMailItemRsp`, `GetMapAreaRsp`, `GetOnlinePlayerInfoRsp`,
    `GetOnlinePlayerListRsp`, `GetPlayerBlacklistRsp`, `GetPlayerMpModeAvailabilityRsp`,
    `GetPlayerSocialDetailReq`, `GetPlayerSocialDetailRsp`, `GetPushTipsRewardReq`,
    `GetPushTipsRewardRsp`, `GetRecentMpPlayerListRsp`, `GetSceneAreaReq`, `GetSceneAreaRsp`,
    `GetScenePointReq`, `GetShopRsp`, `GetShopmallDataRsp`, `GetSignInRewardRsp`, `GetUgcReq`,
    `GetUgcRsp`, `GetWidgetSlotRsp`, `GetWorldMpInfoRsp`, `GivingRecordChangeNotify`,
    `GivingRecordNotify`, `GroupSuiteNotify`, `GroupUnloadNotify`, `GuestPostEnterSceneNotify`,
    `HomeAllUnlockedBgmIdListNotify`, `HomeAvatarAllFinishRewardNotify`,
    `HomeAvatarRewardEventGetReq`, `HomeAvatarRewardEventGetRsp`, `HomeAvatarRewardEventNotify`,
    `HomeAvatarTalkFinishInfo`, `HomeAvatarTalkFinishInfoNotify`, `HomeAvatarTalkReq`,
    `HomeAvatarTalkRsp`, `HomeBasicInfoNotify`, `HomeChangeEditModeReq`, `HomeChangeEditModeRsp`,
    `HomeChangeModuleReq`, `HomeChangeModuleRsp`, `HomeChooseModuleReq`, `HomeChooseModuleRsp`,
    `HomeComfortInfoNotify`, `HomeEnterEditModeFinishRsp`, `HomeExchangeWoodRsp`,
    `HomeFurnitureCustomSuiteData`, `HomeFurnitureGroupData`, `HomeFurnitureSuiteData`,
    `HomeGetArrangementInfoRsp`, `HomeKickPlayerReq`, `HomeKickPlayerRsp`, `HomeLimitedShop`,
    `HomeLimitedShopBuyGoodsReq`, `HomeLimitedShopBuyGoodsRsp`, `HomeLimitedShopGoods`,
    `HomeLimitedShopGoodsListRsp`, `HomeLimitedShopInfoChangeNotify`, `HomeModuleSeenReq`,
    `HomeModuleSeenRsp`, `HomeModuleUnlockNotify`, `HomeNewUnlockedBgmIdListNotify`,
    `HomePictureFrameInfo`, `HomePictureFrameInfoNotify`, `HomePlantFieldNotify`,
    `HomePlantInfoNotify`, `HomePlantInfoRsp`, `HomePlantSubFieldData`, `HomePlantWeedRsp`,
    `HomePreChangeEditModeNotify`, `HomeSceneInitFinishRsp`, `HomeTransferRsp`,
    `HomeUpdateArrangementInfoReq`, `HomeUpdateArrangementInfoRsp`, `HomeUpdatePictureFrameInfoReq`,
    `HomeUpdatePictureFrameInfoRsp`, `HuntingFailNotify`, `HuntingGiveUpReq`, `HuntingGiveUpRsp`,
    `HuntingOfferData`, `HuntingRevealFinalNotify`, `HuntingStartNotify`, `HuntingSuccessNotify`,
    `InferencePageInfo`, `InferenceWordInfo`, `InterpretInferenceWordRsp`, `InvestigationMonster`,
    `InvestigationMonsterBasicInfo`, `ItemCdGroupTimeNotify`, `ItemHint`, `JoinPlayerFailNotify`,
    `JoinPlayerSceneRsp`, `LevelTagDataNotify`, `LevelupCityRsp`, `LuaEnvironmentEffectNotify`,
    `LunchBoxData`, `MPLevelEntityInfo`, `MailChangeNotify`, `MainCoopFailNotify`,
    `MainCoopUpdateNotify`, `MapAreaChangeNotify`, `MarkMapRsp`, `MarkNewNotify`,
    `MarkTargetInvestigationMonsterNotify`, `MatchPlayerInfo`, `MetNpcIdListNotify`,
    `MonsterPointArrayRouteUpdateNotify`, `MsgParam`, `OneoffGatherPointDetectorDataNotify`,
    `OpenBlossomCircleCampGuideNotify`, `OpenStateChangeNotify`, `OpenStateUpdateNotify`,
    `OrderFinishNotify`, `OtherPlayerEnterHomeNotify`, `ParentQuestInferenceDataNotify`,
    `PathfindingEnterSceneRsp`, `PersonalLineNewUnlockNotify`, `PersonalSceneJumpReq`,
    `PersonalSceneJumpRsp`, `PlatformChangeRouteNotify`, `PlatformStartRouteNotify`,
    `PlatformStopRouteNotify`, `PlayerApplyEnterMpResultNotify`, `PlayerApplyEnterMpResultRsp`,
    `PlayerApplyEnterMpRsp`, `PlayerCancelMatchReq`, `PlayerCancelMatchRsp`, `PlayerChatCDNotify`,
    `PlayerChatNotify`, `PlayerChatReq`, `PlayerChatRsp`, `PlayerCompoundMaterialBoostRsp`,
    `PlayerCompoundMaterialReq`, `PlayerCompoundMaterialRsp`, `PlayerConfirmMatchRsp`,
    `PlayerCookArgsRsp`, `PlayerDataNotify`, `PlayerEnterDungeonRsp`, `PlayerFishingDataNotify`,
    `PlayerGCGMatchConfirmNotify`, `PlayerGCGMatchDismissNotify`, `PlayerGameTimeNotify`,
    `PlayerGeneralMatchConfirmNotify`, `PlayerGeneralMatchDismissNotify`,
    `PlayerGetForceQuitBanInfoRsp`, `PlayerHomeCompInfoNotify`, `PlayerInvestigationAllInfoNotify`,
    `PlayerInvestigationNotify`, `PlayerInvestigationTargetNotify`, `PlayerLevelRewardUpdateNotify`,
    `PlayerLogoutReq`, `PlayerMatchAgreedResultNotify`, `PlayerMatchStopNotify`,
    `PlayerNicknameAuditDataNotify`, `PlayerNicknameNotify`, `PlayerPreEnterMpNotify`,
    `PlayerPropChangeReasonNotify`, `PlayerPropNotify`, `PlayerQuitDungeonReq`,
    `PlayerQuitDungeonRsp`, `PlayerQuitFromHomeNotify`, `PlayerQuitFromMpNotify`,
    `PlayerRechargeDataNotify`, `PlayerReportRsp`, `PlayerRoutineDataNotify`,
    `PlayerSetLanguageReq`, `PlayerSetLanguageRsp`, `PlayerSetPauseReq`, `PlayerSetPauseRsp`,
    `PlayerSignatureAuditDataNotify`, `PlayerSignatureNotify`, `PlayerStoreNotify`,
    `PlayerWorldLocationInfo`, `PlayerWorldSceneInfo`, `PlayerWorldSceneInfoListNotify`,
    `PostEnterSceneReq`, `PostEnterSceneRsp`, `PrivateChatNotify`, `PrivateChatReq`,
    `PrivateChatRsp`, `ProudSkillChangeNotify`, `ProudSkillExtraLevelNotify`, `PullPrivateChatRsp`,
    `PullRecentChatRsp`, `PushTipsAllDataNotify`, `PushTipsChangeNotify`, `PushTipsData`,
    `QueryCodexMonsterBeKilledNumReq`, `QueryCodexMonsterBeKilledNumRsp`, `QueryPathReq`,
    `QueryPathRsp`, `QuestCreateEntityReq`, `QuestCreateEntityRsp`, `QuestDelNotify`,
    `QuestDestroyEntityReq`, `QuestDestroyEntityRsp`, `QuestGlobalVar`, `QuestGlobalVarNotify`,
    `QuestListNotify`, `QuestListUpdateNotify`, `QuestProgressUpdateNotify`, `QuestTransmitRsp`,
    `QuestVarOp`, `QuickUseWidgetReq`, `ReadPrivateChatReq`, `ReadPrivateChatRsp`,
    `ReceivedTrialAvatarActivityRewardRsp`, `RechargeRsp`, `RedeemLegendaryKeyRsp`,
    `ReliquaryUpgradeRsp`, `RemoveBlacklistRsp`, `SaveMainCoopRsp`, `SaveUgcReq`, `SaveUgcRsp`,
    `SceneAreaUnlockNotify`, `SceneAvatarStaminaStepReq`, `SceneAvatarStaminaStepRsp`,
    `SceneDataNotify`, `SceneEntityAppearNotify`, `SceneEntityDisappearNotify`,
    `SceneEntityMoveNotify`, `SceneForceLockNotify`, `SceneForceUnlockNotify`, `SceneInitFinishReq`,
    `SceneInitFinishRsp`, `SceneKickPlayerNotify`, `SceneKickPlayerRsp`,
    `ScenePlayerBackgroundAvatarRefreshNotify`, `ScenePlayerInfo`, `ScenePlayerInfoNotify`,
    `ScenePlayerLocationNotify`, `ScenePlayerSoundNotify`, `ScenePointUnlockNotify`,
    `SceneTeamUpdateNotify`, `SceneTimeNotify`, `SceneTransToPointReq`, `SceneTransToPointRsp`,
    `SealBattleBeginNotify`, `SealBattleEndNotify`, `SelectWorktopOptionRsp`,
    `ServerAnnounceNotify`, `ServerDisconnectClientNotify`, `ServerTimeNotify`,
    `SetBattlePassViewedRsp`, `SetChatEmojiCollectionReq`, `SetChatEmojiCollectionRsp`,
    `SetCodexPushtipsReadRsp`, `SetCoopChapterViewedRsp`, `SetEquipLockStateReq`,
    `SetEquipLockStateRsp`, `SetFriendEnterHomeOptionReq`, `SetFriendEnterHomeOptionRsp`,
    `SetFriendRemarkNameReq`, `SetFriendRemarkNameRsp`, `SetNameCardReq`, `SetNameCardRsp`,
    `SetOpenStateRsp`, `SetPlayerBirthdayReq`, `SetPlayerBirthdayRsp`, `SetPlayerBornDataReq`,
    `SetPlayerBornDataRsp`, `SetPlayerHeadImageRsp`, `SetPlayerNameReq`, `SetPlayerNameRsp`,
    `SetPlayerPropReq`, `SetPlayerPropRsp`, `SetPlayerSignatureReq`, `SetPlayerSignatureRsp`,
    `SetUpAvatarTeamReq`, `SetUpAvatarTeamRsp`, `SetUpLunchBoxWidgetReq`, `SetUpLunchBoxWidgetRsp`,
    `SetWidgetSlotReq`, `SetWidgetSlotRsp`, `ShowClientGuideNotify`, `ShowClientTutorialNotify`,
    `ShowCommonTipsNotify`, `ShowMessageNotify`, `ShowTemplateReminderNotify`,
    `SkyCrystalDetectorData`, `SkyCrystalDetectorDataUpdateNotify`, `StartCoopPointReq`,
    `StartCoopPointRsp`, `StoreItemChangeNotify`, `StoreItemDelNotify`, `SubmitInferenceWordRsp`,
    `SyncScenePlayTeamEntityNotify`, `TakeAchievementGoalRewardReq`, `TakeAchievementGoalRewardRsp`,
    `TakeAchievementRewardReq`, `TakeAchievementRewardRsp`, `TakeBattlePassMissionPointRsp`,
    `TakeBattlePassRewardReq`, `TakeBattlePassRewardRsp`, `TakeCityReputationExploreRewardReq`,
    `TakeCityReputationExploreRewardRsp`, `TakeCityReputationLevelRewardReq`,
    `TakeCityReputationLevelRewardRsp`, `TakeCityReputationParentQuestReq`,
    `TakeCityReputationParentQuestRsp`, `TakeCompoundOutputRsp`, `TakeCoopRewardRsp`,
    `TakeFurnitureMakeRsp`, `TakeHuntingOfferRsp`, `TakeInvestigationRewardReq`,
    `TakeInvestigationRewardRsp`, `TakeInvestigationTargetRewardReq`,
    `TakeInvestigationTargetRewardRsp`, `TakePlayerLevelRewardRsp`, `TakeResinCardDailyRewardReq`,
    `TakeResinCardDailyRewardRsp`, `TakeoffEquipReq`, `TakeoffEquipRsp`, `TaskVar`, `TaskVarNotify`,
    `TeamEnterSceneInfo`, `TeamResonanceChangeNotify`, `ToTheMoonEnterSceneRsp`,
    `ToTheMoonQueryPathRsp`, `TowerBriefDataNotify`, `TowerBuffSelectReq`, `TowerBuffSelectRsp`,
    `TowerCurLevelRecordChangeNotify`, `TowerFightRecordPair`, `TowerFloorRecordChangeNotify`,
    `TowerGetFloorStarRewardReq`, `TowerGetFloorStarRewardRsp`, `TowerLevelEndNotify`,
    `TowerLevelRecord`, `TowerMonthlyCombatRecord`, `TowerMonthlyDetail`, `TowerRecordHandbookRsp`,
    `TowerSurrenderRsp`, `TowerTeam`, `TowerTeamSelectReq`, `TowerTeamSelectRsp`, `TryEnterHomeRsp`,
    `UgcNotify`, `UnfreezeGroupLimitNotify`, `UnionCmd`, `UnionCmdNotify`, `UnlockAvatarTalentReq`,
    `UnlockAvatarTalentRsp`, `UnlockCoopChapterRsp`, `UnlockNameCardNotify`, `UnlockTransPointReq`,
    `UnlockTransPointRsp`, `UnlockedFurnitureFormulaDataNotify`, `UnlockedFurnitureSuiteDataNotify`,
    `UpdatePlayerShowAvatarListRsp`, `UpdatePlayerShowNameCardListReq`,
    `UpdatePlayerShowNameCardListRsp`, `UseItemReq`, `ViewCodexReq`, `ViewCodexRsp`,
    `WatcherAllDataNotify`, `WeaponPromoteReq`, `WeaponPromoteRsp`, `WeaponUpgradeRsp`,
    `WearEquipReq`, `WearEquipRsp`, `WeatherWizardData`, `WidgetCoolDownData`, `WidgetDoBagReq`,
    `WidgetReportRsp`, `WidgetSlotChangeNotify`, `WorktopOptionNotify`, `WorldAllRoutineTypeNotify`,
    `WorldDataNotify`, `WorldOwnerBlossomBriefInfoNotify`, `WorldOwnerBlossomScheduleInfoNotify`,
    `WorldPlayerInfoNotify`, `WorldPlayerLocationNotify`, `WorldPlayerReviveRsp`,
    `WorldRoutineChangeNotify`, `WorldRoutineTypeCloseNotify`, `WorldRoutineTypeRefreshNotify`
  - unchecked: two or more fields of one type rest on dump or AstaPS labels only; no binary
    check (177):
    `AbilityAppliedModifier`, `AbilityInvokeEntry`, `AbilityInvokeEntryHead`, `Achievement`,
    `ActivityInfo`, `ActivityScheduleInfo`, `ActivityWatcherInfo`, `AddAranaraCollectionNotify`,
    `AddNoGachaAvatarCardNotify`, `AddQuestContentProgressReq`, `AdjustWorldLevelRsp`,
    `AllWidgetDataNotify`, `AnchorPointData`, `AnnounceData`, `AvatarDataNotify`,
    `AvatarEnterSceneInfo`, `AvatarEquipChangeNotify`, `AvatarExpeditionBasicInfo`,
    `AvatarExpeditionItemData`, `AvatarFetterLevelRewardRsp`, `AvatarLifeStateChangeNotify`,
    `AvatarPromoteGetRewardRsp`, `AvatarSatiationData`, `AvatarSkillDepotChangeNotify`,
    `AvatarUnlockTalentNotify`, `BattlePassCycle`, `BattlePassMission`, `BattlePassRewardTag`,
    `BattlePassSchedule`, `BlossomBriefInfo`, `BlossomScheduleInfo`, `CardProductRewardNotify`,
    `ChatInfo`, `CityReputationHuntInfo`, `CityReputationInfo`, `ClientCollectorData`,
    `ClientScriptEventNotify`, `CodexDataFullNotify`, `CodexDataUpdateNotify`, `CombineReq`,
    `CombineRsp`, `CoopChapter`, `DailyTaskDataNotify`, `DailyTaskInfo`, `DoGachaReq`, `DoGachaRsp`,
    `DraftGuestReplyInviteNotify`, `DraftGuestReplyTwiceConfirmNotify`, `DraftOwnerInviteNotify`,
    `DraftOwnerStartInviteRsp`, `DraftOwnerTwiceConfirmNotify`, `DungeonEntryInfo`,
    `DungeonEntryInfoRsp`, `EnterScenePeerNotify`, `EnterWorldAreaReq`, `EnterWorldAreaRsp`,
    `EntityFightPropChangeReasonNotify`, `ExecuteGadgetLuaReq`, `ExecuteGroupTriggerReq`,
    `FinishMainCoopReq`, `FinishMainCoopRsp`, `ForgeQueueData`, `FriendBrief`,
    `FurnitureMakeCancelReq`, `FurnitureMakeData`, `FurnitureMakeMakeInfo`, `GachaInfo`,
    `GachaItem`, `GachaWishRsp`, `GadgetInteractReq`, `GadgetInteractRsp`, `GalleryStartNotify`,
    `GeneralMatchInfo`, `GetAllMailRsp`, `GetAuthkeyReq`, `GetAuthkeyRsp`,
    `GetBattlePassProductRsp`, `GetCityHuntingOfferRsp`, `GetGachaInfoRsp`,
    `GetOnlinePlayerInfoReq`, `GetPlayerFriendListRsp`, `GetPlayerTokenReq`, `GetPlayerTokenRsp`,
    `GetScenePointRsp`, `GetSignInRewardReq`, `GivingRecord`, `HomeAnimalData`,
    `HomeAvatarRewardEventInfo`, `HomeBasicInfo`, `HomeBlockArrangementInfo`, `HomeBlockDotPattern`,
    `HomeBlockFieldData`, `HomeBlockSubFieldData`, `HomeFurnitureData`, `HomeLimitedShopInfo`,
    `HomeModuleComfortInfo`, `HomeNpcData`, `HomePlantFieldData`, `HomePlantWeedReq`,
    `HomeResource`, `HomeResourceNotify`, `HomeSceneArrangementInfo`, `HuntingOngoingNotify`,
    `HuntingPair`, `HuntingRevealClueNotify`, `Investigation`, `InvestigationMonsterInfo`,
    `InvestigationTarget`, `ItemAddHintNotify`, `ItemGivingRsp`, `LevelupCityReq`,
    `LifeStateChangeNotify`, `LockedPersonallineData`, `MainCoop`, `MarkMapReq`, `NpcTalkReq`,
    `NpcTalkRsp`, `OneoffGatherPointDetectorData`, `ParentQuest`, `PersonalLineAllDataRsp`,
    `PingReq`, `PingRsp`, `PlayerApplyEnterMpNotify`, `PlayerCookReq`, `PlayerCookRsp`,
    `PlayerEnterDungeonReq`, `PlayerEnterSceneInfoNotify`, `PlayerEnterSceneNotify`,
    `PlayerEyePointStateNotify`, `PlayerHomeCompInfo`, `PlayerLocationInfo`, `PlayerLoginReq`,
    `PlayerLoginRsp`, `PlayerMatchInfoNotify`, `PlayerMatchSuccNotify`, `PlayerRoutineInfo`,
    `PlayerStartMatchRsp`, `PlayerTimeNotify`, `ProductPriceTier`, `PullPrivateChatReq`,
    `PullRecentChatReq`, `QuestDestroyNpcReq`, `QuestDestroyNpcRsp`, `QuestUpdateQuestVarReq`,
    `QuestUpdateQuestVarRsp`, `SalesmanTakeRewardReq`, `SalesmanTakeRewardRsp`, `SaveMainCoopReq`,
    `SceneAreaWeatherNotify`, `SceneEntityAiInfo`, `SceneTeamAvatar`, `SealBattleProgressNotify`,
    `SelectWorktopOptionReq`, `Shop`, `ShopGoods`, `SocialDetail`, `StoreWeightLimitNotify`,
    `TowerAllDataRsp`, `TowerCurLevelRecord`, `TowerEnterLevelRsp`, `TowerFloorRecord`,
    `TowerLevelStarCondData`, `TowerLevelStarCondNotify`, `TowerMonthlyBrief`,
    `UnlockPersonalLineRsp`, `UseItemRsp`, `WatcherEventNotify`, `WeaponAwakenRsp`,
    `WeekendDjinnInfo`, `WidgetCoolDownNotify`, `WidgetCreateLocationInfo`, `WidgetReportReq`,
    `WidgetSlotData`, `WorldOwnerDailyTaskNotify`, `WorldPlayerDieNotify`, `WorldRoutineInfo`,
    `WorldRoutineTypeInfo`
  - empty: no fields mapped (36):
    `AbilityInvocationFixedNotify`, `AddBackupAvatarTeamReq`, `AnchorPointDataNotify`,
    `AvatarExpeditionAllDataReq`, `AvatarExpeditionStartReq`, `BackMyWorldReq`, `BuyResinReq`,
    `ClientNewMailNotify`, `CloseCommonTipsNotify`, `DoSetPlayerBornDataNotify`,
    `ForgeGetQueueDataReq`, `FurnitureMakeFinishNotify`, `GetAllActivatedBargainDataReq`,
    `GetAllUnlockNameCardReq`, `GetChatEmojiCollectionReq`, `GetCityReputationMapInfoReq`,
    `GetCompoundDataReq`, `GetGachaInfoReq`, `GetHomeExchangeWoodInfoReq`, `GetMapAreaReq`,
    `GetOnlinePlayerListReq`, `GetPlayerBlacklistReq`, `GetPlayerFriendListReq`,
    `GetPlayerMpModeAvailabilityReq`, `GetProfilePictureDataReq`, `GetRecentMpPlayerListReq`,
    `GetShopmallDataReq`, `GetWidgetQuickSlotListReq`, `GetWidgetSlotReq`, `GetWorldMpInfoReq`,
    `PersonalLineAllDataReq`, `SignInInfoReq`, `TakeAllForgeOutputReq`, `TowerRecordHandbookReq`,
    `TowerSurrenderReq`, `WorldPlayerReviveReq`
  - Next pass, unchecked messages a player meets first: `PlayerEnterSceneNotify` (`pos` 14,
    `prev_pos` 15), `SceneTeamAvatar` and `AvatarEnterSceneInfo` (the ability info pairs),
    `AvatarDataNotify` (the owned lists), `ItemAddHintNotify`, `LifeStateChangeNotify`,
    `ParentQuest`, `QuestUpdateQuestVarNotify`, `ChatInfo`, `GetPlayerFriendListRsp`, `ShopGoods`,
    `GadgetInteractReq`/`Rsp`, `SelectWorktopOptionReq`/`Rsp`, `NpcTalkReq`/`Rsp`, `PingRsp`,
    `PlayerTimeNotify`, `DungeonEntryInfo`. A cmd id's immediate finds the module's packet switch,
    and the handler shows each offset's use.
- [11-21-2026] (23:39:01) `fix/proto-v72-field-audit-2`, the next pass over the 11-21-2026
  (22:56:41) list, player-facing messages first, all from static analysis of the 7.2 client.
  - Rechecked first: the `GetScenePointRsp` and `ScenePointUnlockNotify` fix holds. Their
    parsers read 9 and 7 into the lists both handlers pass to the scene point hide setter with
    the flag clear, and 14 and 10 into lists only registered as known but locked points.
  - How a field was settled, besides the parser where it decompiles: a client-sent class's
    writer emits each tag from its offset; where the parser is virtualized, the static
    constructor builds each list codec with its tag and the size calc pairs it with an offset;
    a field's handler use (a table lookup, an enum argument, a state switch, the setter another
    checked field goes to); the v70 mask constants a consumer unmasks with; and the 7.2 field
    name, which is the same in every class for one real name.
  - Fixed, golden test seen failing first: `SceneTeamAvatar` `avatar_ability_info` 6 -> 8 and
    `weapon_ability_info` 8 -> 6; `AvatarEnterSceneInfo` `avatar_ability_info` 5 -> 8 and
    `weapon_ability_info` 8 -> 5. Both handlers install 8 on the avatar entity and the other on
    the weapon entity they look up by the weapon guid, so the server's avatar abilities reached
    the client's weapon slot. Golden tests `v72_scene_team_avatar_takes_the_avatar_abilities_*`
    and `v72_avatar_enter_scene_info_takes_the_avatar_abilities_*`.
  - Now client-checked, no change, pinned in `overrides.json`: `PlayerEnterSceneNotify` (the
    Vector at 14 pairs with the scene id, 15 with `prev_scene_id`; 1, 2, 10 and 1583 by their
    v70 masks; the parser is virtualized, so 14 and 15 sit at their offsets by the class's field
    table), `PlayerEnterSceneInfoNotify`, `ItemAddHintNotify` (the popup reads 9 only),
    `GetPlayerFriendListRsp`, `GadgetInteractReq`, `GadgetInteractRsp`, `NpcTalkRsp`,
    `PlayerTimeNotify`, `AvatarDataNotify` (each owned list goes to the set its gain notify adds
    to), `AvatarEquipChangeNotify`, `AvatarUnlockTalentNotify`, `QuestUpdateQuestVarReq`,
    `QuestUpdateQuestVarRsp`; with the fix, `AvatarEnterSceneInfo` too.
  - Partly checked: `SceneTeamAvatar` (5, 3 and 9 checked; 549 and 15 are only read together,
    and the server sends both as the current avatar flag; 2 not settled), `ParentQuest` (1, 5, 8
    and 14 checked; `is_random` 13 not, the server leaves it unset), `LifeStateChangeNotify` and
    `AvatarLifeStateChangeNotify` (life state and killer checked; `move_reliable_seq` not),
    `ChatInfo` (`time` 2 and `to_uid` 6 checked; `sequence` is 15 or 4), `GetScenePointRsp`
    (`group_unlimit_point_list` 2, as before), `PingRsp` (the client never reads its fields).
  - Still unchecked (156): `AbilityAppliedModifier`, `AbilityInvokeEntry`,
    `AbilityInvokeEntryHead`, `Achievement`, `ActivityInfo`, `ActivityScheduleInfo`,
    `ActivityWatcherInfo`, `AddAranaraCollectionNotify`, `AddNoGachaAvatarCardNotify`,
    `AddQuestContentProgressReq`, `AdjustWorldLevelRsp`, `AllWidgetDataNotify`,
    `AnchorPointData`, `AnnounceData`, `AvatarExpeditionBasicInfo`, `AvatarExpeditionItemData`,
    `AvatarFetterLevelRewardRsp`, `AvatarPromoteGetRewardRsp`, `AvatarSatiationData`,
    `AvatarSkillDepotChangeNotify`, `BattlePassCycle`, `BattlePassMission`,
    `BattlePassRewardTag`, `BattlePassSchedule`, `BlossomBriefInfo`, `BlossomScheduleInfo`,
    `CardProductRewardNotify`, `CityReputationHuntInfo`, `CityReputationInfo`,
    `ClientCollectorData`, `ClientScriptEventNotify`, `CodexDataFullNotify`,
    `CodexDataUpdateNotify`, `CombineReq`, `CombineRsp`, `CoopChapter`, `DailyTaskDataNotify`,
    `DailyTaskInfo`, `DoGachaReq`, `DoGachaRsp`, `DraftGuestReplyInviteNotify`,
    `DraftGuestReplyTwiceConfirmNotify`, `DraftOwnerInviteNotify`, `DraftOwnerStartInviteRsp`,
    `DraftOwnerTwiceConfirmNotify`, `DungeonEntryInfo`, `DungeonEntryInfoRsp`,
    `EnterScenePeerNotify`, `EnterWorldAreaReq`, `EnterWorldAreaRsp`,
    `EntityFightPropChangeReasonNotify`, `ExecuteGadgetLuaReq`, `ExecuteGroupTriggerReq`,
    `FinishMainCoopReq`, `FinishMainCoopRsp`, `ForgeQueueData`, `FriendBrief`,
    `FurnitureMakeCancelReq`, `FurnitureMakeData`, `FurnitureMakeMakeInfo`, `GachaInfo`,
    `GachaItem`, `GachaWishRsp`, `GalleryStartNotify`, `GeneralMatchInfo`, `GetAllMailRsp`,
    `GetAuthkeyReq`, `GetAuthkeyRsp`, `GetBattlePassProductRsp`, `GetCityHuntingOfferRsp`,
    `GetGachaInfoRsp`, `GetOnlinePlayerInfoReq`, `GetPlayerTokenReq`, `GetPlayerTokenRsp`,
    `GetSignInRewardReq`, `GivingRecord`, `HomeAnimalData`, `HomeAvatarRewardEventInfo`,
    `HomeBasicInfo`, `HomeBlockArrangementInfo`, `HomeBlockDotPattern`, `HomeBlockFieldData`,
    `HomeBlockSubFieldData`, `HomeFurnitureData`, `HomeLimitedShopInfo`,
    `HomeModuleComfortInfo`, `HomeNpcData`, `HomePlantFieldData`, `HomePlantWeedReq`,
    `HomeResource`, `HomeResourceNotify`, `HomeSceneArrangementInfo`, `HuntingOngoingNotify`,
    `HuntingPair`, `HuntingRevealClueNotify`, `Investigation`, `InvestigationMonsterInfo`,
    `InvestigationTarget`, `ItemGivingRsp`, `LevelupCityReq`, `LockedPersonallineData`,
    `MainCoop`, `MarkMapReq`, `NpcTalkReq`, `OneoffGatherPointDetectorData`,
    `PersonalLineAllDataRsp`, `PingReq`, `PlayerApplyEnterMpNotify`, `PlayerCookReq`,
    `PlayerCookRsp`, `PlayerEnterDungeonReq`, `PlayerEyePointStateNotify`,
    `PlayerHomeCompInfo`, `PlayerLocationInfo`, `PlayerLoginReq`, `PlayerLoginRsp`,
    `PlayerMatchInfoNotify`, `PlayerMatchSuccNotify`, `PlayerRoutineInfo`,
    `PlayerStartMatchRsp`, `ProductPriceTier`, `PullPrivateChatReq`, `PullRecentChatReq`,
    `QuestDestroyNpcReq`, `QuestDestroyNpcRsp`, `SalesmanTakeRewardReq`,
    `SalesmanTakeRewardRsp`, `SaveMainCoopReq`, `SceneAreaWeatherNotify`, `SceneEntityAiInfo`,
    `SealBattleProgressNotify`, `SelectWorktopOptionReq`, `Shop`, `ShopGoods`, `SocialDetail`,
    `StoreWeightLimitNotify`, `TowerAllDataRsp`, `TowerCurLevelRecord`, `TowerEnterLevelRsp`,
    `TowerFloorRecord`, `TowerLevelStarCondData`, `TowerLevelStarCondNotify`,
    `TowerMonthlyBrief`, `UnlockPersonalLineRsp`, `UseItemRsp`, `WatcherEventNotify`,
    `WeaponAwakenRsp`, `WeekendDjinnInfo`, `WidgetCoolDownNotify`, `WidgetCreateLocationInfo`,
    `WidgetReportReq`, `WidgetSlotData`, `WorldOwnerDailyTaskNotify`, `WorldPlayerDieNotify`,
    `WorldRoutineInfo`, `WorldRoutineTypeInfo`
  - Next pass: `ShopGoods` (twenty uint32s; needs the shop view), `EnterScenePeerNotify`,
    `AvatarSkillDepotChangeNotify`, `NpcTalkReq`, `SelectWorktopOptionReq`,
    `PlayerEnterDungeonReq`, `DungeonEntryInfoRsp`, `SceneEntityAiInfo`, and the login pair,
    whose strings only login exercises.
    A client-sent class's writer settles its whole numbering at once.
- [11-22-2026] (00:05:12) `feat/proto-v72-home-entry`, from static analysis of the 7.2 client;
  evidence in `overrides.json`, golden tests seen failing first. `TryEnterHomeReq` 1084 (`mov
  ax,43Ch`): `target_uid` 10 and `target_point` 8 from the sender's arguments; its two bools at 2
  and 14 are `is_transfer_to_main_house` and `is_transfer_to_safe_point` in some order (every caller
  seen passes both false, or one true from twin methods with no context), so they stay unmapped.
  `HomeSceneJumpReq` 25477 (`mov ax,6385h`) with `is_enter_room_scene` 9, set by one home module
  sender and cleared by its twin. AstaPS's opcode table agrees on both ids. Gap summary: 1278 of
  1772 base commands have a 7.2 cmd id.
- [11-22-2026] (00:32:20) `SceneMonsterInfo`, checked in the 7.2 client for the monster
  placeholder name (`fix/game-monster-title-name`, 049); no change. The writer emits tags 1 to 22
  (no 18) and 50/51, each from one offset; the static constructor builds the weapon list codec
  with tag 34, the affix list with packed tag 0x32 and the summon tag map with tag 82. The monster
  appear handler (entity info oneof case 11) copies 1, 2, 3, 7, 13, 14, 15, 16 and 19 into the
  client's monster record beside the fish oneof. Not read further: which of the uint32s at 15
  and 16 the nameplate takes as title and which as special name; the server sent 0 for both, so
  the fault was the server's (049), not the numbering.
- [11-22-2026] (11:10:40) `fix/proto-v72-home-basic-info`, from static analysis of the 7.2 client
  for 075's realm choice. `HomeBasicInfo`: the writer emits 1, 2, 3, 5, 9, 10, 12, 13 and 15; the
  home module's "has a home" getter is `cur_module_id != 0` at the uint32 written with tag 0x18
  (field 3), whose value also keys the realm table lookups; the `HomeBasicInfoNotify` handler
  compares the uint32 at tag 0x68 (field 13) with the local uid, so 13 is `home_owner_uid`; the
  level-up check reads tag 0x50 (10, `level`) and the room scene getter tag 0x78 (15,
  `cur_room_scene_id`). AstaPS's labels on 3 and 13 were swapped. `PlayerHomeCompInfo`: the
  `PlayerHomeCompInfoNotify` handler filters field 2 by the realm row's free flag into the free
  realm list (`unlocked_module_id_list`) and copies field 15 into the list the level reward check
  reads (`levelup_reward_got_level_list`), again swapped by AstaPS; 13 is the seen list, 14 the
  friend option. Checked, no change: `HomeChooseModuleReq` 8792 (`module_id` written with tag
  0x18), `HomeChooseModuleRsp` 3766 (`module_id` 1, signed `retcode` 3), `TryEnterHomeRsp`
  (`param_list` 4, signed `retcode` 7, `target_uid` 11). Golden tests seen failing first.
- [11-22-2026] (12:06:56) `feat/player-core-destroy-material`, for 055's destroy: `DestroyMaterialRsp`
  (20672, `item_id_list` 10, `item_count_list` 9, `retcode` 12), first given by the dump alone,
  checked in the 7.2 client. The item module routes 20672 to a handler that builds its reward
  entries with the 10 value where `TakeAllForgeOutputRsp`'s handler puts an `ItemHint`'s item id
  and the 9 value where it puts the count; AstaPS agrees. Evidence in `overrides.json`, which
  leaves the generated files unchanged; golden test
  `v72_destroy_material_rsp_lists_the_ids_at_10_and_the_counts_at_9`.
- [11-22-2026] (16:17:33) `fix/proto-v72-tower-all-data`, from static analysis of the 7.2 client
  after a live fault (the Abyss start showed floor open times as a skip floor reward of Stella
  Fortunas, and the blessing panel 0 days to the reset). The 7.2 `TowerAllDataRsp` handler stores
  its fields in the order the 6.7 client's handler does, which names each one, and the parser
  gives each tag's slot; evidence in `overrides.json`, golden tests seen failing first.
  - `TowerAllDataRsp` (5207): `floor_open_time_map` 3 -> 2 (the map a floor id lookup subtracts
    the server time from), `skip_floor_granted_reward_item_map` 2 -> 3,
    `next_schedule_change_time` 257 -> 5 and `schedule_start_time` 5 -> 257 (AstaPS swaps both
    pairs). Newly mapped: `skip_to_floor_index` 1, `commemorative_reward_id` 15,
    `valid_tower_record_num` 12. Checked, no change: `cur_level_record` 8,
    `tower_floor_record_list` 14, `monthly_brief` 11, `last_schedule_monthly_brief` 1725,
    `is_finished_entrance_floor` 7, `is_first_interact` 10, `tower_schedule_id` 6, `retcode` 9,
    `skip_floor_state` 662.
  - `TowerBriefDataNotify` (8853): `schedule_start_time` 7 -> 4 and `next_schedule_change_time`
    4 -> 7. The 11-19 (23:12:50) entry matched them to the response by their shared 7.2 field
    names, which still holds; the response's own pair was the swapped one.
  - Still unmapped: `daily_floor_id` and `daily_level_index` are 4 and 13 in some order; neither
    handler reads them (the 23:12:50 entry's reasons stand).
- [11-22-2026] (16:42:03) `fix/proto-v72-match-requests`, the 7.2 ids of the match and dungeon
  candidate team requests (071, 050), from static analysis of the 7.2 client; evidence in
  `overrides.json`, golden tests seen failing first. Each class is named by its cmd id getter, by
  its sender in the module that handles the matching responses, whose signature and callers match
  the 6.7 client's sender of the named class, and by field names it shares with mapped messages;
  fields come from the writers' tags and the list codecs' tags.
  - `PlayerStartMatchReq` 20106 (AstaPS agrees): `match_param_list` 10 (packed), `match_id` 11,
    `match_type` 12, `mp_play_id` 1, `dungeon_id` 4. `mechanicus_difficult_level` has no 7.2
    field; a message at 832 that base lacks stays unmapped.
  - `PlayerConfirmMatchReq` 8928: `match_type` 4, `is_agreed` 10. The match succeed handler and
    the confirm dialog send it. A twin class, 3994, with the same two fields is sent instead
    while another play mode's flag is set, and an unmapped twin of `PlayerConfirmMatchRsp`,
    20355, answers it; neither enters base.
  - Candidate team: `DungeonCandidateTeamInviteReq` 28226 (`player_uids` 15, packed),
    `DungeonCandidateTeamKickReq` 6833 (`player_uid` 5), `DungeonCandidateTeamLeaveReq` 3442
    (empty), `DungeonCandidateTeamReplyInviteReq` 8475 (`is_accept` 6),
    `DungeonCandidateTeamChangeAvatarReq` 5316 (`avatar_guid_list` 2, packed),
    `DungeonCandidateTeamSetChangingAvatarReq` 1274 (`is_changing_avatar` 15).
  - Unrecovered, client recovery: `PlayerGetForceQuitBanInfoReq`. The 6.7 client sends it from
    a no-argument method of the match module. Of the 7.2 module's unmapped no-argument empty
    requests, 26756 and 375 match the 6.7 module's other two by their callers, and 28289 is sent
    by the `PlayerGetForceQuitBanInfoRsp` handler once no ban is left, so it is the request that
    follows. That leaves 3385 and 7857, which the static callers do not separate. A gate trace of
    opening a domain's co-op matching settles it.
  - Gap summary: 1286 of 1772 base commands have a 7.2 cmd id; 1117 base fields absent.
- [11-22-2026] (17:40:46) `fix/proto-v72-avatar-extra-level`, from static analysis of the 7.2
  client; settles open question 3: no `AvatarInfo` field carries the extra level state.
  - The client's extra level check (the enhance page's choice between the extra level panel and
    the max level panel) reads only the avatar's `PROP_LEVEL` and `PROP_BREAK_LEVEL`: the break
    level's promote row must exist with no row above it, its `unlockMaxLevel` must be at or below
    the level, and `AvatarExtraLevelExcelConfigData` must hold a row keyed by that level. The
    panel then looks its cost row up by `PROP_LEVEL`; at 100 no row matches and the max level
    panel shows.
  - The `AvatarDataNotify` handler's per avatar copy hands 29 to the special state setter (batch
    4) and stores 30 on a field whose other writer packs an animator state as `id << 2 | index`
    and syncs it to the avatar's entity in a two-field message (`entity_id` 5, the value at 7);
    37 is a `SceneWeaponInfo` list and 38 a uint32 list the copy matches against per avatar config
    rows. None is a tier or a max level, so AstaPS's tier at 29 and max level at 30 misread both.
  - `AvatarExtraLevelUpgradeRsp`'s handler shows the retcode's error when it is not zero, else
    only fires the client's `AvatarExtraLevelUpNotify` event with the guid, `cur_level` and
    `old_level`; the level itself reaches the client by `AvatarPropNotify`.
  - The client's action reason enum holds `ActionReasonAvatarExtraLevelUpgrade` 1214 beside
    `ActionReasonReissueAvatarExtraLevelMaterial` 1213. Base's shared `ActionReasonType` gains
    `AVATAR_EXTRA_LEVEL_UPGRADE` 1214, lock blessed, for 056's cost.
- [11-22-2026] (18:32:08) `fix/proto-v72-widget-ids`, the widget requests 072 handles, from
  static analysis of the 7.2 client; evidence in `overrides.json`, golden tests
  `v72_get_widget_quick_slot_list_rsp_*`, `v72_set_widget_quick_slot_list_*` and
  `v72_anchor_point_op_*`. The per-topic dump lacks all four classes; the single-file export
  gives the same values, each read in the client here.
  - `GetWidgetQuickSlotListRsp` 9610 (`mov ax,258Ah`): material list 3 (parser tags 0x18 and
    0x1A), `retcode` 1, base's `EHHHNEBOJIL` 14. The widget manager's handler shows the retcode's
    error, else hands the list and the uint32 to the quick-use module that sends 6949.
  - `SetWidgetQuickSlotListReq` 7927 (`mov ax,1EF7h`): the manager's sender copies at most four
    material ids into the list, whose codec the static constructor builds with tag 0x1A (3), and
    its int argument into the uint32 the writer emits at 9.
  - `SetWidgetQuickSlotListRsp` 29311 (`mov ax,727Fh`), agent pick so 7927 gets its answer: list
    11, `retcode` 2, `EHHHNEBOJIL` 12, read by a handler that does what the 9610 one does.
  - `AnchorPointOpReq` 27029 (`mov ax,6995h`): the anchor point module, which handles
    `AnchorPointOpRsp`, sends it from two methods taking an anchor id, one setting the op to 1 and
    the other to 2; the writer emits the op at 2 and the id at 15. `AnchorPointOpRsp` (3964) now
    maps the op at 12 and the id at 9 (agent pick): its handler drops the anchor from the module's
    map when the op is 2.
  - AstaPS's opcode table agrees on 9610, 7927 and 27029 and has no 7.2 id for 29311. The base
    name `EHHHNEBOJIL` stays; 7.2 gives that uint32 one obfuscated name in all three classes.
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1290 of 1772 base commands have a 7.2 cmd id;
    1112 base fields absent.
- [11-22-2026] (18:36:31) `fix/proto-v72-reputation-hunting`, the 7.2 ids of 069's reputation
  request and bounty requests and the `BlossomChestInfo` numbering, from static analysis of the
  7.2 client; evidence in `overrides.json`, golden tests written before the regeneration. Each
  request is one of exactly two 7.2 classes holding just the fields of its mapped response under
  their 7.2 field names; its cmd id getter gives the id, the city module's senders tell the two
  apart, and the writers' tags give the fields. AstaPS has no 7.2 id for any of them.
  - `AcceptCityReputationRequestReq` 2948 (`request_id` 15, `city_id` 4): its sender first checks
    two counts of the stored `CityReputationInfo` against a limit read by the city's level.
    `CancelCityReputationRequestReq` 22728 (`request_id` 11, `city_id` 15): its sender sends with
    no check.
  - `TakeHuntingOfferReq` 22553 (`hunting_pair` 4, `city_id` 1): while the module holds an
    ongoing pair (the `GetCityHuntingOfferRsp` handler's copy of `ongoing_hunting_pair`), its
    sender asks for confirmation and the dialog sends it. `GetHuntingOfferRewardReq` 25097
    (`hunting_pair` 6, `city_id` 7): sent straight away.
  - `BlossomChestInfo` keeps the shared numbering in 7.2, so it stays shared: the writer emits
    `resin` 1, `dead_time` 4, `blossom_refresh_type` 5 and `refresh_id` 6, and its two list
    codecs carry tags 0x12 (2) and 0x1A (3). The list at 2 carries the field name of
    `BossChestActivateNotify`'s only list, `qualify_uid_list`, so 3 is `remain_uid_list`;
    `resin` and `dead_time` share their field names with `BossChestInfo`, `refresh_id` with
    `HuntingPair`, and `blossom_refresh_type` is the class's own. The dump has no counterpart, so
    open question 2's comparison of this one type is now made from the client.
  - Gap summary: 1290 of 1772 base commands have a 7.2 cmd id; 1114 base fields absent.
- [11-23-2026] (04:08:59) For 074 (M8), under "Base gaps": `GCGStartChallengeByCheckRewardReq`
  becomes base command 1775, lock blessed. Not mapped in v72: none of the dump's per-topic files
  holds the message (its obfuscated class has no name translation, so the sort leaves it out);
  its 834 and field numbers are the single-file export's, which Inputs 1 rules out until verified
  from the client. Regenerating changes only the known field order of `cmd_dungeon`, `cmd_fight`
  and `cmd_item`, left out. Gap summary: 1294 of 1773 base commands have a 7.2 cmd id; 1112 base
  fields absent.
- [11-23-2026] (05:00:48) Base gap for 059 (`feat/player-quest-video-keys`):
  `GetParentQuestVideoKeyReq` gets stable command 1776 so `open-shen-player-quest` can answer it.
  Neither it nor `GetParentQuestVideoKeyRsp` has a 7.2 cmd id (7.0 numbered the response 28560),
  and 7.2's `ParentQuest` maps no `video_key`: client recovery, open.
- [11-23-2026] (05:17:01) `fix/proto-v72-client-recovered-ids`, client recovery batch from static
  analysis of the 7.2 client (input 7); evidence in `overrides.json`, golden tests in
  `v72/tests/golden.rs`. Mapped: `GCGStartChallengeByCheckRewardReq` 834 and its reply's two
  exceeded lists, `GCGSettleNotify` 2722 (five fields), `GachaWishReq` 24302, `GachaOpenWishNotify`
  6518, `GachaInfo.is_new_wish` at 1859 instead of AstaPS's 514, `GetParentQuestVideoKeyRsp` 9768
  (`parent_quest_id` 5, `retcode` 14) and, after base gave it command 1776,
  `GetParentQuestVideoKeyReq` 2974 (`parent_quest_id` 2). The existing `GCGStartChallengeReq`
  evidence was reworded from the client; its numbers are unchanged.
  - 7.2's reply has no uint64 `video_key`: it carries two strings (3 and 4) the client stores per
    parent quest, the same pair `ParentQuest` fills from its unnamed strings 773 and 395, and it
    asks with 2974 only when it has no pair yet. What the strings hold was not recovered, so they
    stay unmapped.
  - Not recovered or not mappable: `ChannelerSlabStageActiveChallengeIndexNotify` (no 7.2 cmd id),
    `BattlePassSetRewardPlanReq` 25062 and its reply 3808 (no base messages; 064), the Escoffier
    cook request (068), the meanings of the reward plan option's 7 and 3 (064). The vehicle type
    codes went to 048.
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1301 of 1774 base commands have a 7.2 cmd id; 1114
    base fields absent.
- [11-23-2026] (05:42:19) M6 exit run gaps, as overrides: `GetAllMailNotify` 8992 with
  `is_collected` at 1 and `PlayerForceExitReq` 22134 (empty), both runtime reads of packets the
  gate could not decode, each matching the 7.2 dump's message of that id; `GetAllMailResultNotify`
  `total_page_count` at 4 and `page_index` at 14 from the 7.2 dump's field offsets, laid out as
  the 7.0 dump's message Starlight V70 names. Golden tests for all three. Still unmapped, as
  client recovery in 065: `ClientNewMailNotify`'s counts and the 7.2 ids of `GetMailItemReq`,
  `DelMailReq` and `ReadMailNotify`. Regenerating also reorders `cmd_dungeon`, `cmd_fight` and
  `cmd_item`, left out. Gap summary, with the client-recovered ids that landed first: 1303 of
  1774 base commands have a 7.2 cmd id; 1112 base fields absent.
- [11-23-2026] (06:27:23) `fix/proto-v72-client-recovered-ids-2`, client recovery batch 2 from static analysis of the 7.2
  client (input 7); evidence in `overrides.json`, golden tests
  `v72_mailbox_requests_carry_their_mail_ids_at_15_7_and_6` and
  `v72_client_new_mail_notify_sends_only_the_red_dot_flag_at_7`.
  - Mapped: `GetMailItemReq` 29775 (`mail_id_list` 15), `DelMailReq` 24171 (7) and
    `ReadMailNotify` 6678 (6), told apart by their senders in the mail module: Claim All sends 6678
    with the unread mails it marks read and 29775 with every mail holding unclaimed attachments;
    Delete Read sends 24171 with the read mails that have nothing left to claim.
    `ClientNewMailNotify`'s bool at 7 maps to base's `AABECKMMEAC` (065).
  - `ClientNewMailNotify`'s uint32s at 13 and 14 stay unmapped: the client's 1412 handler stores
    only the bool and nothing else reads the message, so which is `not_read_num` and which
    `not_got_attachment_num` cannot be told from the client.
  - Found, not mappable: the Escoffier cook request is 2787 with no field (068; base has no
    message for it). `GetParentQuestVideoKeyRsp`'s strings 3 and 4 and `ParentQuest`'s 773 and 395
    carry the video key as text where base has a uint64 `video_key` (059). 7.2's
    `SceneGalleryEffigyChallengeV2Info` holds five uint32s at 1 to 5 whose meanings were not
    recovered (051).
  - Not recovered: `CharAmusementSettleNotify`'s cmd id (062) and the widget `$type` classes (072).
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1306 of 1774 base commands have a 7.2 cmd id;
    1111 base fields absent.
- [11-23-2026] (06:48:35) Base `AvatarEscoffierSkillCookReq` added as command 1781 and mapped to 7.2 2787 (068),
  rebased onto the cook reply, data notify and reward plan mappings. Mailbox ids and the red dot
  flag from batch 2 are mapped as recorded above.
- [11-23-2026] (06:58:00) Base gaps for 064 and 068 (`feat/proto-base-escoffier-and-reward-plan`): base commands 1777
  `AvatarEscoffierSkillCookRsp`, 1778 `AvatarEscoffierSkillCookDataNotify`, 1779
  `BattlePassSetRewardPlanReq` and 1780 `BattlePassSetRewardPlanRsp`, names and fields from
  Starlight-Protocol's 7.0 messages, lock blessed. v72 maps from the client recovery the four cmd
  ids (2713, 9613, 25062, 3808) and the request's `battle_pass_plan` 7 and `is_no_remind` 10; from
  AstaPS the reply's `affected_tier_id_list` 5, `retcode` 9 and `battle_pass_plan` 3, and the cook
  reply's `item_list` 10 and `retcode` 14. Not mapped: the two cook counts (the reply's 11 and 8,
  the notify's 5 and 8), since which one is `last_refresh_time` was not recovered. v65, v66 and
  v70 do not map them yet. Golden tests seen failing before the regeneration. Gap summary: 1307 of
  1778 base commands have a 7.2 cmd id; 1116 base fields absent.
- [11-23-2026] (06:59:56) Base gap for 059 (`feat/feature-craft-escoffier-and-video-key-text`):
  base `string video_key_text` on `GetParentQuestVideoKeyRsp` (4) and `ParentQuest` (13), named in
  `names.toml`, lock blessed, mapped in `overrides.json` to the 7.2 strings 4 and 395 that batch 2
  found the client parsing as the decimal key (orchestrator decision, banked for the human). The
  second strings, 3 and 773, stay unmapped. Golden tests
  `v72_get_parent_quest_video_key_rsp_carries_the_key_text_at_4` and
  `v72_parent_quest_carries_the_key_text_at_395`. Regenerating also reorders fields of
  `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number change; left out of the commits.
- [11-23-2026] (07:40:11) `fix/proto-v72-client-recovered-ids-3`, client recovery batch 3 from static analysis of the 7.2
  client (input 7), plus two cmd ids the in-game tester logged; evidence in `overrides.json`,
  golden tests in `v72/tests/golden.rs`.
  - Mapped: `GCGSettleNotify`'s `finished_challenge_id_list` 3, `forbid_finish_challenge_list` 12
    and `game_id` 15 (074); `SceneGalleryEffigyChallengeV2Info`'s `scene_start_time` 1,
    `t_remain_use_time` 2 and `boss_violent_level` 5 (051); `TakeBattlePassMissionPointReq` 4994
    (`mission_id_list` 15) and `RechargeReq` 7780 (`card_product` 4, `concert_product` 6,
    `mcoin_product` 11) (064). `BattlePassSetRewardPlanRsp`'s 5, 9 and 3 are now read from the
    client's parser; the numbers are unchanged.
  - Found, not mapped: the 3808 reply also carries bools at 12 and 15 that base lacks; the
    handler reads only 15 (064). The effigy info's 3 and 4 are the kill pair (killed and target
    count) but which is which was not recovered (051). `RechargeReq` holds two messages shaped
    like `PlayProduct` (2 and 12) and five other product kinds; `play_product` stays unmapped.
    `GetParentQuestVideoKeyRsp`'s string 3 is the AES video key of encryption type 1 videos (059).
    The two Escoffier cook counts pair up as the reply's 11 with the notify's 5 and the reply's 8
    with the notify's 8; which is `last_refresh_time` is still open (068).
  - Not recovered: `CharAmusementSettleNotify`'s cmd id (062).
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1313 of 1779 base commands have a 7.2 cmd id;
    1110 base fields absent.
- [11-23-2026] (08:50:16) `fix/proto-v72-client-recovered-ids-4`, client recovery batch 4 from
  static analysis of the 7.2 client (input 7); evidence in `overrides.json`, golden tests in
  `v72/tests/golden.rs`.
  - Mapped: `AddAranaraCollectionNotify`'s `from_state` 8 and `target_state` 12 (069);
    `RechargeReq`'s `play_product` 2, with `PlayProduct` keeping base 1 to 3 (064).
  - Confirmed, numbers unchanged: `recent_viewed_pushtips_list` is 3 in `CodexDataFullNotify` and 2
    in `ViewCodexRsp`, and the last read pair is 8 and 15 (067).
  - Found, not mapped: the effigy info's 3 and 4 fill the kills text as {0} and {1} in that order,
    but no text map at hand holds the template, so which is killed and which is the target stays
    open (051). `ViewCodexRsp`'s lists at 12 and 3 are only ever compared, so they still cannot be
    told apart. `RechargeReq`'s other `PlayProduct`-shaped message at 12 belongs to a newer battle
    pass purchase page with no base field.
  - Not recovered: `CharAmusementSettleNotify`'s cmd id (062). The maintainer-supplied 7.2 version
    dump has the class with no cmd id, like about fifty other messages, most from retired
    activities, and its 7.2 handler is reached only through a delegate.
- [11-23-2026] (09:00:39) For 062's slab detail (`feat/feature-activity-channeller-slab-detail`),
  from the dump (evidence in `overrides.json`, golden test in `v72/tests/golden.rs`):
  `ActivityInfo.channeler_slab_info` maps to 89, which official and the dump spell
  `challneler_slab_info`; base's `ChannelerSlabBuffInfo`, `ChannelerSlabBuffSchemeInfo`,
  `ChannelerSlabAssistInfo`, `ChannelerSlabLoopDungeonStageInfo`, `ChannelerSlabLoopDungeonInfo`
  and `ChannelerSlabSaveAssistInfoReq`/`Rsp` pair with the dump's `ChannellerSlab*` messages, so
  the detail's buff info (3) and loop dungeon stage info (4) map. Base's `ChannellerSlab*` copies
  of those seven drop out of v72; none has a 7.2 cmd id.
  - Not mapped: the buff info's two schemes (the dump's obfuscated 2 and 3, AstaPS parks both) and
    the scheme's two energies (obfuscated 2 and 3); which is which waits on the 7.2 client.
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1313 of 1779 base commands have a 7.2 cmd id;
    1107 base fields absent.
- [11-23-2026] (11:13:30) `fix/proto-v72-client-recovered-ids-5`, client recovery batch 5 from
  static analysis of the 7.2 client (input 7); evidence in `overrides.json`, golden tests in
  `v72/tests/golden.rs`.
  - Mapped: `ItemGivingReq` 3192 (`giving_id` 2, `item_guid_count_map` 7, `item_param_list` 10; 7.2
    has no giving type field), `HomeEnterEditModeFinishReq` 7167 (empty),
    `ActivityTakeWatcherRewardReq` 1504 (`watcher_id` 6, `activity_id` 8),
    `ActivityTakeWatcherRewardBatchReq` 24101 (`watcher_id_list` 4, `activity_id` 5) and its reply
    8777 (`item_list` 4, `watcher_id_list` 7, `retcode` 11, `activity_id` 2), `BargainOfferPriceReq`
    29926 (`bargain_id` 15, `price` 11), `UnlockPersonalLineReq` 28530 (`personal_line_id` 13),
    `PersonalLineAllDataRsp`'s `can_be_unlocked_personal_line_list` 10 and
    `ongoing_personal_line_list` 13, `HomePlantSeedReq` 20900 (`seed_id_list` 10, `index` 3,
    `field_guid` 9), `FurnitureMakeStartReq` 23474 (`make_id` 5, `avatar_id` 3) and
    `TakeFurnitureMakeReq` 22440 (`make_id` 10, `index` 4, `is_fast_finish` 15). Every one has a
    registered handler under its base id.
  - Same-shaped twins left out: 31123 and 39318 (a watcher pair the module handling 37882 and 33224
    sends), and 20708 (a personal line request no client code outside its class builds). AstaPS's
    25045 for `ActivityTakeWatcherRewardReq` is `HomeCreateBlueprintRsp` in the dump.
  - Not recovered: `QuestUpdateQuestTimeVarNotify` (no 7.2 cmd id, as batch 3 found);
    `QuestProgressUpdateNotify.fail_progress_list`: the 7.2 reader fills a list at 10 (mapped as
    `finish_progress_list` from the dump) and one at 6 that the dump calls `lacked_npc_list`, the
    handler stores both on the quest, and AstaPS swaps 6 and 10, so which is the fail list is open
    (058). `RedeemLegendaryKeyReq`: three empty requests leave the quest module and its 25939 reply
    handler sets no flag that ties one to it. `PersonalLineAllDataRsp`'s third list (11) is never
    read by the 7.2 handler. `PlayerLoginReq.client_token` and the four `PlayerLoginRsp` fields the
    game writes (`is_new_player`, `player_data_version`, `is_transfer`, `target_home_owner_uid`):
    the dump's obfuscated bools and uint32s were not told apart. `HomeSceneInitFinishReq` (the home
    module sends several empty requests from its init and from script-called code; none is tied to
    the 2648 reply, whose handler is empty); `HomePlantSeedRsp` and `HomeLimitedShopGoodsListReq`
    were not reached in this batch. `AdjustWorldLevelReq`: the 27417 handler stores the new level
    and cooldown, but no client sender of a matching class was found. `AvatarExpeditionStartReq`
    5111 carries only a repeated `AvatarExpeditionBasicInfo` at 14, and 7.2's basic info adds
    `avatar_guid` at 13; base has neither, so mapping it needs base fields and a handler that starts
    a list (056). `FurnitureMakeReq`, `GetPlayerHomeCompInfoReq` and
    `GetFurnitureCurModuleArrangeCountReq` are three empty requests the home module sends together
    on init (28799, 9546 and 498, as AstaPS numbers them); the client does not tell them apart, so
    they stay unmapped.
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1323 of 1779 base commands have a 7.2 cmd id; 1103
    base fields absent.
- [11-23-2026] (11:31:07) Batch 5 compiled: the nine new golden tests were seen failing against the
  old v72 numbering (unknown cmd ids, and the personal line lists read as unknown fields), then
  passing on the regenerated files. Gate: `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets -- -D warnings` and `cargo test --workspace` pass. Protocol pushed; the in-game
  checks are recorded, not run.
- [11-23-2026] (11:36:37) `feat/proto-base-expedition-start-list`, for 056's start list
  (`fix/player-core-expedition-start-list`): base `AvatarExpeditionStartReq.basic_info_list` (4) and
  `AvatarExpeditionBasicInfo.avatar_guid` (5), lock blessed (the bless matched the hand edit). v72
  maps them to 14 and 13, and base's `AvatarExpeditionStartRsp.basic_info_list` (3) to 10, which the
  dump names `expedition_basic_info_list`; the dump names all three, client recovery batch 5 found
  the request's two, and AstaPS agrees on all three. Golden test
  `v72_avatar_expedition_start_carries_the_basic_info_lists_at_14_and_10`. v65, v66 and v70 now pair
  the request's list and the guid by name. Not mapped: the reply's repeated int32 at 12 (base's
  `unknown_01`; 056 open question). The 7.2 basic info has no `start_time`. Regenerating also
  reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number change; left out of
  the commits. Gap summary: 1323 of 1779 base commands have a 7.2 cmd id; 1102 base fields absent.
- [11-23-2026] (12:59:14) `fix/proto-v72-client-recovered-ids-6`, client recovery batch 6 from
  static analysis of the 7.2 client (input 7), with the 6.7 client's named senders and handlers as
  the match; evidence in `overrides.json`, golden tests in `v72/tests/golden.rs`.
  - Mapped, fishing (069): `StartFishingReq` 28310 (`fish_pool_id` 13, `rod_entity_id` 7),
    `ExitFishingReq` 27833 (empty), `FishCastRodReq`'s `bait_id` 3, `rod_entity_id` 4 and `rod_id`
    6, `FishBattleEndRsp`'s `drop_item_list` 6 and `talent_item_list` 2. The 7.2 start sender, like
    the 6.7 one, never fills the rod entity. Every other fishing message the seam handles was
    already fully mapped.
  - Mapped, home (052): `HomeSceneJumpRsp` 6728 (`is_enter_room_scene` 7, `retcode` 11) and
    `HomeTransferReq` 20057 (`guid` 11). The transfer's two bools at 9 and 2 carry the obfuscated
    names of `TryEnterHomeReq`'s unmapped 14 and 2, but which is the main house and which the safe
    point was not recovered, so both stay unmapped in both messages.
  - Base: `EnterFishingReq.fish_pool_id`, `FishChosenNotify.fish_id`,
    `FishEscapeNotify.fish_id_list` and `FishAttractNotify.fish_id_list` are marked entity ids (and
    added to the port's hand list); the lock does not record the mark.
  - Found, nothing to map: 7.2's `AvatarUpgradeRsp` has only the guid, the two levels and the
    retcode; it carries no fight prop maps (056).
  - Not recovered, as batch 5 left them: the login flags, `RedeemLegendaryKeyReq`,
    `HomeSceneInitFinishReq`, `AdjustWorldLevelReq` and the `FurnitureMakeReq` trio. Not reached:
    `HomeLimitedShopGoodsListReq` (the 6.7 client sends it from the shop page for shop 1049; the
    7.2 sender was not found), `HomePlantSeedRsp`, `HomeGetArrangementInfoReq` and the
    `ActivityInfo` cond lists. The Abyss failure screen question was not settled: 7.2 maps every
    base `DungeonSettleNotify` and `TowerLevelEndNotify` field, and the client's settle handler
    was not read.
  - Mapped, battle pass (064), from the in-game lead's logged packets confirmed by the client's
    getters and writers: `GetBattlePassProductReq` 21283 (`battle_pass_product_play_type` 12, the
    obfuscated name of the reply's play type) and `BuyBattlePassLevelReq` 4815 (`buy_level` 13),
    for which base gives the message command 1782 (lock blessed). Both replies were already mapped.
  - Base also marks `EnterFishingRsp.fish_pool_id` and `StartFishingReq`'s and `StartFishingRsp`'s
    `fish_pool_id`, the pool id the seam echoes; v70's shift tests pin a shift 21 pool and fish.
  - Regenerating also reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1329 of 1780 base commands have a 7.2 cmd id;
    1099 base fields absent.
- [11-23-2026] (13:19:56) Batch 6 addition from the in-game lead's logged packets: the 7.2 client
  sends `HomeGetArrangementInfoReq` as 28756 with `scene_id_list` packed at 3; the cmd id getter,
  the list codec's tag (0x1A) and a sender that adds two scene ids confirm it. Its reply was
  already 8885. Gap summary: 1330 of 1780 base commands have a 7.2 cmd id. Golden test seen
  failing first; the in-game check is recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (14:15:39) `fix/proto-v72-client-recovered-ids-7`, client recovery batch 7 from
  static analysis of the 7.2 client (input 7), with the 6.7 client's senders and handlers as the
  match; evidence in `overrides.json`, golden tests in `v72/tests/golden.rs`.
  - Mapped, home (033, 052, 075): `PlayerApplyEnterHomeResultReq` 7623 (`apply_uid` 3,
    `is_agreed` 10; no handler, 033), `HomeTransferReq`'s `is_transfer_to_main_house` 9 and
    `is_transfer_to_safe_point` 2 (the 7.2 map's no-argument and mark senders, as the 6.7 ones),
    `TryEnterHomeReq`'s pair at 14 and 2 (the same obfuscated names), `HomeLimitedShopGoodsListReq`
    8208 (empty, sent by the shop 1049 page as in 6.7) and `HomePlantSeedRsp` 25392 (`retcode`
    10, the planting dialog's handler). `PlayerApplyEnterHomeNotify` and its result notify were
    already mapped; the notify's 7.2 bool at 5 has no base field.
  - Mapped, drafts (071): base gives `DraftGuestReplyInviteReq` command 1783 and
    `DraftGuestReplyTwiceConfirmReq` 1784 (lock lines added); 7.2 sends them as 2104 (`draft_id`
    1, `is_agree` 2) and 23440 (`is_agree` 12, `draft_id` 15) from the invite popup, and feature-match
    now registers both. The result notifies' `is_all_agree` (dump: 9 and 3) was not checked in the
    client and stays unmapped.
  - Mapped, activities (062): `ActivityInfo.meet_cond_list` 3 and `expire_cond_list` 12,
    `ActivityCondStateChangeNotify.meet_cond_list` 11 and `expire_cond_list` 6.
  - Found, nothing to map: `GetBattlePassProductRsp` already maps `product_id` 4 and `price_tier`
    9; what the server must send for a price is in 064's progress. The battle pass reward plan
    option semantics (R01) are in 064 too: `option_value` is a level band 1 to 5.
  - Abyss failure screen (050, 070): the 7.2 client shows it only with a non-empty
    `DungeonSettleNotify.strengthen_point_data_map`, no surrender and a successful
    `TowerEnterLevelRsp` before; 7.2's `StrengthenPointData` (two uint32s at 1 and 4) stays
    unmapped. 7.2's `TowerSurrenderReq` carries a bool at 11 that base lacks.
  - Not recovered: the fungus fighter requests (062). `EnterFungusFighterTrainingDungeonRsp` 8054
    is handled by the generic dungeon module; 27671 (one uint32 at 8) is sent from a team page many
    dungeon kinds share, so it is not pinned; the 6.7 `FungusCultivateReq` shape has no command
    class in 7.2.
  - Mapped, home arrangement (052, the in-game lead's 9733 save refusal):
    `HomeBlockArrangementInfo.deploy_furniture_list` 1 (a placed mansion in a logged save) and
    `persistent_furniture_list` 9 (the block's other furniture list), and
    `HomeSceneArrangementInfo.is_set_born_pos` 4 (the converter copies the born pose and djinn
    position only under it, as in 6.7). `HomeFurnitureData` and `block_place_pos_list` 1093 were
    already right. Not mapped: the scene's two furniture lists at 8 and 10 (stairs and doors, not
    told apart) and the 7.2-only fields base lacks (scene vectors 3 and 512, bool 11, the place
    info's block id 3). The save's 9733 also comes from the block set check (052).
  - Regenerating again reorders fields of `cmd_dungeon`, `cmd_fight` and `cmd_item` with no number
    change; left out of the commits. Gap summary: 1335 of 1782 base commands have a 7.2 cmd id.
- [11-23-2026] (16:45:00) `fix/world-home-batch7-follow-ups`, from the in-game lead's runtime
  trace: the 7.2 client sends the ascension limit page's Masterless Stella Fortuna confirm as
  cmd 3595 (`385a60be80808090a1f8fa05`: the row's from-level 90 at 7, the avatar guid at 12), a
  class the version dump lacks. `AvatarExtraLevelUpgradeReq` moves from 25701 to 3595 with
  `avatar_guid` 12; the from-level has no base field and stays unmapped. 25701, the dump's
  `AvatarExpeditionGetRewardReq`, is a request of the avatar star-up page whose name is
  unrecovered, so it is now unmapped. Golden test from those bytes. Gap summary unchanged:
  1335 of 1782 base commands have a 7.2 cmd id.
- [11-23-2026] (17:32:59) Client recovery for the lead's R03 fails: base gains the 7.2-only
  `ReliquaryPendingDataNotify` (command 1785, no fields, real name unrecovered), mapped to 229
  from the item module's packet switch, and `AvatarExtraLevelUpgradeReq.from_level` (2), mapped
  to 7 from the runtime trace. Golden tests (the full traced 3595 body now decodes with no unknown
  field; 229 is an empty body) failed before the regeneration. The generator's usual field
  reorders in `cmd_dungeon`, `cmd_fight` and `cmd_item` were left out of the diff.
- [11-23-2026] (18:14:25) Client recovery for plan 074 on `fix/feature-gcg-human-findings`:
  `GCGGrowthLevelTakeRewardRsp` is 25925 (`level` 1, `retcode` 4), from the card game level
  manager's dispatch case beside 4434 and 6893, the class's cmd id getter and its reader. Golden
  test round-trips it. A fresh regeneration also reorders fields in `cmd_dungeon.proto`,
  `cmd_fight.proto` and `cmd_item.proto` without changing a number; left out of this change.
- [11-23-2026] (21:30:00) Battle pass purchase fields, read from the 7.2 client (064, in-game
  T2-1): `BattlePassProduct` holds five strings, normal 1, upgrade 7 (the AstaPS-derived mapping
  had these two swapped), extra 5, extra discount 4 and normal discount 8, the last two new base
  fields `normal_discount_product_id` and `extra_discount_product_id`; `BattlePassSchedule`
  `paid_platform_flags` 7 and `cur_cycle_points` 14 (the bool at 8 stays unmapped);
  `BattlePassBuySuccNotify` `product_play_type` 2 and `add_point` 5. Overrides with how each was
  read, and v72 goldens for the schedule and the purchase notify.
- [11-24-2026] (01:30:00) `fix/feature-achievement-handbook-domains-training`, client recovery for
  the handbook:
  - `DailyDungeonEntryInfo.is_explorable` (base 5, 7.2 field 13, `FKGGIKIPKOB`): the Domains page
    files an entry as open when it or the row's `isDefaultOpen` is set, official 3.4's
    `checkDungeonEntryCanBeExplore` test. Fields 1, 7 (AstaPS's `is_quick_open`) and 12 stay
    unmapped.
  - `BatchGetGameplayRecommendationReq` (23630, base 1791) and `Rsp` (9239, base 1792), Open Shen
    names for the dump's `HNCIKMFJNMH` and `MMKCGHINFFE`, mapped by overrides (the dump's sorted
    tree leaves both out): the Training Guide's batch of `GetGameplayRecommendationReq`, `reason`,
    `avatar_id`, the guessed `source_page` and `option_flag`. Base gains
    `GetGameplayRecommendationReq.type` (5; 7.2 6) and `GetGameplayRecommendationRsp.type` (10; 7.2
    3), named in the dump.
  - Golden tests: the traced Training Guide request decodes; the response and the Domains entry
    round-trip. The regeneration's unrelated reorders in `cmd_dungeon`, `cmd_fight` and `cmd_item`
    were left out.
- [11-23-2026] (22:46:43) `fix/game-ingame-r12-fails`, client recovery: `DailyDungeonEntryInfo`
  field 1 (`HLLBEDHPFDM`, repeated uint32) is the Open Shen name `dungeon_id_list` (base 6): the
  handbook's Domains row looks up each id as a `DungeonExcelConfigData` row and merges their reward
  previews into its icons. Fields 7 and 12 stay unmapped. Golden test: a packed list round-trips.
- [11-23-2026] (23:25:14) `fix/game-ingame-t2-r14-fails`, client recovery: `HomeSceneInitFinishReq`
  is 7.2 9118, the fieldless class whose cmd id getter returns 9118; the home module sends it from
  its scene init when the entered scene is a home scene, and logged sessions send an empty 9118
  right after every home `SceneInitFinishReq`. Golden test: the empty body round-trips on 9118.
- [11-23-2026] (23:41:02) `fix/game-ingame-t2-r14-fails`, client recovery:
  `QueryCodexMonsterBeKilledNumRsp.be_killed_num_list` is 7.2 field 3 and `be_captured_num_list`
  field 10. The codex module's handler pairs each with `codex_id_list` (9) into a count map; the
  Living Beings page reads the field 3 map for kill and capture count entries and the field 10 map
  for fish entries. Golden test: both lists round-trip beside the codex ids.
- [11-24-2026] (00:45:00) `feat/proto-v72-m8-recovery-r1`, M8 recovery batch from static analysis
  of the 7.2 client (input 7) and one runtime trace; evidence in `overrides.json` and
  `names.toml`, golden tests in `v72/tests/golden.rs`. Method: find unmapped classes of the
  base message's shape in the single-file export (cmd id, field numbers, field names that carry
  a known obfuscated name), confirm the class's cmd id getter (`mov ax,imm16`), then tell
  same-shaped classes apart by their senders (the class's `Clone` gives its type info, whose
  other references are the senders) and the module's reply handlers.
  - Mapped: `HomePreviewBlueprintReq` 21622 (`share_code` 7, `slot_id` 15),
    `HomeSearchBlueprintReq` 1311 (15), `HomeSaveBlueprintToSlotReq` 2900 (1) and its reply 22291
    (`retcode` 13, `slot_info` 8): the save sender checks the slot capacity first, the search
    sender reads the search box. `ScenePlayOwnerCheckReq` 21411 (`play_id` 15, `is_skip_match`
    8) and `ScenePlayOwnerStartInviteReq` 22320 (2, 11): the check reply's (1868) handler calls
    the 22320 sender on success. `MistTrialSelectAvatarAndEnterDungeonReq` 9887 (`trial_id` 10
    from the trial page's sender, `enter_point_id` 2 by elimination, `select_trial_avatar_id_list`
    7, `select_avatar_index_list` 1). `IrodoriMasterStartGalleryReq` 2142 (`level_id` 14,
    `difficulty` 13), `PushTipsReadFinishReq` 23199 (`push_tips_id` 3), `HomeExchangeWoodReq`
    25790 (map 13, wood 2) and `GCGInviteGuestBattleReq` 8032 (`uid` 4, `festival_mode_type` 14 by
    elimination); the last two are likely (shape and AstaPS agree, no sender read).
  - Base: commands 1793 to 1798 for `HomeSaveBlueprintToSlotReq`/`Rsp`,
    `IrodoriMasterStartGalleryReq`, `PushTipsReadFinishReq`, `ScenePlayOwnerCheckReq` and
    `ScenePlayOwnerStartInviteReq`; `GadgetInteractReq.claim_times` (7), mapped at 1 from the
    in-game lead's runtime trace of a 40 resin double claim (2 at 1) and the interact sender writing
    the claim count there (048 builds the cost and rolls). Locks blessed.
  - 7.2 avatar choice per mist trial slot is a oneof of `mist_trial_avatar_id` (6) and
    `formal_avatar_guid` (1); base's `SelectAvatarIndex` is empty, so v72 declares the oneof but
    base reads nothing from it (051).
  - Found, no cmd id in 7.2 (the class exists without a getter): `TreasureMapRegionInfoNotify`,
    `CrystalLinkEnterDungeonReq` and `CrystalLinkEnterDungeonRsp`. No 7.2 class of the shape:
    `WinterCampStageInfoChangeNotify`, `FungusCultivateReq` (as batch 7 found).
  - Not recovered, left to a runtime trace: the empty requests (`HomePlantInfoReq`,
    `HomeGetFishFarmingInfoReq`, `HomeGetBlueprintSlotInfoReq`, `GetActivityScheduleReq`,
    `GetOpActivityInfoReq`, `GetExpeditionAssistInfoListReq`), `HomeUpdateFishFarmingInfoRsp`,
    `ActivityTakeAllScoreRewardReq`, `BackRebornGalleryReq`, the Stage A gallery score notifies,
    the Irodori chess, poetry and flower requests, the rogue diary and fungus requests, the
    expedition requests, `GCGApplyInviteBattleReq`, the tribal reputation messages, the daily
    investigation ack and the UGC requests: each has several same-shaped unmapped classes or none
    the static pass could tie to a sender. `GCGTavernNpcInfoNotify` 9 and 5 and
    `HomeSceneArrangementInfo` 8 and 10 stay unmapped (their handlers were not reached), and
    `ConfigHomeFishpond`/`ConfigHomeFishtank` `maxFishCount` is asset data, not code.
  - Handlers already written against base: `HomeExchangeWoodReq` (feature-home `wood.rs`
    `on_exchange`) now reaches the 7.2 client. None of the others has a handler yet.
  - Gap summary not regenerated: v72/proto was edited with the overrides by hand, as the
    generator stops on the sorted dump.
- [11-24-2026] (02:52:50) `feat/proto-v72-m8-recovery-r2`, M8 recovery batch R2 from static analysis
  of the 7.2 client and the 7.2 pack; evidence in `overrides.json`, golden tests in
  `v72/tests/golden.rs`.
  - `GCGDSCardNumChangeNotify` (7436): `card_id` 2, `num` 13. `GCGDSCardProficiencyNotify`
    (7416): `card_id` 6, `proficiency` 7. Named by the obfuscated names they share with mapped
    fields (`GCGDSChangeCardFaceReq.card_id`, `CookRecipeData.proficiency`).
  - `GCGDSCardData`: `num` 4, `face_type` 6, `proficiency` 8, `proficiency_reward_taken_idx_list`
    10, `card_id` 11, `unlock_face_type_list` 14. The card model copies field 14's list and the
    face unlock handler appends a face to it, so 14 is the face list. The login burst's cards were
    empty on 7.2 until now.
  - The home module's realm entry routine sends `GetPlayerHomeCompInfoReq` 9546,
    `GetFurnitureCurModuleArrangeCountReq` 498, `FurnitureMakeReq` 28799 (in that order, before
    `GetHomeExchangeWoodInfoReq` 4386) and `HomeGetBlueprintSlotInfoReq` 1177, all fieldless; the
    1177 sender sets the flag its reply handler (9551) clears. The first three are likely: their
    replies are handled by the same module and AstaPS agrees.
  - `HomePlantSubFieldData`: `home_gather_id` 5, `seed_id` 15. The client looks field 15 up in
    the plant table keyed by seed id; 5 is the remaining field.
  - The other undecodable realm entry requests (3486, 28013, 2280, 24181, 29625, 9469, 1419, 7253,
    5863) and the periodic empty 2343 were tied to a sender module but not to a base message;
    left to a runtime trace.
- [11-24-2026] (09:45:00) `feat/m8-recovered-request-handlers`: base `SelectAvatarIndex` gains
  the oneof `detail` (`mist_trial_avatar_id` 1, `formal_avatar_guid` 2, Starlight's declaration
  order), so the 7.2 choices at 6 and 1 reach base; lock blessed, golden test
  `v72_mist_trial_enter_reads_each_slot_s_trial_avatar_at_6_or_formal_guid_at_1` (fails to
  compile without the base fields). Protocol main `e534683`.
- [11-24-2026] (09:12:11) `fix/proto-v72-gcg-deck-slots`, from static analysis of the 7.2 client (card game, 074):
  `GCGDSDataNotify` `unlock_deck_id_list` 6, `unlock_field_id_list` 15 and
  `unlock_card_back_id_list` 14 (the reader's tags, and the deck, field and card back unlock
  handlers appending to the same model lists), `GCGDSCardBackUnlockNotify` 8953 with
  `card_back_id` 2 and `GCGDSFieldUnlockNotify` 8809 with `field_id` 9 (dispatch case, handler
  and reader), which the 13:30:42 entry of 11-21-2026 left unmapped for want of a client handler.
  Evidence in `overrides.json`, golden tests seen failing first. Regenerating still reorders
  fields in unrelated files with no number change; left out.
- [11-24-2026] (04:27:41) `MistTrialSelectAvatarAndEnterDungeonRsp` is base 1799 and 7.2 26643 (retcode 9,
  `trial_id` 11), told from the same-shaped 2608 by its reply handler's case for
  `RET_NOT_IN_SELF_SCENE`, which only the entry request returns in 3.4; the request's 9887 stands.
  Golden test `v72_mist_trial_enter_reply_writes_the_retcode_at_9_and_the_trial_at_11` (`feat/feature-activity-mist-trial-entry`).
- [11-24-2026] (05:46:09) `fix/world-dungeon-restart-and-claimed`, from static analysis of the 7.2
  client and the gate log (dungeon, 050): `DungeonRestartReq` on 7857, empty (cmd id getter, the
  reward panel's only sender), which the dump leaves unnamed. Evidence in `overrides.json` and
  `names.toml`, golden test seen failing first. Protocol main `23e70d1`.
- [11-24-2026] (06:30:00) `v72/client_codes.toml` (147 codes: 128 `activity_type`, 1
  `activity_cond_type`, 1 `gacha_type`, 17 `watcher_trigger_type`), each read from the member's
  constant in the 7.2 client's enum, with test `v72_client_codes_hold_the_7_2_enum_values`. The
  shield mixins' `max_shield` and shield (`MGKODNMFIII`, `MNMJHOPMLCE`, shared by the global
  shield, element shield and shield bar classes) with golden
  `v72_shield_mixins_read_their_shield_and_max_shield` (`feat/m8-recovery-r3`). The protocol
  compiler emits no `rerun-if-changed` for a newly added `client_codes.toml`, so the first build
  after adding one may keep the old table.
- [11-24-2026] (11:04:32) `fix/proto-v72-gcg-duel-snapshot`, from static analysis of the 7.2 client (card game, 074):
  `GCGAskDuelRsp` duel 9, retcode 6; `GCGDuel` from its reader's tags (card list 8, card ids 10,
  challenges 1542, forbidden challenges 855, history packs 663, show infos 4, phase 2, history
  cards 1380, fields 9, cost revise 7, op timers 789, history fields 1255, intentions 6, round 5,
  game id 13, server seq 11, current controller 3, operation seq 15, controller 14, business type
  1); `GCGPlayerField` (hand 1, on stage 15, summon 8, character 10, assist 2 by the zone types
  the board model loads them as; modified zones 5, dice sides 9, waiting 12, controller 11,
  passed 14, dice count 3, on-stage guid 6, deck count 4, card back 7, field 13 by their model
  users); `GCGWaitingCharacter`, `GCGPhase`, `GCGOpTimer`, `GCGControllerShowInfo`;
  `GCGGameBriefDataNotify` brief 15, new game 6; `GCGGameBriefData` players 12, business type 9,
  platform 14, game id 7; `GCGPlayerBriefData`; `GCGInitFinishRsp` retcode 10;
  `GCGBackToDuelReq` is_back 10; `GCGBackToDuelRsp` retcode 1; `GCGSettleOptionReq` option 2;
  `GCGSettleOptionRsp` retcode 14, option 9; `GCGDSChangeCardBackRsp` 22760 and
  `GCGDSChangeFieldRsp` 4848 (deck system dispatch cases); `GCGDSChangeDeckNameReq` 2004 (name
  9, deck 11, only check 3). Left unmapped: `GCGGameBriefData` `game_uid` and `verify_code`
  (uint32 3 and 15, which is which unproven), `GCGPlayerField.cur_waiting_index` (62 or 1164),
  `GCGDuel.game_type` and `GCGPlayerField.intention_list` (no 7.2 field), and the 7.2-only
  fields (`GCGDuel` 99, 150, 940, 1688; `GCGPlayerField` 62, 259, 623, 1164; a string at 11 in
  the show info and at 2 in the player brief). Evidence in `overrides.json`, golden tests seen
  failing first. Regenerating still reorders fields in unrelated files with no number change;
  left out.
- [11-24-2026] (13:33:22) `feat/m8-recovery-r4`, from static analysis of the 7.2 client: the
  goods cost list builder adds 201 from `hcoin` 2, 202 (Mora) from `scoin` 10 and 203 (Genesis
  Crystal) from `mcoin` 9, then `cost_item_list`, so Mora-priced goods lost their price before.
  Still unmapped: `secondary_sheet_id` and `discount_id`, and the 7.2-only uint32 at 1473 the
  builder turns into items 231 and 244. `AvatarInfo.skill_map` is 10 and `AvatarSkillInfo` reads a
  uint32 at 1 and 3 and the list at 2 in the 7.2 reader; which uint32 is `pass_cd_time` follows
  the 6.5 and 6.6 numberings (1, charges 3), so a cooldown lost after a relog is not a numbering
  gap; a golden test pins it. Shop golden test
  seen failing first.
- [11-24-2026] (22:50:47) `fix/proto-v72-gcg-update-controller`, client recovery for the card
  game opening (074, 076; in-game L6-7), the modifier change (L6-4) and the gather detector data
  (072, B-9), from static analysis of the 7.2 client and the dump:
  - `GCGMsgUpdateController.allow_controller_list` is 15: the reader's only tag (0x7A) fills a
    `Uint32Pair` list, and the message handler, on oneof case 1662, writes each pair into the
    seat allow map (key 1, value 2: the wire shape of 3.4's `allow_controller_map`). The dump
    gives 15 the obfuscated name of `GCGMsgPhaseChange.allow_controller_list` (9). Until now the
    update reached 7.2 empty, which the client reads as no side allowed.
  - `GCGMsgMoveCard.from` 10 and `to` 4: the move step's apply takes each card out of the zone
    at 10 and puts the cards not in `fail_guid_list` into the zone at 4.
  - `GCGCard.face_type` 6, by the obfuscated name it shares with `GCGDSCardData.face_type`.
  - Checked, nothing to map: the other members the opening sends (phase change, add cards,
    select on stage, dice roll and reroll, op timer, duel data change, client perform, new card)
    have every base field the engine fills. Left unmapped (action phase): `GCGMsgTokenChange`
    `before`, `after` and `token_type` (7.2 uint32s 13, 14 and 1, which is which unread),
    `GCGMsgAddDice` `before_dice_map` and `dice_map` (7.2 maps 11 and 2), most of
    `GCGMsgSkillResult` (eight 7.2 uint32s), `GCGMsgSkillLimitsChange.card_limits_change_map`,
    `GCGLimitsInfo`, `GCGCostReviseInfo`'s lists and `Discover.is_can_refresh`.
  - `AbilityMetaModifierChange.is_durability_zero` 3 and `is_mute_remote` 13 (in-game L6-4):
    the modifier added sender sets 3 when the modifier's durability is 0 (the float at 2, with no
    base field, is that durability over its maximum) and 13 when the modifier config's MP
    behaviour is `MuteRemoteAuthorityOnly`. The uint64 at 4 is copied from an owner object; its
    meaning and base field are unknown, so it stays unmapped. Neither 4 nor 13 has a slot in 7.2's
    `AbilityAppliedModifier`, which the join burst replays, and official 3.4 stores
    `is_mute_remote` without reading it, so neither explains the late joiner's missing shield.
  - Base `OneoffGatherPointDetectorData` gains `scene_id` (8) and `map_layer_id` (9), 7.2 4 (named
    in the dump) and 7 (the obfuscated name of `GroupLinkBundle`'s map layer id, its only uint32
    left once the 7.0-named fields are placed); lock blessed. 7.2's uint32 at 1 and
    `WidgetReportReq`'s three bools (8, 11, 2) stay unmapped (072, in-game B-9).
  - Golden tests seen failing first; regenerating also reorders unrelated fields, drops the
    `GCGPhaseDetail` oneof and adds `MirrorAvatarDataUpdateNotify` and `DungeonEntryInfoReq`;
    only the overrides' lines were kept.
- [11-25-2026] (01:12:19) In-game lead's B-15 on `fix/proto-v72-home-group-virtual`, client
  recovery (nothing for 079):
  - `HomeFurnitureGroupData.virtual_furniture_list` is 7.2 11. The dump names it
    `virtual_furniure_list`, 3.4's spelling, so the name match missed it; AstaPS agrees. A logged
    7.2 save of the 'On the Pulse' piece sent three `HomeFurnitureData` at 11 (units 376152 to
    376154), which the server dropped as unknown, so the echoed group lost its units and the 7.2
    editor stopped drawing the piece.
  - Base `HomeBlockPlaceInfo` gains `block_id` (3), named in the dump at 7.2 3; every logged
    save sends 1 there. Lock blessed.
  - Still unknown in the logged saves: `HomeSceneArrangementInfo`'s Vectors at 3 and 512 and its
    bool at 11, unnamed in the dump and in AstaPS; left unmapped.
  - Golden tests seen failing first; only the overrides' lines of the regenerated tree were kept.
- [11-25-2026] (04:14:52) In-game lead's B-17 on `fix/world-home-legacy-group-units`, client
  recovery (nothing for 079): `HomeSaveArrangementNoChangeReq` is 7.2 21325, the dump's unnamed
  class on that id (AstaPS names it), with `scene_id` at 12, the class's only field and the
  obfuscated name of `scene_id`. The realm editor sends it for a Save with nothing changed
  (logged body `60d10f`, scene 2001) and stays on "Saving" until `HomeSaveArrangementNoChangeRsp`
  (20008, already mapped) answers. Golden test seen failing first; 052 answers it.
- [11-25-2026] (05:48:05) `fix/proto-v72-back-my-world`, from static analysis of the 7.2 client:
  - Base gains `QuestMutualShowNotify` as command 1804 (`mutual_place_list` 1, `quest_id` 2, the
    7.0 numbering's names; lock blessed). 7.2 sends it on 21232 with the places at 2 and the
    quest at 3: its handler builds the mutual quest dialog's "quest_id,place,..." param from
    them. Official 3.4 has no such notify, so nothing sends it. Golden test seen failing first;
    regenerating also reorders unrelated messages and fields in ten other files and adds
    `MirrorAvatarDataUpdateNotify` (922); only the overrides' lines were kept.
  - `BackMyWorldReq` stays on 6686: open question 7.
- [11-25-2026] (06:25:32) `fix/proto-v72-home-bgm-make-help-world-level`, from static analysis of
  the 7.2 client (catalogue gaps: handlers Open Shen has that no 7.2 id reached):
  - `HomeChangeBgmReq` 28560 with `bgm_id` 4: the realm music page's row sends it (0.5 s
    debounce) with the music id at the field that carries `HomeChangeBgmNotify.bgm_id`'s
    obfuscated name; `HomeChangeBgmRsp` 25773 with `retcode` 13, the only command the page
    handles. `HomeChangeBgmNotify` was already mapped.
  - `AdjustWorldLevelReq` 4101: the world level dialog's confirm sends `cur_world_level` 15 (the
    player's prop 10019) and `expect_world_level` 1 (current level minus or plus the step), from
    the page's lower and raise buttons. `AdjustWorldLevelRsp` was already mapped. With its
    restore flag set the dialog sends a different, empty request instead; left unmapped.
  - `HomeMarkPointSceneData.safe_point_pos` 13 and `teapot_spirit_pos` 9: the realm map draws 13
    only on the module's exterior (official sets the safe point only for `SCENE_HOME_WORLD`) and 9
    on every scene. 052 now sends the notify (`marks.rs`).
  - Not recovered: `FurnitureMakeHelpReq` and `FurnitureMakeHelpRsp`. The home module's handler
    for the help data stores the list (retcodes 9756 to 9760), but no empty sender of the home
    pages could be tied to the request; the base message also has no command, and Open Shen has
    no handler for it (075's `apply_help` is the offline op only).
  - Golden tests seen failing first. Regenerating also reorders unrelated fields (the shield
    fields in `cmd_ability.proto` among others), moves `MistTrialSelectAvatarAndEnterDungeonReq`
    and `Rsp` and `IrodoriMasterStartGalleryReq` and drops the nested `SelectAvatarIndex` oneof;
    only the overrides' lines were kept.
- [11-25-2026] (10:09:43) `fix/proto-v72-furniture-make-speedup`, in-game failures B-22 and B-23,
  from static analysis of the 7.2 client and the logged packets:
  - Base gains `TakeFurnitureMakeInfo` (`make_id` 1, `is_fast_finish` 2, `index` 3),
    `TakeFurnitureMakeAllReq` (1805, `take_info_list` 1), `TakeFurnitureMakeAllRsp` (1806,
    `return_item_list` 1, `output_item_list` 2, `furniture_make_slot` 3, `retcode` 4),
    `FurnitureMakeSlotUnlockReq` (1807, `furniture_make_slot_num` 1) and
    `FurnitureMakeSlotUnlockRsp` (1808, `furniture_make_slot_num` 1, `retcode` 2);
    `FurnitureMakeRsp.unknown_02` (5001) is renamed `furniture_make_slot_num`, Starlight-Protocol's
    6.6 and 7.0 name. Open Shen names in `names.toml`; lock blessed.
  - 7.2: the craft queue's claim-all and Get Now both send 29927 with one entry per slot at 13
    (make 1, fast finish 3, index 4), answered on 23934 (return 10, output 13, slots 7, retcode
    3; a repeated uint32 at 5 stays unmapped, its use unread). The queue's refresh sends 3084 (the
    shown slot count at 15) whenever it shows more slots than the count `FurnitureMakeRsp` gave at
    2, answered on 25257 (count 6, retcode 4). `TakeFurnitureMakeRsp`'s output and return lists
    are at 1 and 7, under the obfuscated names `TakeAllForgeOutputRsp`'s lists carry. The ids and
    numbers only the single-file export holds were read from the client's cmd id getters and
    readers. `FunitureMakeMakeInfoChangeBatchNotify` (20331) stays out: official sends the single
    notify after each take.
  - Golden tests seen failing first; the regenerated `cmd_home.proto` matches the hand edit, and
    only the overrides' lines were kept elsewhere.
- [11-25-2026] (11:39:26) `fix/proto-v72-home-resource-fields`, in-game failure B-26 (the Trust
  Rank jar label read the companionship exp store with value and limit swapped), from static
  analysis of the 7.2 client:
  - `HomeResource`: `store_value` 1, `store_limit` 7. The reader puts 1 at 0x20 and 7 at 0x1C;
    the page's jar label prints 0x20 first and calls the store full when it equals 0x1C (or a
    home level row's limit before any notify), and the take reply handler divides the taken
    amount by 0x1C. AstaPS had them swapped.
  - `HomeResourceNotify`: `home_coin` 2, `fetter_exp` 6. The home module keeps a clone of the
    notify; the realm currency label and the 3464 sender read its store at 2, the 1980 sender
    and the 3653 handler's redraw the store at 6. AstaPS had them swapped.
  - `HomeResourceTakeHomeCoinRsp` is 1322 (`home_coin` 9, `retcode` 11) and
    `HomeResourceTakeFetterExpRsp` 3653 (`fetter_exp` 10, `retcode` 3): the 1322 handler uses the
    value the 3464 sender kept and redraws the realm currency label, and each reply's resource
    carries the obfuscated name of the notify field it pairs with. The requests stay 3464 and
    1980.
  - Golden tests seen failing first, `HomeResourceNotify` pinned with B-26's stores; the
    regenerated `cmd_home.proto` matches the hand edit.
- [11-25-2026] (11:49:00) `fix/proto-v72-gcg-unlock-and-make-help`, from static analysis of the 7.2
  client:
  - Base gains `GCGWorldChallengeUnlockNotify` (1809, `unlock_id_list` 1, official 3.4's shape)
    and `TakeFurnitureMakeAllRsp.make_id_list` (5); lock blessed.
  - `GCGWorldChallengeUnlockNotify` is 7.2 5231 with `unlock_id_list` at 10: the card game
    module's dispatch routes 5231 to a handler that adds each listed id not yet held to the same
    unlocked world challenge list `GCGLevelChallengeNotify` fills, then refreshes the challenge
    pages; the class's reader puts its only field, a repeated uint32, at 10. The module's other
    unclaimed notify, 4888, is likely `GCGLevelChallengeDeleteNotify` (not mapped).
  - `TakeFurnitureMakeAllRsp` field 5 is `make_id_list`: Starlight-Protocol's 6.5 name for the
    reply's repeated uint32; the 7.2 reader stores it (packed and unpacked tags) and the claim-all
    handler never reads it. Open Shen names it in `names.toml` (guessed).
  - Not recovered: `FurnitureMakeHelpReq` and `FurnitureMakeHelpRsp`. The craft page's empty
    senders (5161, a button with telemetry type 5, and 7994, sent once per page open when a list
    is empty) and two unclaimed home-module ids (2237, 28289) are the candidates; none was logged
    and none could be tied to the help by its handler. `FurnitureMakeBeHelpedNotify` already has
    9956. 28172, logged after each home entry, is likely `HomeGetBasicInfoReq`.
  - `ServerUpdateGlobalValueNotify` is still handled by the 7.2 client: its cmd id getter returns
    26688 and the entity message dispatch routes 26688 to a handler that looks the entity up by
    `entity_id` and applies `key_hash`, `value`, `delta` and `update_type` to its global values
    (plan 044).
  - Golden tests seen failing first; only the overrides' lines of the regenerated protos were kept.
- [11-25-2026] (12:51:30) `fix/proto-v72-gcg-delete-and-home-basic`, from the maintainer-supplied
  7.2 version dump and static analysis of the 7.2 client:
  - Base gains command 1810 for `GCGLevelChallengeDeleteNotify` (official 3.4's
    `level_id_list` at 1); lock blessed. `HomeGetBasicInfoReq` already had 843.
  - `GCGLevelChallengeDeleteNotify` is 7.2 4888 with `level_id_list` at 6. The dump lists 4888 as
    an obfuscated class whose only field is a repeated uint32 at 6; its cmd id getter returns
    4888, the class's reader takes tags 48 and 50 (field 6) into that list, and the card game
    module's dispatch routes 4888 to a handler that looks each id up in the level data, empties
    its finished challenge list and refreshes the challenge pages: official
    `GCGLevelChallenge::notifyChallengeDelete` after `removeLevelData`.
  - `HomeGetBasicInfoReq` is 7.2 28172, empty in the dump as in official 3.4. Its cmd id getter
    returns 28172 and its only sender is called by the `HomeBasicInfoNotify` (27499) handler,
    once per home entry (a flag the handler clears), and by the `HomeGetArrangementInfoRsp` (8885)
    handler after it stores the current scene's arrangement. Official answers it with
    `HomeBasicInfoNotify` alone.
  - Golden tests seen failing first; the regenerated `cmd_gcg.proto` and `cmd_home.proto` differ
    from the previous output by these two messages only, kept by hand.
- [11-25-2026] (18:20:30) In-game fail B-27 on `fix/proto-v72-home-leave-request`, from static
  analysis of the 7.2 client and the tester's gate trace; settles open question 7 and drops
  `ChangeWorldToSingleModeReq` from question 5:
  - `BackMyWorldReq` is 28289, empty: the client logged it three times for the realm's "Leave the
    Serenitea Pot" (a pot placed inside the realm) and nothing else. Its senders are the two that
    skip it in a Beyond edit dungeon, as the 6.7 client's `BackMyWorldReq` senders do (the mp
    module's, also called once `PlayerGetForceQuitBanInfoRsp` finds no ban), and the home
    module's, which the placed pot's interaction calls for its leave option after the transition
    effect (its enter option sends the home entry instead). The client's `BackMyWorldRsp` (606)
    handler refreshes the home module. 28289 is not `FurnitureMakeHelpReq`, which stays
    unrecovered (11:49:00 entry).
  - `ChangeWorldToSingleModeReq` is 6686, empty, mapped as `BackMyWorldReq` until now: its only
    sender skips it, unless the player is in another player's world, while the mp module's
    stored quit time is not yet past, the time the `ChangeWorldToSingleModeRsp` (20525) handler
    stores from `quit_mp_valid_time`. The co-op menu sends it for a guest's leave and the host's
    "Return to Single-Player", as the ticked co-op checks saw.
  - Golden tests seen failing first; only the overrides' lines of the regenerated `cmd_scene.proto`
    were kept. The generator's bun tests could not run here (`protobufjs` not installed).
- [11-25-2026] (16:00:00) On `feat/feature-codex-and-home-costume-entry`, from static analysis of
  the 7.2 client: `BatchBuyGoodsReq` is 1447, which the dump lacks.
  - Its cmd id getter returns 1447. Its writer puts the goods list behind tag 90 (field 11) with
    the `BuyGoodsParam` parser `BatchBuyGoodsRsp` reads at 12, a uint32 behind 104 (field 13) and
    another behind 72 (field 9). The shop module's two senders set the list and field 13 to the
    shop type and never field 9, which stays unmapped: a generic batch buy taking the shop type
    and parallel goods and count lists, and the Beyond exchange shop's coin buy (shop 103000).
  - Golden test seen failing first; `cmd_shop.proto` edited by hand with the three override
    entries. The generator's bun tests could not run here (`protobufjs` not installed).
- [11-25-2026] (17:46:33) `fix/proto-v72-gcg-skill-preview`, from static analysis of the 7.2
  client:
  - `GCGSkillPreviewNotify` (20893) and every message it nests are read from their 7.2 parsers,
    reached from the command's handler, and named through the client's preview copy and display.
    The notify takes the switch previews at 10, the play card previews at 13 and the skill
    previews at 14; the preview info's reaction map at 12, token map at 7, HP map at 14, extra
    info at 10, removed cards at 11, switched characters at 8, added cards at 4 and the skill at 2.
    The inner HP, reaction, element reaction, token, card, onstage change, extra info, switch and
    play card messages are mapped in full.
  - The source and target element lists of a reaction (7 and 14), the target and source guids of
    a switch preview (7 and 10) and an element reaction's fresh and source lists (8 and 12) come
    from how the client draws them, not from a name; GCG-68's hover check confirms them.
  - Left unmapped, with no official 3.4 field: notify lists 1 and 11, and the preview info's map
    at 5 and `uint32` at 9.
  - B-30: `HomeMarkPointSceneData` had its two `Vector`s swapped. The parser reads 9 and 13 into
    the members the realm map draws as `MarkHomeworldSafePoint` (632) and `MarkHomeworldDjinn`
    (611), so `safe_point_pos` is 9 and `teapot_spirit_pos` is 13 (the 05:48:05 entry had them
    the other way round).
  - Golden tests seen failing first; `cmd_gcg.proto` and `cmd_home.proto` edited by hand with
    their override entries.
- [11-25-2026] (21:14:30) `feat/proto-v72-preview-and-session-recoveries`, from static analysis of the 7.2 client:
  - `GCGSkillPreviewNotify`'s list at 11 is a per-target skill preview (base
    `GCGSkillPreviewTargetInfo`, new: the preview at 1, `target_card_guid` at 12). The 20893
    handler stores each one keyed by `(skill_id << 32) | target_card_guid` and the hover lookup
    reads that key with the hovered card, 0 for a skill with no target choice; the list at 14 is
    never read, which is why GCG-68 drew no number. Left unmapped: the list at 1 (same shape,
    read the same way) and the wrapper's `uint32` at 14.
  - `GetHomeLevelUpRewardReq` and `Rsp` get base commands 1811 and 1812 and map to 4857
    (`level` 9) and 2562 (`level` 13, `retcode` 10).
  - The periodic empty 6151 and 2343 are the leave requests of the client's two pathfinding
    services (the flyer's and the walker's): new base `ToTheMoonLeaveSceneReq`/`Rsp` (1815,
    1816; 6151 and 6112) and `PathfindingLeaveSceneReq`/`Rsp` (1813, 1814; 2343 and 2359), each
    reply a lone `retcode` at 9. The client resends every 3 s until a 0 answers; it sends the
    first once its idle interval passes, which starts at 1800 s, so something shortens it on
    MAIN23 (not found).
  - `PlayerLogoutReq` (22252) has two senders in the 7.2 client and neither has a caller, so no
    client action sends it; Exit to Desktop closes the connection (PRO-187).
  - Access cards 121615 to 121620: no 7.2 request carries them; the client only shows the access
    card dialog when a `NOTIFY_UPGRADE_ITEM` material arrives. The upgrade is server data
    (`079#access-card-upgrades`).
  - Golden tests seen failing first; the v72 protos edited by hand with their override entries,
    which the generator reproduces.
- [11-25-2026] (22:23:28) `feat/proto-v72-combat-and-preview-leftovers`, from static analysis of the 7.2 client:
  - 26877 is the 7.2-only `EvtAnimatorParameterListNotify` (new base 1823): the animator
    component's tick sends its changed parameters in one batch for an entity the client has
    authority over (the pairs at 3, `entity_id` at 7), and the receiver applies it only to an
    entity it has no authority over. It carries no forward type and no cache flag (CMB-163).
  - 26018 is `SetEquipLockStateBatchReq` (new base 1824; `is_locked` at 1, the guids at 13),
    sent by the refine page's Auto Add prompt; `SetEquipLockStateBatchRsp` (1825) is 26917
    (`retcode` 14, `is_locked` 4). The client shows the retcode when nonzero (ACC-288).
  - 27330 is `AvatarPriorityListNotify` (new base 1826; avatar id lists at 1 and 8). Only its
    handler creates the player module's two lists the crafting bench's character pick reads, so
    the bench page's set-up threw on a null list until the server sent it (L12-1, ACC-287). What
    the official server lists there is not recovered (056 client recovery).
  - `GCGSkillPreviewNotify`: the 20893 handler hands lists 1 and 11 to the same store, read the
    same way, so list 1 stays unmapped with nothing new to fill; the wrappers' `uint32` (14 in
    list 11, 3 in list 1) has no reader. The preview info's map at 5 (values a message with a
    `uint32` at 4) and `uint32` at 9 are copied into the preview model, whose readers are
    inlined and were not traced: still unmapped, no meaning recovered.
  - 6151: the client's flyer pathfinding state and last-request time are statics that survive a
    relog, so a session that logs in again without a new `ToTheMoonEnterSceneReq` sends the
    leave once 1800 s pass since the last request of the earlier session. MAIN24 predates the
    6151 answer, so the 3 s resend followed; current main answers it, no change needed.
  - Undecodable sweep of the last two days' server logs, still unmapped after this change (count):
    27372 (6272), 22110 (3665), 9469, 7253, 5863, 1419 (2353 each), 3486 (1153), 24181 (1146),
    2280 (1146), 28013 (871), 29625 (582), 9194 (130), 4986 (103), 3385 (50), 4804 (38),
    8527 (37), 4715 (20), 23788 (19), 6735 (18), 7526 (17), 27899 (9), 23169 (8), 21034 (6),
    754, 29337, 25332 (4 each), 28563, 21879 (3 each), 26906 (2), 4942, 3516, 28016 (1 each).
    27372 is a client data query (a packed `uint32` list at 13, sent for ids missing from a
    player module dictionary) whose answer was not found; 22110 (a `uint32` at 9) not traced.
  - Golden tests added with the overrides; the v72 protos edited by hand with only the override
    hunks of a regenerated tree. The generator's bun tests pass.
- [11-26-2026] (00:18:12) `feat/proto-v72-page-close-and-refine-batch`, from static analysis of the
  7.2 client; no protocol change:
  - ACC-288 (MAIN27): the refine page's Auto Add prompt callback (0x14AEB2EB0) sends 26018 with the
    guids of the page's pending materials (its list at 0x398) and `is_locked` false, and nothing
    else. The 26917 handler (0x153CC0390) shows a nonzero retcode, then raises client event 1719
    carrying `retcode == 0` and the reply's `is_locked`. Three listeners take 1719: two show the
    locked or unlocked toast, and the refine page's (0x14AEAE6E0) adds every pending material to
    the slots and refreshes, but only when the first is true and `is_locked` false. Official
    3.4's single lock sends `StoreItemChangeNotify` per equip before its reply; Open Shen sends one
    for the batch before the reply, then the reply with retcode 0 and `is_locked` false, which
    meets that condition. No reply field or notify is missing, so the server is unchanged; what
    left the slots empty is not recovered (a runtime trace of the listener at 0x14AEAE6E0 settles
    it).
  - The packets sent together on closing the weapon pages (2353 each in the 11-25 logs) are all
    raised by one client event, 474, and none waits on a reply; log-only:
    - 1419 (`JJNGDJLBHND`): `UiSettingInputTypeNotify` under Starlight's 6.5, 6.6 and 7.0 names,
      its only field the input type enum at 1 (1 keyboard, 2 controller, 3 touchscreen), sent by
      the input manager's static sender (0x147F1D550). Not in official 3.4.
    - 7253 (`NKKCCGBIIGF`, empty): sent by `BIFEPDKPFIC` (0x151751230) on event 474 alone.
    - 5863 (`JOLFONBCHEC`, empty): sent by `HPHKGCMFCLJ` (0x153A0F310) on event 474.
    - 9469 (`LNPNAAMKGKE`, a string at 12, a `uint32` at 10): `FJOHFDELEEC` sends it with an id
      and a text (0x1513898F0), and once more empty (0x151F07750, from the quest module) with the
      id it holds, which is 0 here, and clears its dirty flag.
  - 22110 (`HDIOLGAJPBK`, a `uint32` at 9): sent by `OHDINDGBLPP` (0x1534714D0) from two state
    classes of `GAIKGNALKMG`; no reader of a reply found. Log-only.
  - 27372 (`JNHKKDCKIMO`, packed `uint32` at 13): the quest module's sender (0x153A3C3C0) sends
    every id it is given when any is missing from a static dictionary, whose rows the quest
    module reads as a total for a progress percent (0x153A2D6C0); another quest module request
    (0x153A3F300) lists that dictionary's keys. What fills the dictionary is not recovered, so
    the reply stays unknown. Log-only.
- [11-26-2026] (03:43:27) `fix/player-core-mora-exp-popup-and-focus-field`, in-game failure L6-19:
  the 7.2 `EvtAvatarEnterFocusNotify`'s field 1 (an int32 the client sends as -1) is the dump's
  only int32 in the message, declared last (offset 0x34); base's only int32 is Starlight's
  `unknown_01` and the 7.0 message's int32 is at 1 too, so it maps to `unknown_01`. Official 3.4
  has no such field (13 fields, none an int32) and forwards the notify whole, as Open Shen does,
  so the guest now gets it back. Its meaning is not recovered. Golden test
  `v72_enter_focus_carries_the_7_2_int32_at_1_as_sent`, seen failing first; the PRO-49 check is
  reworded, not run.
- [11-26-2026] (03:55:09) Client recovery on `fix/feature-widget-detector-hint-and-cooldown` for
  in-game B-9 and CAT-3 (072, nothing for 079):
  - Base gains `WidgetClientDetectorInfo` (`config_id_list` 1) and `ClientDetectorResult`
    (`is_success` 1, an Open Shen name, guessed), the oneof members
    `QuickUseWidgetReq.client_detector_info` (7) and `QuickUseWidgetRsp.client_detector_result`
    (6); lock blessed. v72 maps them at 18636 (configs at 2) and 9577 (success at 6): the dump
    names both members and the comparer the two messages and the list; the bool's override cites
    the client detector's use callback, which reads it as found or missed.
  - `OneoffGatherPointDetectorData`'s scene at 4 is what the 7.2 Rsp handler files the hint's map
    mark under; the uint32 at 1 is copied into the mark unread on that path and stays unmapped.
  - Golden tests seen failing first.
- [11-26-2026] (04:50:18) `fix/feature-gcg-deck-share-code`, in-game note O-1: the deck
  builder's View Sharing Code sends 27768 with a base64 string at 1 and spins until its answer.
  Static analysis of the 7.2 client: the deck system module's code step packs the deck into
  bytes, sends their base64 in the class the 27768 getter belongs to and sets a waiting flag; the
  module's dispatch hands 5218 to the handler that clears it, keeps the string at 11 on retcode 13
  being 0 and resends a changed code on `GCG_DS_DECK_CODE_ILLEGAL`. Mapped as the Open Shen names
  `GCGDSDeckCodeReq` (base 1837, code 1) and `GCGDSDeckCodeRsp` (base 1838; 7.2 code 11, retcode
  13), guessed from the `GCG_DS_DECK_CODE_*` retcodes. Golden test
  `v72_deck_code_req_is_27768_answered_on_5218_with_the_code_at_11`, seen failing first; PRO-303's
  check not run. The dump's other pair with the same string name (7984, answered on 9237 by the
  same module) stays unmapped.
- [11-26-2026] (09:10:00) `fix/proto-v72-vehicle-info-fields`, in-game failure L3-4: the 7.2
  `VehicleInfo` is `member_list` 1, `owner_uid` 2, `cur_stamina` 3, as the shared numbering, plus
  three post-3.4 fields: an entity id at 4, a float at 5 and `anim_hash` at 6 (named in the
  version dump; the 7.0 dump names 4 `transform_entity_id` and 5 `cur_phlogiston`, and 6.5, 6.6
  and 7.0 number all six the same). `VehicleMember` keeps 1 to 3 and `SceneGadgetInfo` keeps
  `vehicle_info` at 46. Official 3.4 fills none of 4 to 6, so they stay unmapped: an entity id
  would move `VehicleInfo` out of the shared `define.proto` for no wire change. Golden test
  `v72_vehicle_info_keeps_the_shared_numbering_at_gadget_46`; it passes without a mapping change,
  as a pin. L3-4 is not a field mapping (048 Progress).
- [11-26-2026] (04:58:26) `fix/proto-v72-scene-entity-motion-field`, in-game failures L3-4 and
  L10-5: the 7.2 `SceneEntityInfo` has a message at 25 that Open Shen never sent. Base gains
  `InterpolateMoveInfo` (`entity_id` 1, entity id marked, `pos` 2 and `rot` 3 as `Vector3Int`,
  `state` 4, `scene_time` 5) and `SceneEntityInfo.interpolate_move_info` (24); lock blessed. The
  names are Starlight (kitkat-multiverse)'s 7.0 ones (`names.toml`); the 7.2 version dump has the
  message at 25 with those five fields named at those numbers. Its `ref_id` 6, `params` 8 and
  three unnamed fields (a uint32 at 7, two `Vector3Int` at 9 and 10) stay out: nothing fills them.
  AstaPS fills 1 to 4 on avatar, monster, NPC, vehicle and item appears, position and rotation
  times 1000 rounded (039 Progress). Golden test
  `v72_scene_entity_info_carries_the_int_motion_at_25_with_its_named_fields`, seen failing first.
  The scale is AstaPS's; the 7.2 client's reader was not read. In-game checks under WLD-291 and
  FEA-348, not run.
- [11-26-2026] (05:54:38) `fix/world-scene-int-motion-scale`, the 7.2 client's reader of
  `InterpolateMoveInfo` (PRO-304), from static analysis of the 7.2 client. No code change.
  - The scale holds. The client's int vector reader divides each axis by a static float its class
    constructor sets to 1000, `x` from field 1, `y` 2, `z` 3. Rotation is Euler degrees: each axis
    over 1000, then to radians, then to a quaternion. Thousandths rounded, as filled, match.
  - The appear path never reads 25. `SceneEntityAppearNotify` dispatches each entity on its
    `entity_type`; the avatar (own and other), monster and gadget create paths place the entity
    from `motion_info` 4 and never load 25. So 25 does not take precedence over `motion_info`,
    `scene_time` 0 on an appear is never looked at, and the fill is a harmless hint, kept as
    AstaPS sends it. It is not expected to fix L3-4 or L10-5.
  - Where the client does read one: a standalone `InterpolateMoveInfo` from the combat invoke
    path is looked up by `entity_id` 1 and queued on that entity's move sync: `pos` 2, `rot` 3,
    `state` 4 (states 29 to 33 remapped), `scene_time` 5 kept as the sample time, `ref_id` 6
    makes the position relative to that entity and is cleared when 0, with 7 and `params` 8
    carried along. `AttackResult`'s copy is read the same way.
  - The NPC (`entity_type` 3) branch of the appear dispatch and the `SceneEntityMoveNotify` (1647)
    handler have no native body in the 7.2 client: both only forward to the client's hotfix patch
    layer, so whether NPCs are created from an appear, or field 8 of the move notify is read,
    cannot be seen statically. That bears on L10-5 more than 25 does.
- [11-26-2026] (06:25:04) From 048's WLD-263: `EvtCreateGadgetNotify` gains
  `sight_group_with_owner` 8, `is_true_life_time_by_owner` 1817 and `life_by_owner_type` 126,
  read statically from the 7.2 client: the create sender copies three gadget entity flags and the
  life type into the class, the writer puts them at 8, 1817 and 126, and the gadget factory stores
  its arguments there in the order the 2.8 client's named factory gives `sightGroupWithOwner` and
  `lifeByOwnerV2`; the CreateGadget action passes its config's sight group flag, true for 1817
  whenever either life flag is set, and `V3` or `V2` for 126 (AstaPS agrees on 126). Bools 11 and
  914 are the factory's async load and peer flags and stay unmapped. Golden test
  `v72_evt_create_gadget_notify_carries_the_owner_rules_at_8_1817_and_126`, seen failing first.
  Client recovery, not mapped: `EvtDestroyServerGadgetNotify`. 29377 carries one entity id at 9,
  sent for a server entity by a collider component that destroys a client entity locally instead,
  but `EntityAiKillSelfNotify` is the other unmapped one-entity-id notify and nothing tells them
  apart.
- [11-26-2026] (08:07:28) From 048's WLD-263 and WLD-371: `EvtCreateGadgetNotify` gains `room_id`
  1, which the create sender fills from a room lookup on the gadget's position, and
  `is_peer_id_from_player` 914, the gadget factory's peer flag; AstaPS names both. 11 (the async
  load flag) stays unmapped, as nothing here reads it. Golden tests
  `v72_evt_create_gadget_notify_carries_the_room_at_1` and
  `v72_evt_create_gadget_notify_carries_the_peer_flag_at_914`, seen failing first.
- [11-26-2026] (09:10:55) Client recovery batch on `fix/proto-v72-recovery-batch-1`, static analysis of the 7.2 client, each
  value with its evidence in `overrides.json` and a golden test seen failing first:
  - `ArenaChallengeMonsterLevel`: `arena_challenge_id` 1, `arena_challenge_level` 2 (the
    activity module's level start sender writes its id argument to 1; also the 3.4 numbering).
    The 7.2 client has no `StartArenaChallengeLevelReq` or `Rsp`: 7.1's 26836 and 21838 lost
    their classes, and the arena levels start on a newer pair (21238 and 1151, answered on 28646
    and 8517), left unmapped as no base message matches them.
  - `GetScenePointRsp` (28627): `to_be_explore_dungeon_entry_list` 3,
    `not_explored_dungeon_entry_list` 5, `not_interact_dungeon_entry_list` 10 (the map module's
    handler fills the scene's to-be-explored and not-explored entrance maps from 3 and 5, which
    `DungeonEntryToBeExploreNotify` moves an entrance between, and raises the Domains tab flag
    from 10). `InteractDailyDungeonInfoNotify` is the empty 23788, sent by the Domains tab as it
    clears that flag. `GetDungeonEntryExploreConditionReq` is 22287: `scene_id` 1,
    `dungeon_entry_config_id` 4, `dungeon_entry_scene_point_id` 5, sent only for a not-explored
    entrance.
  - Card game arena: `GCGSetArenaDeckReq` 22792 (`schedule_id` 4, `deck_id` 15) and its
    `Rsp` 29778 (`deck_info` 15, `retcode` 3, `schedule_id` 8); `GCGArenaDeckInfo`
    (`card_list` 7, `character_card_list` 10, `name` 13, `is_set` 11);
    `GCGStartArenaChallengeReq` 29268 and `GCGCancelArenaChallengeReq` 24035 (`schedule_id` 5
    each), answered on 27846 (detail 13, `retcode` 9) and 22671 (detail 9, `retcode` 11);
    `GCGArenaScheduleDetailInfo` `character_card_list` 2, `is_in_challenge` 13,
    `schedule_id` 14, `deck_info` 15. Base gained command numbers for the four arena
    challenge messages, `GCGPickSelectReq`, `GCGPickConfirmReq` and
    `EvtDestroyServerGadgetNotify`, which it did not mark as commands.
  - Card game PvE and picks: `GCGPVEStartGameReq` 330 (`affix_list` 10, `level_id` 1,
    `game_id` 5, the last absent from the 7.2 version dump and read from the writer);
    `GCGSettleNotify`'s `pve_activity_settle` 1481 with `GCGPVEActivitySettle` (`score_list`
    13, `level_id` 3, `is_new_record` 9); `GCGPickSelectReq` 23608 (`pick_list` 8) and
    `GCGPickConfirmReq` 8159 (`cur_pick_list` 3).
  - `EvtDestroyServerGadgetNotify` is 29377, `entity_id` 9. Its only sender is the component
    the gadget factory attaches, so it is a gadget message; official 3.4 takes
    `EntityAiKillSelfNotify` for a monster alone. No 7.2 sender of `EntityAiKillSelfNotify` was
    found.
  - Not recovered: `GCGArenaSettle` (two uint32 at 3 and 11, shared with the schedule detail's
    4 and 5; which is the win count is not settled), so `arena_settle` (512) stays out; the
    schedule detail's other uint32 (1, 6, 8, 12); `GCGPickDetailReq` and `GCGPickGiveUpReq`
    (empty requests 26712 and 23809 from one main screen prompt are the candidates); and
    `JourneyStartPickGameReq` and `JourneyInvitePickGameReq`, whose 7.2 classes the activity
    module still builds but give no command id.
- [11-26-2026] (08:51:59) From 055's L15-5: `ItemAddHintNotify` gains `is_general_reward_hidden`
  at 7, read statically from the 7.2 client: the dump puts field 7 at the class's 0x32, and the
  hint handler (0x153CB56E0) tests that byte once its popup list is filled and, when set, skips
  the whole per-reason popup dispatch (a reason 2 hint left false fires the centre Obtained
  popup, as a runtime trace of the handler confirmed). The other three bools (12, 13 and 14 at
  0x30, 0x31 and 0x33) stay unmapped. Golden test
  `v72_item_add_hint_notify_hides_the_general_reward_at_7`, seen failing first.
- [11-26-2026] (09:33:49) For L16-3 (WLD-53, WLD-357), read statically from the 7.2 client's
  `ForceDragAvatarNotify` handler (the level module's, entered through the hotfix patch check
  every method has): a set bool 11 clears the module's drag sum and returns; otherwise, with the
  local avatar found and `CONST_VALUE_FORCE_DRAG_BACK_PARAM` value 0 above zero, a drag whose
  `motion_info.pos` is more than value 1 from the avatar adds `min(u64 8, 500)` to the sum, and
  once the sum passes value 0 times 1000 the handler clears it and sends 29057, a class with the
  same members, copied from the notify. The avatar is never moved on the client. The const row is
  `10, 20` in the 7.2 pack and is read by its id 231 at table load. So 8 is `delta_time_ms` and 11
  `is_first_valid` (official `Avatar::checkMoveSpeed` sends a bare `is_first_valid` on the first
  valid move), and 13, the class's other u64, is `last_move_time_ms` by elimination (likely; only
  copied); bool 1 stays unmapped. 29057 is official 3.4's `ForceDragBackTransferNotify` (3.4
  sends it empty from the same place and answers it with `beginEnterScene(ENTER_GOTO,
  VISION_MEET, ENTER_REASON_FORCE_DRAG_BACK)`): the base message becomes command 1846 (1839 to
  1845 are taken by an open branch), empty as in 3.4, since the server reads none of the 7.2
  copy. `entity_id` and `scene_time` stay as mapped; the handler reads neither. Golden tests
  `v72_force_drag_avatar_notify_carries_the_drag_timing_at_8_11_and_13` and
  `v72_force_drag_back_transfer_notify_is_29057`, seen failing first.
- [11-26-2026] (11:40:00) `fix/proto-v72-field-audit-batch-2`, PRO-148's next batch over the
  11-21-2026 (23:39:01) list of 156, server-sent traffic first, all from static analysis of the
  7.2 client. A field is settled by the reader of its offset (a handler, a component's apply
  method, a list sorter), or by its obfuscated name: one real name has one obfuscated name in
  every class, so a field whose name matches a client-checked field of another class is that
  field, and the last same-typed field of a group then takes the one remaining number. Evidence
  for the handler-read fields is pinned in `overrides.json`.
  - Fixed, golden tests seen failing first: `EntityFightPropChangeReasonNotify` (2257) gains
    `change_hp_debts` at 11. The HP component's apply method takes, for prop 2004
    (`FIGHT_PROP_CUR_HP_DEBTS`), the enum at 11 as the debt change reason and the float at 14
    (`paid_hp_debts`) beside the delta; the dump's type for 11 holds exactly `ChangeHpDebts`'
    values. The server already set it, so the debt reason now reaches the client (CMB-72). Golden
    test `v72_entity_fight_prop_change_reason_notify_carries_the_debt_reason_at_11`.
  - Fixed: `AvatarFetterLevelRewardRsp` (21503). The 7.2 reward display walks the repeated
    uint32 at 9 and looks each value up in the reward table; the class's `reward_id` (12) is not
    read there. Base's `unknown_01` becomes `reward_id_list` (Starlight-Protocol's 6.6 and 7.0
    name, `names.toml`, lock blessed), mapped at 9, and the server lists the granted reward there
    (player-core `the_reward_list_names_the_reward_only_once_it_is_granted`; ACC-160). Official
    3.4 has only `reward_id`, which it always fills; the list is filled on a granted claim only,
    so a refused claim shows no reward. Golden test
    `v72_avatar_fetter_level_reward_rsp_lists_the_rewards_at_9`.
  - Checked by their readers, no change (28): `EntityFightPropChangeReasonNotify` (delta 10 for
    every prop, `change_hp_reason` 2 on CUR_HP, `reason` 1 on the others, `entity_id` 8 the
    handler's lookup key; `prop_type` 15 by name, shared with three prop reason notifies; 3
    unmapped and unread), `WorldPlayerDieNotify` (`die_type` 5; the monster id only on oneof case
    8; 10, 11 and 15 are copied into the death info, 14 unread; official 3.4 fills only the die
    type and the oneof, so `murderer_entity_id` stays unmapped), `EnterScenePeerNotify` (the
    token 11 checked, 10 stored as the local peer and paired with the local player, 4 stored
    apart), `AvatarPromoteGetRewardRsp` (9 looked up in the reward table, retcode 15),
    `AvatarFetterLevelRewardRsp` (with the fix; `reward_id` 12 by name from the promote reward,
    `fetter_level` 8 by elimination), `QuestDestroyNpcRsp` (no field read), `GetAllMailRsp`
    (retcode only), `AdjustWorldLevelRsp` (8 to the module's ulong cooldown, 12 to its level),
    `SceneAreaWeatherNotify` (3 looked up as the area with the current scene, 9 beside it, 6 the
    clamped transition; 10 unread), `UnlockPersonalLineRsp` (retcode 5, line id 8),
    `FinishMainCoopRsp` and `EnterWorldAreaRsp` (retcode only), `StoreWeightLimitNotify` (limits
    set per item type: 1 relics, 9 weapons, 14 materials, 5 furniture; `store_type` 6 picks the
    store), `PlayerApplyEnterMpNotify` (only the applicant at 5), `CardProductRewardNotify` (4 in
    the slot `PlayerRechargeDataNotify` keeps the card's remaining days in, 14 beside it),
    `DailyTaskDataNotify` (6 subtracted from the daily total, 4 the score reward),
    `WorldOwnerDailyTaskNotify` (3 in the slot `DailyTaskFilterCityRsp` fills with its city; 8
    unread), `TowerEnterLevelRsp` (6 and 10 in the slots `TowerAllDataRsp` fills from the
    client-checked `cur_floor_id` and `cur_level_index`), `TowerLevelStarCondNotify` (only the
    cond list; 7 and 12 share the names of the floor and level just checked), `TowerFloorRecord`
    (2 keys the floor table), `SalesmanTakeRewardRsp` (retcode 11 only; 1 by name),
    `HuntingRevealClueNotify` (2 in the clue count slot the hunt start zeroes, 1 to the clue
    marker; 7 unread), `ActivityWatcherInfo` (the sorter keeps an entry open while 14 is below
    2), `ActivityScheduleInfo` (5 keys the activity table; 11 by elimination), `UseItemRsp` (6
    looked up in the item table; the rest by name and elimination), `SealBattleProgressNotify` (5
    looked up as an entity; 11 and 12 by name), `AddAranaraCollectionNotify` (13 selects the
    per-type listener), `WeaponAwakenRsp` (4 checked as a weapon guid, 7 as an avatar guid; the
    size calc pairs the map handed to the weapon with 13).
  - Checked by name and elimination, no change (32):
    `AddNoGachaAvatarCardNotify`, `AvatarExpeditionItemData`, `BattlePassRewardTag`,
    `CityReputationHuntInfo`, `CityReputationInfo`, `DraftGuestReplyInviteNotify`,
    `DraftGuestReplyTwiceConfirmNotify`, `DraftOwnerInviteNotify`, `DraftOwnerStartInviteRsp`,
    `DraftOwnerTwiceConfirmNotify`, `DungeonEntryInfo`, `FurnitureMakeCancelReq`,
    `FurnitureMakeData`, `GeneralMatchInfo`, `GetCityHuntingOfferRsp`, `GetSignInRewardReq`,
    `HomeBlockFieldData`, `HomeBlockSubFieldData`, `HomePlantWeedReq`, `NpcTalkReq`,
    `PlayerEnterDungeonReq`, `PlayerLocationInfo`, `PlayerRoutineInfo`, `PlayerStartMatchRsp`,
    `QuestDestroyNpcReq`, `SalesmanTakeRewardReq`, `Shop`, `WatcherEventNotify`,
    `WeekendDjinnInfo`, `WidgetCreateLocationInfo`, `WidgetSlotData`, `WorldRoutineTypeInfo`.
  - Already settled by later entries, dropped from the list: `HomeBasicInfo`, `HomeResource`,
    `HomeResourceNotify`, `PlayerHomeCompInfo`.
  - Partly checked: `AvatarSkillDepotChangeNotify` (the avatar guid 14 is looked up, the size
    calc pairs each list and map with its tag, and all six go to one avatar setter, so which list
    is which rests on argument order only), `ItemGivingRsp` (retcode 10; one uint32 at 7 reaches
    the reply text, 7 against 14 not settled), `GachaWishRsp` (schedule 13 and type 10 by name;
    the three wish values go to a gacha record whose slots were not followed).
  - No server fill changed besides the friendship list: the server already fills every field the
    readers above take, and the unread ones are left as official 3.4 fills them.
  - Still unchecked (92): `AbilityAppliedModifier`, `AbilityInvokeEntry`,
    `AbilityInvokeEntryHead`, `Achievement`, `ActivityInfo`, `AddQuestContentProgressReq`,
    `AllWidgetDataNotify`, `AnchorPointData`, `AnnounceData`, `AvatarExpeditionBasicInfo`,
    `AvatarSatiationData`, `AvatarSkillDepotChangeNotify`, `BattlePassCycle`,
    `BattlePassMission`, `BattlePassSchedule`, `BlossomBriefInfo`, `BlossomScheduleInfo`,
    `ClientCollectorData`, `ClientScriptEventNotify`, `CodexDataFullNotify`,
    `CodexDataUpdateNotify`, `CombineReq`, `CombineRsp`, `CoopChapter`, `DailyTaskInfo`,
    `DoGachaReq`, `DoGachaRsp`, `DungeonEntryInfoRsp`, `EnterWorldAreaReq`, `ExecuteGadgetLuaReq`,
    `ExecuteGroupTriggerReq`, `FinishMainCoopReq`, `ForgeQueueData`, `FriendBrief`,
    `FurnitureMakeMakeInfo`, `GachaInfo`, `GachaItem`, `GachaWishRsp`, `GalleryStartNotify`,
    `GetAuthkeyReq`, `GetAuthkeyRsp`, `GetBattlePassProductRsp`, `GetGachaInfoRsp`,
    `GetOnlinePlayerInfoReq`, `GetPlayerTokenReq`, `GetPlayerTokenRsp`, `GivingRecord`,
    `HomeAnimalData`, `HomeAvatarRewardEventInfo`, `HomeBlockArrangementInfo`,
    `HomeBlockDotPattern`, `HomeFurnitureData`, `HomeLimitedShopInfo`, `HomeModuleComfortInfo`,
    `HomeNpcData`, `HomePlantFieldData`, `HomeSceneArrangementInfo`, `HuntingOngoingNotify`,
    `HuntingPair`, `Investigation`, `InvestigationMonsterInfo`, `InvestigationTarget`,
    `ItemGivingRsp`, `LevelupCityReq`, `LockedPersonallineData`, `MainCoop`, `MarkMapReq`,
    `OneoffGatherPointDetectorData`, `PersonalLineAllDataRsp`, `PingReq`, `PlayerCookReq`,
    `PlayerCookRsp`, `PlayerEyePointStateNotify`, `PlayerLoginReq`, `PlayerLoginRsp`,
    `PlayerMatchInfoNotify`, `PlayerMatchSuccNotify`, `ProductPriceTier`, `PullPrivateChatReq`,
    `PullRecentChatReq`, `SaveMainCoopReq`, `SceneEntityAiInfo`, `SelectWorktopOptionReq`,
    `ShopGoods`, `SocialDetail`, `TowerAllDataRsp`, `TowerCurLevelRecord`,
    `TowerLevelStarCondData`, `TowerMonthlyBrief`, `WidgetCoolDownNotify`, `WidgetReportReq`,
    `WorldRoutineInfo`
  - Next pass: the ability and AI messages (`AbilityAppliedModifier`, `AbilityInvokeEntryHead`,
    `SceneEntityAiInfo`) need their component readers followed further than one handler;
    `ActivityInfo`, `GachaInfo` and `DoGachaRsp` are large enough to take one pass each.
- [11-26-2026] (14:20:00) `fix/proto-v72-field-audit-batch-2`, PRO-148's third batch over the 92
  left by the entry above: ability and AI first, then entity, team, avatar and dungeon messages,
  the same method. The name check now also accepts a field of a message settled by an earlier
  pass (pinned, unshuffled or checked), not only a client-pinned one. Reader evidence is pinned in
  `overrides.json`.
  - Fixed, golden test seen failing first: `AbilityAppliedModifier.is_serverbuff_modifier` moves
    from 14 to 16. The modifier reader hands the enum at 16 (`NORMAL` 0, `SERVER_BUFF` 1, `SERVER`
    2, the type of `AbilityInvokeEntryHead`'s 15) with `instanced_modifier_id` to the modifier
    lookup and to the modifier constructor; the bool at 14 only picks which durability value an
    attached modifier starts from, and shares its name with the bool of
    `AbilityMetaModifierDurabilityChange`. `AbilityAttachedModifier` (6) and
    `AbilityMixinRecoverInfo` (10) give their enum the same name and now map it too; their 3.4
    bools (4 and 5) are gone. The server already set the flag for server buff modifiers and their
    mixins, so it now reaches the client (CMB-96). Golden test
    `v72_synced_modifiers_and_mixins_carry_the_server_buff_enum`.
  - Fixed: `PlayerEyePointStateNotify` (28986) maps `is_use_eye_point` 7, `is_filter_stream_pos`
    10 and `region_shape` 12. The handler applies the eye point when 7 is set and clears it
    otherwise, and the apply path switches on 12 minus one over the four cases of the region size
    oneof. Before, the use flag never arrived, so the 7.2 client cleared every eye point. The
    client keys its eye points by 15 and does not read 13 or 14, so the region entity id, config
    id and group id stay unmapped (PRO-34, WLD-360). Golden test
    `v72_eye_point_state_notify_carries_the_use_flag_and_shape`.
  - Checked by their readers, no change (7): `AbilityAppliedModifier` (5 the owner's instanced
    ability; 2 is 0 for the owner, else an entity lookup; 6 with the enum at 16 finds an existing
    modifier; 9 falls back to the owner; 1 bounded by the ability's modifier count; 12 and 15 the
    low and high halves of the server buff key; 3 and 4 the parent name and override),
    `AvatarExpeditionBasicInfo` (5 looked up in the expedition table, 12 by elimination),
    `TowerCurLevelRecord` (7 skips the level and its teams, 2 unread), `DailyTaskInfo` (14 looked
    up in the daily task table, 12 by name, 11 by elimination), `WidgetCoolDownNotify` (the size
    calc pairs 3 with the list whose ids the consumer turns into cooldown groups through the
    material lookup, 10 with the list it takes as groups), `ClientCollectorData` (4 kept per
    material and pushed to the open widget, 2 unread), `BattlePassMission` (4 minus one through a
    three-entry type table, 8 keys the mission, 9 by elimination).
  - Checked by name and elimination, no change (41): `AbilityInvokeEntry`,
    `AbilityInvokeEntryHead`, `Achievement`, `AddQuestContentProgressReq`, `AllWidgetDataNotify`,
    `AnchorPointData`, `AvatarSatiationData`, `AvatarSkillDepotChangeNotify`, `BattlePassCycle`,
    `BlossomScheduleInfo`, `CodexDataUpdateNotify`, `CombineReq`, `CombineRsp`,
    `DungeonEntryInfoRsp`, `EnterWorldAreaReq`, `FinishMainCoopReq`, `GalleryStartNotify`,
    `GetBattlePassProductRsp`, `GivingRecord`, `HomeAnimalData`, `HomeAvatarRewardEventInfo`,
    `HomeBlockArrangementInfo`, `HomeBlockDotPattern`, `HomeFurnitureData`,
    `HomeModuleComfortInfo`, `HomeNpcData`, `HuntingOngoingNotify`, `HuntingPair`,
    `Investigation`, `InvestigationTarget`, `ItemGivingRsp`, `LevelupCityReq`,
    `PersonalLineAllDataRsp`, `PlayerMatchInfoNotify`, `PlayerMatchSuccNotify`,
    `ProductPriceTier`, `SaveMainCoopReq`, `SelectWorktopOptionReq`, `TowerAllDataRsp`,
    `WidgetReportReq`, `WorldRoutineInfo`. `AvatarSkillDepotChangeNotify`'s lists and maps share
    their names with `SceneAvatarInfo` and `ProudSkillChangeNotify`; the head's ids share theirs
    with the modifier fields checked above.
  - Partly checked: `SceneEntityAiInfo` (11 gates the born position at 12; the size calc pairs the
    three maps with 3, 5 and 6, 5 shares its name with the threat-only message, 7 with
    `ClientAIStateNotify`, 8 by elimination; 3 against 6 is not settled, and the server fills
    neither).
  - Still unchecked (42): `ActivityInfo`, `AnnounceData`, `BattlePassSchedule`,
    `BlossomBriefInfo`, `ClientScriptEventNotify`, `CodexDataFullNotify`, `CoopChapter`,
    `DoGachaReq`, `DoGachaRsp`, `ExecuteGadgetLuaReq`, `ExecuteGroupTriggerReq`,
    `ForgeQueueData`, `FriendBrief`, `FurnitureMakeMakeInfo`, `GachaInfo`, `GachaItem`,
    `GachaWishRsp`, `GetAuthkeyReq`, `GetAuthkeyRsp`, `GetGachaInfoRsp`,
    `GetOnlinePlayerInfoReq`, `GetPlayerTokenReq`, `GetPlayerTokenRsp`, `HomeLimitedShopInfo`,
    `HomePlantFieldData`, `HomeSceneArrangementInfo`, `InvestigationMonsterInfo`,
    `LockedPersonallineData`, `MainCoop`, `MarkMapReq`, `OneoffGatherPointDetectorData`,
    `PingReq`, `PlayerCookReq`, `PlayerCookRsp`, `PlayerLoginReq`, `PlayerLoginRsp`,
    `PullPrivateChatReq`, `PullRecentChatReq`, `ShopGoods`, `SocialDetail`,
    `TowerLevelStarCondData`, `TowerMonthlyBrief`
  - Next pass: `AbilityIdentifier` (client-sent) gives its enum at 1 the server buff name too;
    mapping it would let 043's hit source search the server buff scope.
- [11-26-2026] (16:10:00) `fix/proto-v72-field-audit-batch-2`, PRO-148's fourth batch over the 42
  left by the entry above, the same method.
  - Fixed, golden test seen failing first: `AbilityIdentifier.is_serverbuff_modifier` (sent by
    the client in every `AttackResult`) maps at 1, the enum named like the head's 15 and the
    synced modifier's 16; the 3.4 bool at 3 is gone. 043's hit source now looks the modifier up
    in the server buff scope when it is set, as official (world-ability
    `a_server_buff_hit_finds_its_modifier_in_the_server_buff_scope`, CMB-24). Golden test
    `v72_ability_identifier_reads_the_server_buff_enum_at_1`.
  - Fixed: `GetGachaInfoRsp` (1508) maps `is_under_general_restrict` 14 and
    `is_under_minors_restrict` 1, the bools the dump names like `DoGachaRsp`'s 1715 and 1317; the
    handler stores both in the gacha module. The server sets the general flag under
    `[game.gacha] general_restrict` (FEA-25). The handler also stores 15 in the module slot
    `DoGachaRsp`'s handler fills from `new_gacha_random` (4), so `gacha_random` 15 is checked and
    `daily_gacha_times` 9 follows by elimination. Golden test
    `v72_gacha_info_rsp_carries_the_restrict_flags_at_14_and_1`.
  - Checked by name and elimination, no change (1): `DoGachaReq` (`gacha_random` 8 by the name
    just checked, `gacha_times` 4 by elimination).
  - Not settled, no reader found: `SceneEntityAiInfo` 3 against 6 (the info reader takes only 10;
    the maps' consumers sit behind a property whose callers static analysis did not reach), and
    the eye point region ids (the client keys its eye points by 15 and stores the whole notify;
    13 and 14 are never read, so nothing tells the entity id from the config or group id).
  - Still unchecked (40): `ActivityInfo`, `AnnounceData`, `BattlePassSchedule`,
    `BlossomBriefInfo`, `ClientScriptEventNotify`, `CodexDataFullNotify`, `CoopChapter`,
    `DoGachaRsp` (`new_gacha_random` 4 checked), `ExecuteGadgetLuaReq`, `ExecuteGroupTriggerReq`,
    `ForgeQueueData`, `FriendBrief`, `FurnitureMakeMakeInfo`, `GachaInfo`, `GachaItem`,
    `GachaWishRsp`, `GetAuthkeyReq`, `GetAuthkeyRsp`, `GetOnlinePlayerInfoReq`,
    `GetPlayerTokenReq`, `GetPlayerTokenRsp`, `HomeLimitedShopInfo`, `HomePlantFieldData`,
    `HomeSceneArrangementInfo`, `InvestigationMonsterInfo`, `LockedPersonallineData`, `MainCoop`,
    `MarkMapReq`, `OneoffGatherPointDetectorData`, `PingReq`, `PlayerCookReq`, `PlayerCookRsp`,
    `PlayerLoginReq`, `PlayerLoginRsp`, `PullPrivateChatReq`, `PullRecentChatReq`, `ShopGoods`,
    `SocialDetail`, `TowerLevelStarCondData`, `TowerMonthlyBrief`. Their open groups are copied
    into structs or tables whose consumers the handlers do not reach, or (the requests) are built
    by code with no setter or constructor call to anchor on.
- [11-26-2026] (17:24:07) For 066's L16-8 on `fix/feature-friend-online-state`, protocol branch
  `fix/proto-v72-beyond-player-info`: base gains `BeyondPlayerInfo` (`uid` 1, `online_state` 2,
  `world_type` 3, enums `OnlineState` OFFLINE/ONLINE and `WorldType` TEYVAT/BEYOND, as the 7.2
  client's enum members) and `GetBeyondPlayerInfoRsp.player_info_list` 3; v72 maps the list at
  12 (parser tag 0x62) and the info at 1 to 3, as the 7.2 version dump numbers them. The Beyond
  detail oneof at 11 stays out. `names.toml` gains the enums, `world_type` and the list (guessed).
  The v65, v66 and v70 trees already held the info under obfuscated enum names, which now pair
  with base only as `OnlineState` and `WorldType`, so those two enum names are renamed there.
  Test `v72_beyond_player_info_list_is_at_12_with_uid_online_state_and_world_type_at_1_to_3`.
- [11-26-2026] (14:15:22) `EvtCreateGadgetNotify` gains the fields official 3.4's
  `GadgetClientComp` copies and `createClientGadget` reads (048): `camp_type` 5,
  `camp_id` 14 and `is_peer_id_from_player` 914 from the 7.2 client's own creates (2, a camp id
  and true; AstaPS gives the same numbers), and `room_id` 1, `guid` 15 and
  `target_entity_id_list` 768 from AstaPS (`overrides.json`, source AstaPS). `is_async_load` stays
  unmapped (AstaPS has no number for it; the earlier static reading's bool at 11 is the lead), as
  does `target_lock_point_index_list` (AstaPS 763), which official 3.4 does not read. The v72
  `ClientGadgetInfo` already carries base numbers 1 to 9, as AstaPS does. Golden test
  `v72_evt_create_gadget_notify_carries_the_camp_room_and_targets`, seen failing first.
- [11-26-2026] (14:28:50) From 072's L17-4: `WidgetReportReq` gains `is_client_collect` 2,
  `is_clear_sky_crystal_hint` 8 and `is_clear_hint` 11, read statically from the 7.2 client: the
  widget module's one 5815 sender writes its three bool arguments to the fields the dump puts at
  11, 2 and 8; the client collector's quick-use button passes only the second, below its maximum
  points, and the detector module's clear on a gathered point passes the third for a hint built
  from `SkyCrystalDetectorData`, the first for any other. A gate trace already showed 11 sent for
  the one-off gather detector 220002. Golden test
  `v72_widget_report_req_carries_the_collect_at_2_and_the_hint_clears_at_8_and_11`, seen failing
  first.
- [11-26-2026] (17:21:07) `fix/proto-v72-recover-activity-cmds`, client recovery of the command
  ids the section 4 blockers named, read statically from the 7.2 client. Each request class was
  tied to its cmd id getter through the class's own methods, then to its senders; each mapping is
  an `overrides.json` entry with a golden test seen failing first.
  - `GCGApplyInviteBattleReq` 26351 (`is_agree` 4): the only 7.2 request with a lone bool whose
    obfuscated name `GCGApplyInviteBattleNotify.is_agree` carries, sent only for the current
    inviter's duel invite; closing the prompt sends false (GCG-44).
  - `HomeSetBlueprintFriendOptionReq` 28739: its caller's three-option pick sends 13 for the
    first and third choice and 7 for the third only, so 13 is `is_allow_friend_copy` and 7
    `is_need_owner_confirm`; the mapped reply (22594: 1 and 11) and `HomeBlueprintInfoNotify`
    (22111: 1 and 10) carry the same two names. `PlayerApplyCreateBlueprintResultReq` 25479
    (`apply_uid` 3, `is_agreed` 6) by elimination: of the three 7.2 requests holding only those two
    names, the other two are the mp and home apply results; base gives it command 1847. Its reply
    `PlayerApplyCreateBlueprintResultRsp` is 26914 (`retcode` 1, `apply_uid` 9, `is_agreed` 12)
    (HOM-77; the `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT` slot order stays open).
  - The 7.2 client lacks these, now prerequisites in the catalogue, not recovery work:
    - The Irodori poetry and flower requests. The custom gadget tree editor's send switch handles
      furniture, flower, island, cat cafe, fairy tale and one type the 6.7 client lacks, never
      the Irodori flower (4) or vintage booth (7) types, so `IrodoriEditFlowerCombinationReq` and
      `VintageDecorateBoothReq` are never sent; the one 7.2 request holding a tree and an entity id
      alone (28663) is that new type's. `IrodoriScanEntityRsp`'s shape survives without a cmd id,
      no 7.2 command carries `IrodoriPoetryThemeData`, and nothing has `IrodoriFillPoetryRsp`'s
      shape, so the scan and fill requests are gone with their replies.
    - The Vintage Market requests: no 7.2 command carries the obfuscated `trader_id` or
      `store_id` (only `VintageMarketTraderInfo` and `VintageMarketStoreInfo` do), and nothing has
      `VintageMarketFinishStorePlayRsp`'s shape.
    - The expedition requests: every class holding the obfuscated `path_id` (the start, recall
      and take reward shapes among them) has no cmd id, and `GetExpeditionAssistInfoListRsp`
      survives without one too.
    - `ChannellerSlabSaveAssistInfoReq` and its reply: both classes survive without a cmd id.
    - `FinishDeliveryNotify`: no 7.2 command carries the obfuscated `day_index`.
  - Undecided, left as they were: the empty requests (`FurnitureMakeHelpReq`,
    `HomePlantInfoReq`, `RedeemLegendaryKeyReq`; the home module sends two unmapped empty
    requests, 5161 and 7994, not told apart), `TakeDeliveryDailyRewardReq`,
    `StartArenaChallengeLevelReq` (7.2 has two request and reply pairs holding only the arena
    challenge id and level, 21238 and 1151, without the gadget entity official 3.4 sends), the
    journey pick and `GCGPickDetailReq` and `GCGPickGiveUpReq` requests, `GCGPVEStartGameRsp`
    (retcode only), the vintage camp notifies, `ExpeditionChallengeEnterRegionNotify` and the
    rest of the section 4 command id blockers, which this pass did not reach.
- [11-26-2026] (18:21:55) `fix/proto-v72-recover-fields-b`, field recovery from the version dump alone: a field
  takes the name of a field already placed in another message when both carry the same obfuscated
  name (one name per real field within 7.2), and a field numbered 15 or below in official 3.4 and
  7.0 stays so in 7.2.
  - `CheckAddItemExceedLimitNotify` item list 9 and item type list 5 (the names of
    `GCGStartChallengeByCheckRewardRsp`'s 3 and 6); `HomeLimitedShopGoods` goods id 13, disable
    type 3 and buy limit 8 (the names of `ShopGoods`' 1, 8 and 11).
  - Login: `PlayerLoginReq` gm uid 1494, account type 12, reg platform 60, home owner 1657,
    transfer 1640 and editor 14; `PlayerLoginRsp` home owner 646, transfer 389, data relogin 410
    (shared with `DataResVersionNotify`'s 8, mapped since) and data version 7;
    `GetPlayerTokenRsp` account type 2, gm uid 10, reg platform 1205 and proficient 1. Not told
    apart: `client_token` (five large uint32s), `is_new_player` (the bools at 2 and 15) and the
    white list flags (three large bools).
  - `CharAmusementInfo` preview stage 1 (shared with `InBattleFleurFairInfo`'s 3) and cost time
    2; `GalleryStopNotify.reason` 14 (the dump's `stop_reason`);
    `QuickUseWidgetReq.is_force_ignore_cd` 758 (its only bool, as in 7.0).
  - Base gains `anchor_point_material_next_usable_time_list` (a `Uint32Pair` list, the 7.0
    name) on `AnchorPointDataNotify` (13) and `AllWidgetDataNotify` (696, AstaPS agrees); 7.2
    has no single anchor cooldown time.
  - `QuestProgressUpdateNotify`: its 6 carries the name of `Quest`'s 10 and its 10 that of
    `Quest`'s 11, and `Quest` keeps official 3.4's numbers, so 6 is `lacked_npc_list`, 10 is
    `finish_progress_list` and the notify has no fail list (AstaPS's swap is wrong; 058).
  - Already mapped, so their catalogue lines were stale: `change_hp_debts` (11),
    `AbilityMixinGlobalShield.max_shield` (8) and the `WorldRoutineInfo` progress fields,
    which a new golden test pins.
- [11-26-2026] (18:45:44) On `fix/proto-v72-recover-fields-b`, two more fields:
  `AbilityMetaTriggerElementReaction.trigger_entity_id` at 6 (named like
  `HomeBalloonGalleryScoreNotify`'s 8, the only field official 3.4 has in both) and
  `GCGOperationReq.redirect_uid` at 2 (the request's only unnamed field beside `op` and
  `op_seq`, as in official 3.4 and 7.0). The reaction meta's reaction, source and reactor fields
  stay open (DUN-77, DUN-78). Golden tests
  `v72_trigger_element_reaction_reads_the_trigger_entity_at_6` and
  `v72_gcg_operation_req_carries_the_redirect_uid_at_2`.
- [11-26-2026] (17:46:49) `fix/proto-v72-recover-activity-cmds-2`, second pass over the section 4
  command id blockers, same method. Each mapping is an `overrides.json` entry with a golden test
  seen failing first.
  - `EntityMoveRoomNotify` 8527 (`entity_id` 3, `dest_room_id` 5): its only sender runs when the
    local avatar's position enters another room of the room list (each room's bounds tested),
    with the avatar's entity id and the new room, and only when the room changed (WLD-65).
  - `MistTrialFloorLevelNotify` 29696 (`dungeon_scene_id` 2, `floor_level` 13): the obfuscated
    `dungeon_scene_id` occurs only here and in `MistTrialSettleNotify`; the client never sends it.
  - `EnterTrialAvatarActivityDungeonReq` 20741 (`trial_avatar_index_id` 3, `activity_id` 7,
    `enter_point_id` 10): the only class holding the three names together; its reply 29493 was
    mapped already.
  - `RedeemLegendaryKeyReq` 21489 (empty): its sender refuses while the counted commissions
    (prop 10041) are below the cost or the held story keys (item 107) are at their limit, and
    otherwise sends 21489 (QST-233).
  - `MpPlayOwnerCheckReq` 29037 (`mp_play_id` 14, `is_skip_match` 5) and
    `MpPlayOwnerStartInviteReq` 8549 (`mp_play_id` 7, `is_skip_match` 10), base commands 1848
    and 1849: the two unmapped requests holding only those names, sent by one co-op controller.
    The `MpPlayOwnerCheckRsp` handler sends 8549 on retcode 0 (after a confirmation when others
    are in the world), and the 8549 sender clears the controller's reply table, as the
    `ScenePlayOwnerStartInviteReq` sender does. 071 handles both, so open question 5's condition
    holds for these two.
  - Hide and seek pick page, base commands 1850 to 1855 (WLD-347):
    `HideAndSeekSelectSkillReq` 20612 (`skill_list` 5) and its reply 2876 (`skill_list` 11,
    `retcode` 8), the only commands holding the battle info's obfuscated `skill_list`;
    `HideAndSeekSelectAvatarReq` 29019 (`avatar_id` 14) and `HideAndSeekSetReadyReq` 9876
    (empty), both sent by the page that also sends 20612; `HideAndSeekPlayerSetAvatarNotify` 8658
    (`avatar_id` 4, `uid` 13, `costume_id` 8), whose handler writes the avatar and costume into
    the uid's battle info entry, and `HideAndSeekPlayerReadyNotify` 27576 (`uid_list` 13), whose
    handler sets `is_ready` on the listed uids' entries. Every one of these handlers, and the page's
    setup, acts only while the play info's oneof holds `hide_and_seek_v4_info` (field 1726, a
    `battle_info_map`, `hider_uid_list`, `is_record_score`, `hunter_uid` and `map_id` without
    `stage_type`) and the play type is 16; the 3.4 `hide_and_seek_info` (1117) this server sends
    is read by no dispatched handler. The avatar and ready replies stay unmapped: four
    `avatar_id` plus `retcode` and four `retcode`-only replies share the multistage dispatcher
    with nothing telling them apart.
  - Card game arena, base commands 1856 to 1860 (GCG-102, 074): the arena module's dispatcher
    handles 27786, 27846, 22671, 25844, 26385, 422, 545 and 4172. 27786 holds the schedule
    detail info the start and cancel replies carry, a two-uint32-and-bool message (the finish
    info) and a `schedule_id`-and-uint32 message (the look back info), so it is
    `GCGGetArenaScheduleInfoRsp`; its empty request 26854 is sent by the arena page's setup.
    26385's handler opens the history page, whose deck request is 7104 (`schedule_id`, deck
    index) answered on 25844; the empty 25428 sent from the arena page's history button is its
    request. 20245 is the one `schedule_id`-only request sent from the arena module (honor
    request, reply 422); 545 holds `cur_schedule_id`, `is_in_challenge` and the end schedule id;
    4172 holds `character_card_list` alone. Nested names follow from shared obfuscated names: the
    deck detail's and deck brief's one uint32 is the win count, so the finish info's other uint32
    is the fail count, and the look back info's uint32 is the best win count.
  - The 7.2 client lacks these, now prerequisites in the catalogue: every class holding their
    obfuscated fields has no cmd id, or no 7.2 command holds them at all.
    - Classes without a cmd id: `CoinCollectChooseSkillReq` and its reply,
      `CrystalLinkEnterDungeonReq` and its reply, `StartEffigyChallengeReq` and its reply,
      `SelectEffigyChallengeConditionReq` and its reply, `TakeEffigyFirstPassRewardReq` and its
      reply, `EnterChessDungeonReq`, `LanternRiteDoFireworksReformReq` and its reply,
      `BartenderCompleteOrderReq`, `BartenderCancelOrderReq` (and its reply),
      `BartenderGetFormulaReq`, `FleurFairReplayMiniGameReq` and its reply,
      `SelectAsterMidDifficultyReq`, the three Channeller Slab loop dungeon requests (enter,
      condition, first pass reward), `JourneyStartPickGameReq`, and the balloon shoot notify's
      shape.
    - No 7.2 command holds their fields: the seven gallery score notifies (every command holding
      `gallery_id` was checked), `DigActivityMarkPointChangeNotify` (only
      `DigActivityDetailInfo` holds the mark list), `QuestUpdateQuestTimeVarNotify` (only
      `ParentQuest` holds `time_var_map`), `ExpeditionChallengeEnterRegionNotify`,
      `FungusCultivateReq`, `FungusRenameReq`, `EffigyChallengeV2EnterDungeonReq`,
      `EffigyChallengeV2ChooseSkillReq`, `StartBuoyantCombatGalleryReq`,
      `ElectroherculesBattleSelectDifficultyReq`, `StartRogueDiaryPlayReq` (and its reply),
      `RogueSwitchAvatarReq`, `UpgradeRoguelikeShikigamiRsp`, `FleurFairMusicGameSettleRsp`,
      `SeaLampContributeItemReq` and `SeaLampTakeContributionRewardReq`.
    - `InBattleMechanicusBuildingPointsNotify`: no Mechanicus command has a 7.2 type, and of the
      three commands holding one uint32 map, 1757 is a client request, 7176 is handled by the
      item module and 27165 by a dispatcher of 67 commands none of which maps to a 3.4 message.
  - Undecided, left as they were: the empty requests (`FurnitureMakeHelpReq` and
    `HomePlantInfoReq`, still 5161 and 7994 untold; `PlayerGetForceQuitBanInfoReq`, one of the
    co-op controller's empty requests 375, 3385 and 26756;
    `GetActivityScheduleReq`, `GetOpActivityInfoReq`, `GachaActivityCreateRobotReq`);
    `ActivityTakeAllScoreRewardReq` (its reply is likely 5544, the one command holding
    `activity_id`, `retcode` and one repeated uint32, unmapped until the request is found);
    `BackRebornGalleryReq` (eight unmapped requests hold `gallery_id` alone);
    `EnterIrodoriChessDungeonReq` (22129 and its reply 2275 share a level id and a bool, but that
    bool's name is common to many activity enter infos); `StartArenaChallengeLevelReq`;
    `VintageHuntingStartGalleryReq` and `VintageCampStageFinishNotify` (three commands hold
    `stage_id` alone); `VintageCampGroupBundleRegisterNotify`; `TakeDeliveryDailyRewardReq`;
    `SeaLampTakePhaseRewardReq` (34102 and its reply 37682 hold `activity_id` and one unnamed
    uint32); `FleurFairMusicGameStartReq`; `EquipRoguelikeRuneReq` and
    `TriggerRoguelikeRuneReq`; `JourneyInvitePickGameReq`, `GCGPickDetailReq`,
    `GCGPickGiveUpReq` and `GCGPVEStartGameRsp`.
- [11-26-2026] (20:01:02) `feat/world-play-hide-and-seek-v4-info`, the hide and seek v4 info
  (051, "Hide and seek v4 info and the pick page"), read statically from the 7.2 client.
  - Base gains `HideAndSeekV4StageInfo` and `HideAndSeekV4PlayerBattleInfo` as 7.2-only
    messages and `MultistagePlayInfo.hide_and_seek_v4_info` 18, mapped by `names.toml` onto the
    dump's `CNPAHIHGBIC` (7.2 field 1726) and `NLHDIADDHID`, whose field names the dump already
    gives and Starlight-Protocol's 6.5 to 7.0 dumps agree with: `battle_info_map` 3,
    `hider_uid_list` 5, `is_record_score` 13, `hunter_uid` 8, `map_id` 12; `skill_list` 15,
    `avatar_id` 8, `is_ready` 2, `costume_id` 1. Golden test seen failing before the mapping.
  - Meaning: the client's hide and seek helpers (read by its Lua) test the oneof for 1726 under
    play type 16, read the uint32 at 8 as the hunter uid ("am I the hunter" compares it with the
    local uid), return the hider list, and test `MultistagePlayInfo.stage_type` for 36, 37, 38
    and 39. The client's multistage stage type enum names those
    `MULTISTAGE_STAGE_HIDE_AND_SEEK_V4_PREPARE`, `_PICK`, `_SEEK` and `_SETTLE`, and its play type
    enum 16 `HideAndSeekV4`; both are now in `v72/client_codes.toml`. The v4 play has no hide
    stage (the v4 maps carry four durations).
  - The pick page reads the info in its setup and item renderers (each player's battle info by
    uid, `TryGetValue` on the map), lists avatars for 29019, and draws its skills from the
    player's activity of type 4603 (`NEW_ACTIVITY_HIDE_AND_SEEK_V4`) and the v4 skill table.
  - The avatar and ready replies stay unmapped. The multistage dispatcher holds three
    `avatar_id` plus `retcode` replies (23009, 3599, 4006) and three `retcode`-only ones (27487,
    20053, 7735) whose handlers only show a non-zero retcode, so nothing tells them apart; the
    29019 and 9876 senders send without waiting for a reply.
- [11-26-2026] (20:04:19) `fix/feature-match-cancel-during-confirm`: `DataResVersionNotify`
  maps `is_data_need_relogin` at 8, the bool whose obfuscated name `PlayerLoginRsp`'s 410
  already carries (PRO-17); golden test seen failing first.
- [11-26-2026] (21:02:26) Client recovery pass on `fix/proto-v72-ida-queue-gcg-and-fields`, from the
  7.2 client by static analysis. Most game notifies and replies reach their module through one
  dispatcher (0x150809C20) that switches on the packet head's cmd id; the handler it calls is the
  place to start for a field's reader.
  - Mapped: `GCGTCTavernInfoNotify.is_owner_in_duel` 10 and `is_last_duel_win` 3 (074, GCG-41);
    `AvatarExpeditionStartRsp.retcode_list` 12, a base rename of its `unknown_01` (056, ACC-168):
    the reply's handler toasts the first retcode in the list that has a text. Golden tests were
    seen failing first.
  - Read but not decided: `AddNoGachaAvatarCardNotify` (ACC-129, PRO-60): the handler clones the
    notify and the card popup reads only `item_id` 13, the transfer list, `is_transfer_to_item`
    and `reason`, never 12 or 2, so only server-only data of a grant orders the two levels.
    `ChapterStateNotify` (PRO-164): the handler reads only the two nested messages' bools (8's
    as a flag for a log line, 11's to show a tip), not the level or the time.
    `GetCityReputationMapInfoRsp` (PRO-97): the handler copies the bools 2, 10 and 3 into the map
    model's three flags at 0x18, 0x19 and 0x1A; their readers are not located.
    `DungeonPlayerDieNotify` and `WorldPlayerDieNotify` (DUN-38): both handlers only forward the
    notify as client events 106 and 612; the listener is not located. `PlayerLoginRsp` (PLT-92):
    the bool at 2 is copied into a global that a text parameter formatter tests, which does not
    identify it.
  - `PlayerLoginReq.client_token` (PRO-17, PLT-92), from today's server log of every 7.2
    `PlayerLoginReq` (cold launches and an Exit to Login relog): each carries the same fields
    beyond the mapped ones, 213, 624 and 944 (strings), 1295 (a message) and 1105 (bytes holding a
    digit string that changes on every login and matches between two clients logging in in the
    same second, so time-derived), with 12 always 1 (mapped as `account_type`). None of the five
    uint32 candidates for the 3.4 `client_token` (1327, 751, 115, 978, 1090) is on the wire in any
    of them, and no field marks the relog: the 7.2 client sends no non-zero client token, so a
    relog cannot be told from a cold login by the request. The request's writer is not located
    statically, so which candidate is the token stays open, now without a use.
  - Card game discover refresh and character order (GCG-30): recorded in 037.
- [11-26-2026] (22:08:11) `fix/proto-v72-client-lock-game-time`: `ClientLockGameTimeNotify`
  (PRO-42), from the 7.2 client by static analysis, after a packet-log rerun drew only empty
  notifies at talks.
  - The mapping stands: the class's writer emits tag 0x60 (field 12, varint) from its one bool, and
    its size is twice that bool, so `is_lock` false is the empty body the traces show.
  - Its one sender takes the bool. `InteractionManager.OnCreateTalkFinish` passes true only when
    the starting talk's config has its lock flag on, and marks the manager locked;
    `ClearAfterKeyListFinish`, `ResumeGameTime` and the other clears pass false on every talk
    end, locked or not. The flag is read as the talk row's `lockGameTime` (the name
    AnimeGameDataModels gives the 3.4 column): the one set lock in a day of logs came at talk
    7014198, which sets it, 17 s before that talk's `NpcTalkReq`.
  - No proto change. PRO-42's check now starts talk 7014198. The server still ignores the notify;
    official 3.4 `onClientLockGameTimeNotify` stores it as the player's client lock, which stops
    the game clock and sends `IS_GAME_TIME_LOCKED` (10008) when the combined lock changes
    (039 lists it as not built).

- [11-26-2026] (22:37:39) On `feat/feature-widget-quick-hit-tree`, from the 7.2 version dump and
  the 7.2 client by static analysis (072's quick hit tree). `QuickUseWidgetReq.material_id`, a
  base field at 5000 named in `names.toml`, maps at 1591: the dump numbers the class's uint32 at
  instance offset 0x28 1591, and the 9655 sender (0x14CCB1A20) writes its material argument there
  only beside a client or new detector param; the quick-use helper (0x150EDB460) passes the
  widget's material for the ability-driven use (0x14A5EA640) and 0 for the button. The generator
  pairs it through `names.toml`, so no override was needed; the line is copied from a regenerated
  tree into `v72/proto`. `WidgetQuickHitTreeReq` (7605, trees 12), `HitTreeInfo` (place 4, type
  14) and `WidgetQuickHitTreeRsp` (24606, retcode 3) were already complete; golden tests now pin
  them (PRO-306). The material test was seen failing first.
- [11-26-2026] (22:55:00) Client recovery pass on `fix/proto-v72-ida-queue-blocked-commands`, from
  the 7.2 client by static analysis. Every command id the single-file export holds has a cmd id
  getter in the client (`mov ax, imm16; ret`), and 999 of the 1049 mapped replies and notifies
  are compared in some dispatcher, so a reply no dispatcher compares is one the client ignores.
  - Mapped, golden tests seen failing first: `ReliquaryDecomposeReq` 24368 (`guid_list` 2,
    `config_id` 14, `target_count` 11; the writer emits tags 88 and 112 from the item module
    sender's two uint32s); `GetAllMailReq` 3607 (`is_collected` 6), sent from beside the
    `GetAllMailNotify` sender but with no caller, so the 7.2 client never sends it;
    `TeamMoonPhaseChangeNotify` 29960, a base addition (command 1861): `moon_phase_type` 7 (AstaPS),
    `moon_phase_level` 5 (the handler raises its level change events with the old and new value),
    `is_activate_damselette_free_moon_phase` 6. Its uint32 at 11, which the handler keeps apart and
    tests against the bool for a tip, stays out.
  - Replies the 7.2 client handles nowhere: `HomePlantInfoRsp` 26057, `HomeLimitedShopInfoRsp`
    22429 and `HomeGetFishFarmingInfoRsp` 9614. Their requests have no use on 7.2 (052 HOM-51,
    HOM-57, HOM-60); the plant data arrives in `HomePlantInfoNotify` alone.
  - `AvatarChangeElementTypeRsp` (ACC-149): not told apart. The statue code sends 9279 and does
    not wait; the scene module's unmapped retcode-only replies are 7958, 24165 and 34656, which
    only toast a non-zero retcode, and 21521, which also sets a flag on another module on success.
    The request's handler needs no reply to work, so 056's handler is buildable now.
  - Undecided, left as they were: the Hexenzirkel notify (25838, the team counter module's other
    notify: one message of two uint32s at 1 and 4, added and compared with a config row's value,
    which 057's single level does not fit); `StartArenaChallengeLevelReq` (1151 or 21238, replies
    8517 and 28646 each raise only a client event, finish notify 22916); `SetIsAutoUnlockSpecificEquipReq`
    (9706 or 20949, two adjacent settings toggles with telemetry types 3 and 5);
    `HomeUpdateFishFarmingInfoRsp` (314, 23189 or 28284 in the home dispatcher);
    `FurnitureMakeHelpReq` (5161 or 7994, unchanged).

- [11-26-2026] (23:34:33) On `feat/feature-match-mp-play-owner-invite` (071's FEA-215), from the
  7.2 version dump: `MpPlayInviteResultNotify.all_agree` is the dump's `all_argee` at 2 (official
  3.4's own spelling, so the generator never paired it); an override and the line in `v72/proto`,
  with a golden test seen failing first. `MpPlayGuestReplyInviteReq` (21206, `is_agree` 11,
  `mp_play_id` 12) and every other mp play invite message were complete; a golden test now pins
  the request.
- [11-27-2026] (00:29:35) `fix/world-home-realm-guest-list` (L19-6, 052), from static analysis of
  the 7.2 client checked against the 7.1 client:
  - Mapped, golden test seen failing first: `HomeGetOnlineStatusReq` 3385 (empty). The map page's
    home branch calls the mp module's empty request sender; that class's cmd id getter returns
    3385. The same path in 7.1 returns 6555, the 7.1 id AstaPS gives the request, and the module's
    handler for the 7.1 reply (23294, AstaPS's `HomeGetOnlineStatusRsp`) fills the map's guest
    list. 3385 is also in the undecodable sweep above (50 hits), one per map opened in a realm.
    `HomeGetOnlineStatusRsp` (28241, `player_info_list` 2) is now pinned too.
  - This rules 3385 out for `PlayerGetForceQuitBanInfoReq` (candidates 375, 3385 and 26756 in the
    11-26 recovery pass, 3385 and 7857 in the 11-22 entry); the other candidates stay open.
  - The realm co-op page's other empty request (7.1 27872, AstaPS's 7.1 `GetOnlinePlayerListReq`)
    is the 7.2 class whose getter returns 3966, already mapped as `GetWorldMpInfoReq`; its sender
    zeroes the field the reply fills, as noted above, so AstaPS's 7.1 label is wrong there too.
- [11-27-2026] (02:31:07) `docs/proto-clock-and-combat-event-checks`, from the gate trace of a client run:
  - Unmapped 7.2 field: every `ToTheMoonQueryPathReq` (6111) carries a packed field 13 (bytes 05
    or 05 06) and reads as `NORMAL`; no option 2 query was seen. `QueryPathReq` (2302) showed
    option 2 and `NORMAL`, never option 3. PRO-32's checks say so.
  - The 7.2 Paimon menu clock sends `ClientSetGameTimeReq` (792), answered by
    `ClientSetGameTimeRsp` (3517) and `PlayerGameTimeNotify` (2518), and never `ChangeGameTimeReq`;
    PRO-198 checks the first pair and blocks the second.
  - The 7.2 client sends `EVT_BEING_HIT` and `FACE_TO_DIR` inside `CombatInvocationsNotify` and
    never `EvtBulletMoveNotify`, `EvtBeingHitsCombineNotify` or `EvtFaceToDirNotify` standalone;
    PRO-202 checks the invocation entries and blocks the standalone ones.
- [11-27-2026] (02:55:37) `fix/proto-v72-undecided-cmd-ids`, sender and listener analysis of the
  five undecided cmd ids in the 7.2 client, static only. A class is found from its cmd id getter
  (`mov ax, imm16; ret`) through its clone method to its type info, and from that to the code that
  builds and sends it.
  - Mapped, golden test seen failing first: `SetIsAutoUnlockSpecificEquipReq` 9706 with
    `is_auto_unlock_specific_equip` at 5 (the class's one bool at offset 0x18; its writer emits tag
    0x28). The settings toggle builder (0x149CD31D0) reads prop 10044
    (`PROP_IS_AUTO_UNLOCK_SPECIFIC_EQUIP`) and shows the toggle on while it is 0 or less; its bool
    callback (0x152EBCFA0) sends the inverted value through 9706's sender (0x153CC9200), and an int
    callback (0x151F1A180) sends the same with telemetry type 3. 20949's sender (0x153CCC380) is fed
    by the neighbouring toggle (0x151F1A2A0, telemetry type 5; 0x14B149B20), which sends its
    value as is. The 7.0 client has the same two callers, inverted bool and int with telemetry
    type 3, on the class Starlight-Protocol's 7.0 tree names `SetIsAutoUnlockSpecificEquipReq`
    (26304).
  - `StartArenaChallengeLevelReq`, not decided: the 7.2 client starts an arena level in two steps,
    and neither is 3.4's three-field request (the old class with the gadget entity is
    unreferenced in the 6.7, 7.0 and 7.1 clients and gone in 7.2). The activity page coroutines
    (0x14A9D2240, 0x14B24A080) show a loading screen and send 21238 (sender 0x14ED4D6B0: id 14,
    level 4). Its reply 8517 (handler 0x14ED6CD90) raises client event 1918; the page listeners
    (0x149D6FF90, 0x148DB9BC0) then start a coroutine (0x14E5ACA70) that sends 1151 (sender
    0x14ED247E0: id 13, level 3) with the same pair, waits for scene type 98 and hides the
    loading screen. 28646 (handler 0x14ED61E70) raises event 1154, on which the listeners close
    the page. Both replies carry retcode, id and level. Whether either takes the base name, or
    the pair is added to base as 7.2-only messages, is left to a human.
  - `PlayerGetForceQuitBanInfoReq`, not decided: no candidate sender fits the reply. The 7.2
    `PlayerGetForceQuitBanInfoRsp` handler (0x148DE1730) shows a ban dialog, or on no ban leaves
    the world (0x148DD0AB0, 0x148DD11C0). 26756's one sender (0x148DBFDC0) is called only from a
    co-op quick interaction with a cooldown and telemetry 1201 (0x148739FB0); 375's
    (0x148DF2D90) only from a page open override (0x14F3B5E00) of the co-op player list, whose
    confirm acts on a player in the world; 7857's (0x148DF1B70, six callers) acts as a cancel
    match toggle. The class Starlight-Protocol's 7.0 tree names `PlayerGetForceQuitBanInfoReq`
    (23440) is the `ChangeWorldToSingleModeReq` lineage: its sender has the same guard as 7.2
    6686's (0x148DD0D00: returns while the mp module's quit time at 0x394 is in the future), and
    the 20525 handler (0x148DE2A10) stores `quit_mp_valid_time` there. That older label is wrong.
  - `FurnitureMakeHelpReq`, not decided between 5161 and 7994 (the other being
    `HomePlantInfoReq`, per the 11-26 entry). 5161's sender (0x151B88E20) needs the home
    manager's pending field (manager at 54064, field 0xF0) set and is a button send, telemetry
    type 5, from a craft page (0x1523281E0) and from a page that reads item 204 (0x1533A4BC0).
    7994's sender (0x151B91520) is sent once per craft page open (0x15232C1E0) while the craft
    list is empty. `FurnitureMakeHelpRsp` 2044's handler (0x151B82110) toasts retcodes 9756 to
    9760 and success, which fits a button; neither sender is placed in a friend's realm.
  - `HomeUpdateFishFarmingInfoRsp`, not decided. 314's handler (0x151B863A0) clears the home
    manager pending field 5161 needs and raises 1778; 23189's (0x151B85940) raises 1777. The page
    hosting 5161's second caller listens for both (0x1533A1400: 1777 to a refresh, 1778 to a
    refresh and toast), so neither is fish farming. 28284's handler (0x151B86530) raises 1779
    with a success flag; its listener is not found (the 1779 compares sit in a large dispatcher,
    0x14C15E3E0, not decoded). The fish page (`HomeUpdateFishFarmingInfoReq` 7256, sender
    0x148F97440) listens for none of the three, so 28284 is left by elimination only.
- [11-27-2026] (03:20:14) `feat/world-group-arena-two-step-start`, the 02:55:37 arena question
  settled by the assumed human answer (base gains the 7.2-only pair, `StartArenaChallengeLevelReq`
  keeps its 3.4 shape and stays unmapped). Base additions, named for their role in the 7.2 page:
  - `CheckArenaChallengeLevelReq` (command 1862, 7.2 21238): `arena_challenge_id` 14,
    `arena_challenge_level` 4. `CheckArenaChallengeLevelRsp` (1863, 8517): `retcode` 1,
    `arena_challenge_id` 14, `arena_challenge_level` 7.
  - `EnterArenaChallengeLevelReq` (1864, 1151): `arena_challenge_id` 13, `arena_challenge_level`
    3. `EnterArenaChallengeLevelRsp` (1865, 28646): `retcode` 4, `arena_challenge_id` 2,
    `arena_challenge_level` 9.
  - Each field carries the obfuscated name the dump gives `ArenaChallengeMonsterLevel`'s id and
    level (or every reply's retcode), and the senders write the id and level arguments to those
    tags; overrides with the sender and handler addresses of the 02:55:37 entry. Base fields are
    numbered 1 up in base order. Golden tests `v72_check_arena_challenge_level_req_is_21238_with_the_id_at_14`,
    `v72_check_arena_challenge_level_rsp_is_8517_with_the_level_at_7`,
    `v72_enter_arena_challenge_level_req_is_1151_with_the_id_at_13` and
    `v72_enter_arena_challenge_level_rsp_is_28646_with_the_retcode_at_4`, seen failing first.
    The game seam answers both requests (047). `ArenaChallengeFinishNotify` (22916) stays
    unmapped: nothing sends it.
- [11-27-2026] (12:29:54) `docs/protocol-base-gap-lists`: "Base gap lists (M1 and M4)" written
  under Design from Open-Shen-Protocol `effe852`, closing the two base gap tasks; the M1 gap task
  stays open on `PlayerLoginRsp.is_new_player` and the eye point region fields. The 057 bullet of
  the "Base gaps" step now says 7.2 has no custom team messages. Docs only.
- [11-27-2026] (12:40:52) Gap: `RefreshEntityAuthNotify` (base command 1213, client to server,
  official `onRefreshEntityAuthNotify`; 039's authority would handle it) has no 7.2 cmd id. The
  dump's per-topic files hold no unmapped command of its shape (one `repeated uint32` entity id
  list), AstaPS's opcodes and protos lack it, and the 7.1 cross-check names nothing. Only the
  single-file export holds candidates: two unmapped commands whose one field is a
  `repeated uint32` it labels `entity_id_list`, 6733 (field 9) and 21859 (field 8). Two candidates
  from a source that is not an input, so it stays unmapped until the client (input 7) picks one;
  039 leaves the handler unbuilt.
- [11-27-2026] (12:53:37) `fix/proto-v72-field-audit-batch-5`, PRO-148's fifth batch: the 40
  most-sent server-sent messages of a day's server log of 7.2 clients that no earlier pass had
  checked by reader (most had only the 11-21-2026 pin by name), plus five nested types their
  handlers read, all from static analysis of the 7.2 client. Each class was found by its cmd id
  getter; its parser gives every tag's offset and read call (uint32, int32, enum, bool, uint64 and
  each list or map codec apart), and a handler, where the dispatcher at 0x150809C20 or the entity
  dispatcher at 0x14BDBA490 names one, gives the meaning of fields of one type. Where the parser
  is virtualized, the static constructor's list tag, the size calc or the writer stands in.
  - No wrong number or type: every mapped field sits at the tag and read type the parser has, so
    no override, proto line or golden test changes.
  - Checked by their readers (8, plus 5 nested types): `PlayerGameTimeNotify` (the handler takes
    9 as the game time it reduces to an hour of day; `uid` 4 by elimination, `is_home` 3 a bool);
    `WorldPlayerRTTNotify` and `PlayerRTTInfo` (each entry goes into a dictionary keyed by 10 with
    5 as the value); `QueryPathRsp` (8 finds the pending query, 15 is compared with
    `RETCODE_PATHFINDING_ERROR_SCENE`, 13 switches on success and partial, the list at 4 is read
    as x, y, z corners; the int32 at 3, stored on the query, and the list at 10 stay unmapped);
    `EntityAiSyncNotify` and `AiSyncInfo` (5 looks up the entity; the bool at 10 sets the AI's
    path state to 2 or 1, so it is `has_path_to_target`, and 12 sets another state, by
    elimination `is_self_killing`); `DropHintNotify` (the Vector at 7 is the drop position the
    hint takes beside each item id of 5; unmapped, 12 is the rotation, 14 an entity whose own
    position and rotation replace both, and the bool at 15 suppresses the hint);
    `EntityAuthorityChangeNotify` and `AuthorityChange` (the writer puts 12 at the offset the
    handler hands to the entity manager as the entity id; `authority_peer_id` 2 by elimination);
    `SyncTeamEntityNotify` and `TeamEntityInfo` (the handler looks up or creates the team entity
    with 8 as its id and 13 as its peer, skipping the entry whose 8 equals the entity manager's
    own team entity; the message at 7 stays unmapped); `SyncScenePlayTeamEntityNotify` and
    `PlayTeamEntityInfo` (1 is compared with the current scene; each entry's 1 is the entity
    looked up, 5 keys the gadget config table, 3 is compared with the local peer, 2 is not read).
  - Checked by their parsers, no field of a shared type left open (24): `CombatInvocationsNotify`,
    `AbilityInvocationsNotify`, `ClientAbilityInitFinishNotify` and `ClientAbilityChangeNotify`
    (the last three invoke lists share one codec type), `WorldPlayerLocationNotify` and
    `ScenePlayerLocationNotify` (their location lists share one codec type),
    `SceneEntityDisappearNotify`, `EntityFightPropUpdateNotify`, `AvatarFightPropNotify`,
    `AvatarFightPropUpdateNotify`, `AvatarPropNotify`, `PlayerPropNotify`,
    `ScenePlayerInfoNotify`, `GroupSuiteNotify`, `DeathZoneInfoNotify`, `SceneTimeNotify`,
    `PlayerSetPauseRsp`, `PlayerHomeCompInfoNotify`, `FurnitureCurModuleArrangeCountNotify`,
    `OneoffGatherPointDetectorDataNotify`, `GetMapAreaRsp`, `GetHomeExchangeWoodInfoRsp`,
    `GetAllSceneGalleryInfoRsp`, `FurnitureMakeRsp` (its four lists have four codec types; the
    list at 11 stays unmapped).
  - Partly checked (8): `SceneEntityAppearNotify` (virtualized parser; the static constructor
    builds the entity list with tag 18 and the size calc pairs the enum and the uint32 apart);
    `SceneTeamUpdateNotify` (virtualized; the list's tag 42 checked, the bool at 13 not);
    `SceneEntityMoveNotify` (the parser confirms 1, 2, 11 and 15, but the dispatcher at 0x14AA4C2A0
    hands 1647 to a stub that only runs a hotfix hook, so no reader tells the three uint32s
    apart; the message at 8 stays unmapped); `MassiveEntityElementOpBatchNotify` (virtualized;
    the server forwards the client's own notify, whose live bodies carry an entity id at 13, the
    sender's uid at 6, which base names `user_id` and v72 leaves unmapped, small values at 1 and
    8, and no 2); `SceneInitFinishRsp`, `PostEnterSceneRsp`, `EnterSceneReadyRsp` and
    `EnterSceneDoneRsp` (virtualized; token and retcode differ in type, so only their masks could
    be wrong, and scene entry works).
  - Next pass: the next most-sent server-sent messages, from `GetScenePointRsp` and
    `AllMarkPointNotify` down, and the nested types this batch only reached by type
    (`DeathZoneInfo`, `Uint32Pair`, `HomeExchangeWoodInfo`'s three uint32s,
    `OneoffGatherPointDetectorData`, `VehicleLocationInfo`); the 40 of the 11-26-2026 (16:10:00)
    list stay as they were.
- [11-27-2026] (13:00:25) `feat/proto-v72-recovered-command-ids`, the section 4 command id blockers
  again, static analysis of the 7.2 client. A class is found from its cmd id getter through the
  clone method in its method table to its type info, whose references are its builders. Each
  mapping is an `overrides.json` entry with a golden test seen failing first.
  - `SaveCoopDialogReq` 9800 (`main_coop_id` 13, `dialog_id` 14) and `SaveCoopDialogRsp` 25449
    (`main_coop_id` 3, `dialog_id` 11, `retcode` 6), base commands 1866 and 1867 (open question
    4). The coop module's sender (0x14EA51BB0) sends nothing when the coop data module's saved
    dialog list for the key already holds the dialog; the coop dispatcher's 25449 handler
    (0x14EA53390) adds the dialog to that list on retcode 0. The key carries the obfuscated name
    `CancelCoopTaskRsp` gives `chapter_id`, so 7.2 keys the saved dialogs by it; base keeps
    `main_coop_id`, and official 3.4 echoes both and saves nothing.
  - `ActivityBannerClearReq` 26842 (`schedule_id` 3, `activity_id` 10): the banner page's close
    (0x1504D8630) sends it with the page's pair and raises client event 722; the
    `ActivityBannerNotify` handler queues the page through event 721 with the same pair. Of the
    two unmapped commands holding only those two names, 6746 has five senders elsewhere.
  - `RefreshEntityAuthNotify` 21859 (`entity_id_list` 8), for 039's gap. Both 21859 and 6733 hold
    one repeated uint32 under the same obfuscated name and both come only from the single-file
    export. 21859's sender (0x1517CC780), an entity manager method, warns when the list holds
    more than 20 ids, the cap official `onRefreshEntityAuthNotify` enforces; 6733's sender
    (0x14CE0F930) is fed by a periodic entity scan (0x153E4E650) with no cap and stays unmapped.
  - Still unknown: `ActivityPlayOpenAnimNotify` (six unmapped commands hold `activity_id` alone:
    35729, 34534, 5010, 7388, 1920, 29681; their senders were not traced);
    `GCGPVEStartGameRsp` (the 330 sender, 0x14ED4DF20, an activity module method, keeps no
    pending state, so no retcode-only reply of the activity dispatcher is tied to it);
    `SeaLampTakePhaseRewardReq` (34102's one sender, 0x153BE6210, sends the page's activity id
    and a config row's value, nothing names the activity kind; its reply 37682 has no handler
    found); `FurnitureMakeHelpReq` (5161's sender needs the object at the home manager's 0xF0,
    which the 314 reply clears on success, so the two look like one pair over that object; 7994
    is an automatic send per craft page open; neither is shown to fit a guest's help button). The
    other section 4 ids were not reached this pass.
  - GCG-102's line saying the schedule and history commands have no 7.2 id was stale (17:46:49
    mapped them) and is dropped.
- [11-27-2026] (13:04:49) `fix/proto-v72-login-eye-point-fields`, the last M1 field gaps, from
  the 7.2 client by static analysis. Field offsets come from the dump's per-field offsets, which
  match the classes' size calculators (`PlayerLoginRsp` 0x14B8A7F70).
  - Mapped: `PlayerLoginRsp.is_use_ability_hash` 2 and `is_new_player` 15 (PRO-17). The login
    handler (0x150803AE0, reached from the 0x150809C20 dispatcher on 20835) copies the bool at 2
    (offset 0xD6) into a global that its readers (0x1500E9FD0, 0x1500E9180) test to turn ability
    name strings into their 131-multiplier hashes (0x1500DF620), so 2 is the ability hash switch,
    not the 11-26 entry's text parameter. The reply's only other small bools are 14
    (`is_relogin`, offset 0xD4, copied into a manager) and 15 (0xFC, not read by the handler);
    official 3.4 and the 6.5, 6.6 and 7.0 schemas each have exactly three small bools,
    `is_relogin`, `is_use_ability_hash` and `is_new_player`, so 15 is `is_new_player`. The server
    never sets the hash switch.
  - Mapped: `PlayerEyePointStateNotify.region_entity_id` 15 (PRO-34, WLD-360). The handler
    (0x14AA50480, from the 0x14AA4C2A0 dispatcher) applies through 0x149150E80, which looks up
    15 (offset 0x40) in its region dictionary and adds the built region under it, and on a clear
    hands 15 to the remove-by-id path. 13 and 14 have no reader. Of the three ids only the region
    entity id is unique alone (config ids repeat across groups, a group id is shared by its
    regions), and official 3.4 tells a player's eye points apart by it
    (`PlayerEyePoint::getRegionEntityId`). Config id and group id stay unmapped: nothing orders
    13 and 14.
  - Golden tests `v72_player_login_rsp_carries_the_new_player_at_15_and_the_ability_hash_switch_at_2`
    and `v72_eye_point_state_notify_keys_the_region_by_its_entity_at_15`, seen failing first.
  - Checked, no change: `PlayerLoginReq.client_token`. The request's writer (0x15123B1A0) sets
    none of the five uint32 candidates before it jumps into virtualized code, matching the gate
    trace, which shows none on the wire. Since b11de853e the gate fills `client_token` from the
    session's KCP token before the game reads it, so the 7.2 field is not needed.
  - Not decided: `GetPlayerTokenRsp`'s `is_login_white_list` and `is_watchdog_uid` among the
    unnamed bools 74, 646 and 1352 (PLT-92). The 0x150809C20 dispatcher's 27808 case calls a
    stub (0x1507E6370) that jumps into virtualized code, so the reply has no readable reader; the
    gate never sets either flag.
- [11-27-2026] (13:09:20) `feat/proto-v72-combat-field-recovery`, the combat and ability blockers of
  CHECKLIST section 4, from static analysis of the 7.2 client. Each mapping is an
  `overrides.json` entry with a golden test seen failing first; `v72/proto/` gains only these lines.
  - `AbilityInvocationFixedNotify` (6391): `invoke1st` 13, `invoke2nd` 11, `invoke3rd` 15,
    `invoke4th` 12, `invoke5th` 7, `invoke6th` 10. The 6391 sender takes six entries, the shape
    of the 2.8 client's `SendPacketAbilityInvocationFixed(invoke1st, ..., invoke6th)`, and stores
    them in turn at the offsets the parser reads those tags into. World-ability already handles
    the six in field order (CMB-92, PRO-50). Golden test
    `v72_ability_invocation_fixed_notify_carries_its_six_invokes`.
  - `AbilityMetaTriggerElementReaction`: `element_reaction_type` 11, `element_source_type` 15,
    `element_reactor_type` 13. The meta's only sender (argument type 20, which the client's
    argument to class table confirms) has the 2.8 client's `TrySyncElementReactionToRemote`
    shape (source caster, reaction, source element, reactor element, hit index): the caster goes
    to 6, the argument typed by the client's reaction enum to 11, the two element enum arguments
    to 15 then 13, the hit index to 4. Official 3.4 reads only the trigger and the reaction, as
    043's `record_reaction` does, so a 7.2 reaction now raises `ElementReactionTriggered`; nothing
    counts it yet (DUN-77, DUN-78). Golden test
    `v72_trigger_element_reaction_reads_its_reaction_source_and_reactor_types`; PRO-307.
  - `murderer_entity_id`: `DungeonPlayerDieNotify` 4, `WorldPlayerDieNotify` 14, by elimination.
    Both carry the same three unnamed uint32s under the same 7.2 names; the death info copy
    (0x14BF748A0) takes two of them (one keys the death reason config, one goes to the revive
    dialog) and neither handler reads the third. The 7.0 client's copy likewise takes two and
    skips the one Starlight-Protocol V70 names `murderer_entity_id`, and the 2.8 revive dialog
    never reads it. The server already fills the dungeon one, and now its monster or gadget id
    too (050, DUN-38); official 3.4 leaves the world one unset. Golden tests
    `v72_dungeon_player_die_notify_names_the_murderer_at_4` and
    `v72_world_player_die_notify_names_the_murderer_at_14`.
  - Not settled here: QST-240 (no Theater target code reached), CMB-32's unnamed damage mixin
    keys and CMB-109's inputs (045).
- [11-27-2026] (13:44:54) `feat/proto-v72-recovered-command-ids-2`, second pass over the section 4
  command id blockers, static analysis of the 7.2 client as in the first pass. Two new filters:
  every command the dump pairs with a base name is below 30000, and the dump's 62 commands above
  it are all unnamed, so an id above 30000 is a post-3.4 command; a field's obfuscated name is
  the same in every message, so a candidate must carry the names mapped fields already give.
  - `ActivityPlayOpenAnimNotify` 1920 (`activity_id` 13). Its sender (0x14ED40C10), an activity
    module method that 28 activity pages call, sends the ActivityInfo's activity id, sets the
    ActivityInfo bool at field 10 and raises client event 720; a page calls it only while that
    bool is clear (0x1482A2F10). Of the other five candidates, 34534 and 35729 are above 30000 and
    7388's and 29681's senders take a bare id. Field 10 is open question 8.
  - `EnterIrodoriChessDungeonReq` 22129 (`level_id` 14, `is_hard_map` 15) and `Rsp` 2275
    (`retcode` 15, `is_hard_map` 1, `level_id` 3), base commands 1868 and 1869. 2275 is the only
    unmapped command with a retcode, a level and a bool; of the three requests with a level and a
    bool only 22129 shares its bool's obfuscated name, which also sits beside the level in 2703
    and 3364 with a card list. 22129's sender (0x151E0F0C0) is called with a level and false from
    one page and the page's level and true from another; the activity dispatcher routes 2275 to
    0x14ED7F980, which toasts a retcode and otherwise branches on the bool.
  - Narrowed, not mapped: `HideAndSeekSelectAvatarRsp` is one of 3599, 4006, 23009 and 26801 and
    `HideAndSeekSetReadyRsp` one of 3978, 7735, 20053 and 27487, the unmapped replies of the
    right shape in the multistage dispatcher (0x153A07420) that takes 8658 and 27576; the
    requests' senders keep no pending state and most of the replies only toast.
    `BackRebornGalleryReq` is likely 2858, sent by the gallery manager (0x151F3BF00, next to the
    `InterruptGalleryReq` sender) from three pages' confirm dialogs, with 24472 the other gallery
    manager candidate (sent after an interrupt, a restart); the manager's dispatcher toasts both
    candidate replies, 21366 and 28189. `PlayerGetForceQuitBanInfoReq`: the 26490 handler
    (0x148DE1730) sends `BackMyWorldReq` when no ban applies, so the request opens the leave flow;
    375 and 26756 are the match module's only unmapped empty requests.
  - Absent: `SeaLampTakePhaseRewardReq`. Its shape fits 34102, above 30000 in a module whose
    every command is, and 25678, an activity module request eight activity pages send.
  - Still unknown, not reached: `GCGPVEStartGameRsp`, `FurnitureMakeHelpReq`,
    `EquipRoguelikeRuneReq` and `TriggerRoguelikeRuneReq` (the dispatcher handling 29382 takes no
    other roguelike reply), `FleurFairMusicGameStartReq`, `HomeUpdateFishFarmingInfoRsp`, the GCG
    pick and journey messages and the PRO-181 activity requests.
  - 3364, mapped as `BartenderGetFormulaRsp` on its retcode alone, holds a card list, a level and
    the bool 22129 carries, like the 2703 request; it looks like an Irodori chess card reply.
- [11-27-2026] (14:12:45) `fix/proto-v72-chair-die-blueprint-fields`, three fields the 11-27
  packet log showed unmapped or suspect.
  - Mapped: `EvtAvatarLockChairReq.direction` 11 and `EvtAvatarSitDownNotify.direction` 7
    (PRO-203). Official 3.4 has neither field; base carried each as `unknown_01` and now names it
    `direction` (`names.toml`). The dump's only int32 in each class sits at offset 0x20 under one
    obfuscated name, AstaPS names both `direction` at the same numbers, and the 6.5, 6.6 and 7.0
    schemas name the int32 of both messages `direction`, as official 3.4's stand-up notify names
    its int32. The server never reads it; the sit-down forward now carries it to the scene, so v65,
    v66 and v70, which already numbered it, map it too. Golden test
    `v72_chair_lock_and_sit_down_carry_the_direction_at_11_and_7`, seen failing first.
  - Checked, no change: `AvatarDieAnimationEndReq.die_guid` at 6. The dump's class holds only
    `reborn_pos` 10, `die_guid` 6 (uint64, offset 0x20) and `skill_id` 14, all under their real
    names, so 6 is `die_guid`. The 7.2 client fills it with the dead avatar's entity id: a
    gate trace has 134217736 (0x08000008), the avatar entity id of the ability invokes beside
    it, while the session's guids are 64-bit. Official 3.4's `onAvatarDieAnimationEndReq` only
    echoes `die_guid` and `skill_id` into the reply and acts on `reborn_pos`; `revive.rs` echoes
    the same way and never looks the value up, so the handler is right.
  - Not decided: `HomeBlueprintSlotInfo` field 4, the dump's second bool (obfuscated, offset
    0x34, beside `is_allow_copy` 15 at 0x35). The 9551 reply's handler (0x151B6EDD0, from the
    home dispatcher 0x151B7F310) hands the slot list to 0x14EBE37B0, which gives each slot a
    share state of 2 when 0x34 is set and of `is_allow_copy` otherwise. Official 3.4, 6.5 and
    6.6 name the slot's second bool `is_save_from_other`, but the 7.0 schema names it
    `is_copy_need_approval`, which base lacks; either reads as a third share state, and what the
    page shows for state 2 was not reached. Official 3.4's `HomeBlueprintSlotData::toClient`
    never sets `is_save_from_other`, and neither does the server, so nothing on the wire waits
    on it.
- [11-27-2026] (14:51:05) Client recovery on `fix/proto-v72-excel-keys-and-framing`, not settled:
  - FEA-286: the version dump has `GearActivityFinishPlayPictureRsp` (`is_success` 1, `retcode`
    2) without a cmd id and neither request; every dump command whose only field is a `bool` is
    named, so the finish request is not in the dump under its 3.4 shape. Official 3.4's flow is `GearActivityStartPlayPictureReq`
    (empty: the jigsaw must be open, the server stamps the start time), then
    `GearActivityFinishPlayPictureReq { is_success }`, whose success records the duration and
    counts the gear config's jigsaw `quest_state_trigger_id` once. Both ids and the request's
    field number wait on the client's command classes.
  - PLT-78: the chunking rule and whether the client compresses its own frames wait on the
    client's packet sender (026).
  - The disassembly session closed partway through this task and was not reopened (other agents
    share it), so neither was read; nothing was mapped and no golden test changed.
- [11-27-2026] (14:40:06) `fix/proto-v72-activity-open-anim-field`, the two re-checks the second
  pass raised, from static analysis of the 7.2 client. Golden tests seen failing first.
  - Remapped: `ActivityInfo` field 10 is `is_play_open_anim`, not `is_banner_cleared` (open
    question 8). The 1920 sender sets the bool at 10 (offset 0x88) and the pages' opening check
    (0x1482A2F10) plays only while it is clear, the state official `playOpenAnim` stores. No
    banner path reads an `ActivityInfo` field: the banner close (0x1504D8630) sends 26842
    through 0x14ED5E490 and raises event 722, the 28239 handler (0x14ED17CC0) only toasts its
    retcode, and the `ActivityBannerNotify` handler (0x14ED57370) queues the page from the
    notify's own pair. AstaPS's 10 for `is_banner_cleared` is dropped, so the 7.2 wire no
    longer carries a cleared banner as a played opening; the generator now lets an override
    take a number from the AstaPS field holding it. The unmapped bools 11, 1750 and 2035 stay
    unnamed (the info notify handler 0x14ED5ED30 raises event 718 when 2035 turns true and
    0x14ED18AC0 reads it for type 5004; nothing ties any of them to the banner). Golden test
    `v72_activity_info_carries_the_played_opening_at_10_and_no_banner_cleared_flag`.
  - Unmapped: 3364 is no `BartenderGetFormulaRsp`. Its uint32 carries the 7.2 name of
    `level_id` (`BartenderLevelProgressNotify`'s and hundreds of others), which no version of
    that reply has, and its list and bool carry the names 2703 holds. 2703's two senders
    (0x14BC25FE0, 0x14BC27BA0) are methods of the tower defense helper class (its other methods
    take the tower defense camera data): one sends a level and a skill list, the other a level
    with the bool set and no list. Starlight-Protocol V70 holds the same pair as
    `TowerDefenseEnterDungeonReq` 20734 and `Rsp` 28278 (`skill_id_list`, `level_id`,
    `is_restart`) beside a separate `BartenderGetFormulaRsp` (9341, affix list, `is_new`,
    formula id). No 7.2 dispatcher compares against 3364. The pair stays out of base, as no plan
    handles it. The comparer's `name_translation.toml` pairing is dropped with it.
  - Unmapped, relied on 3364: `EnterIrodoriChessDungeonReq` 22129 and `Rsp` 2275. The
    `is_hard_map` reading came from the bool name 22129 shares with 2703 and 3364, which is the
    tower defense restart flag. 22129's sender (0x151E0F0C0) is called from the puzzle fighter
    pages (the PVE dialog with false, the end dialog's restart with true), and Starlight-Protocol
    V70 holds a 20439 and 5369 pair of the same shapes with the restart bool. Base keeps
    commands 1868 and 1869; the Irodori chess entry has no 7.2 command again. Golden test
    `v72_tower_defense_and_puzzle_fighter_enter_commands_stay_unmapped`.
  - Server: no change. `ActivityInfo` already reports the played opening and the cleared banner
    as official `toClient` does, and `ActivityPlayOpenAnimNotify` stores the played state; a
    test now pins both (062). Official delivery and salesman kinds clear the played opening on
    their day refresh; neither reset is built (062).
- [11-27-2026] (14:06:50) `fix/proto-v72-quest-chapter-fields`, the section 4 quest and chapter
  field recoveries (QST-122, QST-125, QST-239, PRO-164, PRO-167, PRO-182). Nothing mapped: the 7.2
  client database was not open for static analysis, and every item below needs a reader to tell
  two candidates apart. What the version dump and the 6.5, 6.6 and 7.0 schemas settle:
  - `DailyAttendanceDataNotify` (QST-122) has seven uint32s; 1 and 13 have no 3.4 counterpart.
    The 6.5, 6.6 and 7.0 schemas carry the same seven, Starlight-Protocol naming one
    `daily_attendance_reward_id` with nothing to show the client reads it.
    `DailyAttendanceTakeRewardRsp`'s 9 is a uint32 with no 3.4 counterpart, unnamed since 6.5.
  - The "Use Long-Term Encounter Points" button (QST-125): the dump has no attendance class
    beyond the notify, the claim pair and `TakeDailyTaskScoreRewardReq`, and the logged sessions
    with the commission page open show no undecodable request tied to it.
  - The coop var maps (QST-239) are `SaveMainCoopReq` 4 and 5 and `MainCoop` 2 and 7: their only
    `map<uint32, int32>` fields, 4 sharing an obfuscated name with 2 and 5 with 7. Which pair is
    `normal_var_map` and which `temp_var_map` is open.
  - `ChapterStateNotify` (PRO-164): 8 holds a nested bool 14 and uint32 12, 11 a uint32 7 and
    bool 11; the two bools share one obfuscated name, as base's two `is_limit`. Which nested
    message is the level and which the begin time is open.
  - The parent quest lists (PRO-167) are `CityReputationQuestInfo`'s 6 and 8, its only repeated
    fields; `CityReputationInfo` holds them only through `quest_info`. Their order is open.
  - `cur_challenge_id` and `expedition_count` (PRO-182) are `ExpeditionActivityDetailInfo`'s 2
    and 6, its only unmapped uint32s. Their order is open.
- [11-27-2026] (14:51:49) `fix/proto-v72-quest-chapter-fields`, the same six items from the 7.2
  client by static analysis, once the database was open again. A repeated or map field's dump
  offset is its codec's static slot, so the class's parser or writer ties each slot to its tags
  and its instance offset; the scalars' dump offsets are instance offsets.
  - Mapped: `DailyAttendanceDataNotify.reward_id` 1, a new base field (QST-122). The daily task
    module's 7297 handler (0x1501B8480, from its dispatcher 0x1501B8620) copies 1 to the module's
    0x170; the commission page (0x14B9635B0) looks it up in the same table, the same way, as the
    score reward's `score_reward_id` (0x14B9683E0) and lists that preview's items. The server
    sends the attendance reward row's preview for the player's level. The notify's 13 (module
    0x188) has only an uncalled getter, and the 4259 handler reads only the reply's retcode, so
    13 and the reply's 9 stay unmapped.
  - Mapped: `CityReputationQuestInfo.finished_parent_quest_list` 6 and
    `taken_parent_quest_reward_list` 8 (PRO-167). The class's parser (0x152143580) reads tags 48
    and 50 into 0x18 and 64 and 66 into 0x20; the city module's parent quest state (0x14EBACAB0)
    gives taken for a quest in 0x20, claimable for one in 0x18 only and not finished otherwise,
    the states its level reward check (0x14EBA9120) gives `taken_level_reward_list`, and its
    reward dot (0x14EBAB760) compares the two counts.
  - Settled, nothing to build (QST-125, 060 open questions 2 and 3): the module has three
    senders, the claim (0x1501B3630), `TakeDailyTaskScoreRewardReq` (0x1501B30E0) and the
    commission city choice (0x1501B7050, answered by 27919's retcode and city id). The score claim
    (0x1501B5EB0) opens a dialog when stages are claimable; the dialog shows those stages and the
    long-term store's and its confirm sends the score request with `is_claim_daily_attendance`
    set; with none claimable it sends the request with the flag clear. No request carries the
    long-term store.
  - Narrowed, not decided: the coop var maps (QST-239). The `SaveMainCoopReq` writer (0x14A962820)
    puts 4 from the client coop data's 0x28 dictionary and 5 from its 0x20 one (sender
    0x14EA53970); which is the temp var map needs the coop action runner, not located.
    `ChapterStateNotify` (PRO-164): the handler (0x153490C80) passes 8's bool to a debug toast
    with the chapter state and shows a fixed tip on 11's; it never reads either uint32, so nothing
    tells the level from the begin time. `ExpeditionActivityDetailInfo` 2 and 6 (PRO-182): no
    reader located.
- [11-27-2026] (15:01:59) `docs/proto-v72-field-audit-6`, PRO-148's sixth batch: the 40 most-sent
  server-sent messages of a 7.2 client session's server log that no earlier pass had checked by
  reader (ties at two sends taken in reverse name order), plus the nested types their handlers
  reach, all from static analysis of the 7.2 client. Each class was found by its cmd id; its
  parser gives every tag's wire type and the instance offset it fills, and the class's field
  table gives that offset's type. A group of same-typed fields is settled by a handler, by the
  copy into a client record, or by the field's obfuscated instance name, which one real name
  keeps in every class, against a field another class maps under the same name.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and no shared instance name pairs with a different v72
    field, so no override, proto line or golden test changes.
  - Checked by their readers (4, plus 1 nested type): `MailChangeNotify` (the 1675 handler,
    0x15008A940, adds or updates each mail of the list at 14 by its `MailData` id 1; the
    unmapped list at 1 only updates mails the client already holds; 5 the only uint32 list),
    `QueryCodexMonsterBeKilledNumRsp` (0x14A923840 pairs each id of 9 with the count at the same
    index of 3; 10 is not read there, as the pinned evidence has it), `GetAreaExplorePointRsp`
    (0x153A3FB20 shows the error for a nonzero 8, then keys the module's dictionary by each id
    of 1 with the value at the same index of 4; 1 shares its name with `GetSceneAreaRsp`'s
    `area_id_list` 11), `GetShopRsp` (0x148993740 reads only the shop at 15 on success; the
    uint32 at 10, the version dump's `shop_type`, which base lacks, is read only on
    `RETCODE_SHOP_NOT_OPEN` for shop type 105000, a post-3.4 shop, so it stays out),
    `BlossomBriefInfo` (the record copy at 0x14F9B1E50 takes 1, 3, 4, 7, 8, 10, 11, 12 and the
    position at 14, with 4 copied beside the reward id 8; the other uint32 at 9 and the bool 13
    are not read there, so `monster_level` stays at 4 and 9 stays unmapped).
  - Checked by their parsers, single fields or one field per type (36):
    `AchievementUpdateNotify`, `ActivityInfoNotify`, `ActivityUpdateWatcherNotify`,
    `AllMarkPointNotify`, `GetSceneAreaRsp`, `GetWidgetSlotRsp`, `GroupLinkAllNotify`,
    `GroupLinkChangeNotify`, `PlayerInvestigationAllInfoNotify`, `PlayerLevelRewardUpdateNotify`,
    `PlayerNicknameAuditDataNotify`, `PlayerOfferingDataNotify`, `PlayerRoutineDataNotify`,
    `PlayerSignatureAuditDataNotify`, `PlayerStoreNotify`, `PlayerWorldSceneInfoListNotify`,
    `PullRecentChatRsp`, `PushTipsAllDataNotify`, `QuestGlobalVarNotify`, `QuestListNotify`,
    `ReliquaryPendingDataNotify`, `SceneDataNotify`, `SceneForceUnlockNotify`,
    `ScenePlayInfoListNotify`, `ServerTimeNotify`, `TaskVarNotify`, `ToTheMoonEnterSceneRsp`,
    `TribalReputationDataNotify`, `UnlockedFurnitureFormulaDataNotify`,
    `UnlockedFurnitureSuiteDataNotify`, `WatcherAllDataNotify`, `WidgetGadgetAllDataNotify`,
    `WorldAllRoutineTypeNotify`, `WorldDataNotify`, `WorldOwnerBlossomBriefInfoNotify`,
    `WorldPlayerInfoNotify`.
  - Nested types settled by name and elimination: `GroupLinkBundle` (`is_activated` 1,
    `bundle_id` 5, `center` 9, `radius` 10 and `scene_id` 15 by name, `is_show_mark` 14 the
    other bool), `ScenePlayInfo` (`play_type` 1, `is_open` 2 and `play_id` 4 by name, `entry_id`
    15 the last uint32), `CityInfo` (`level` 7 and `city_id` 14 by name, `crystal_num` 12 the
    last uint32), `PushTipsData` (both by name), `PlayerOfferingData` (`offering_id` 7, `level`
    11 and `is_first_interact` 5 by name, `is_new_max_level` 14 the other bool).
  - Left unmapped, none filled by the server: `MailChangeNotify` 1, `GetShopRsp` 10,
    `WorldPlayerInfoNotify`'s `BeyondPlayerInfo` list 15, `SceneDataNotify` 3, 6 and 7 (the
    dump's `scene_id`), `PlayerWorldSceneInfoListNotify` 693, `PlayerWorldSceneInfo` 3 and 9,
    `GroupLinkBundle` 7 (the `GroupLinkShowAreaState` enum, which base names `show_area_state`)
    and 12, `PlayerOfferingData`'s uint32 map at 2, and `ReliquaryPendingDataNotify`'s uint32 at
    1 and its list at 4 (entries of a uint64 at 5 and uint32 lists at 7 and 10); the server sends
    the last one empty, which is all its arrival needs.
  - Not reached: `ActivityInfo` (it stays on the 11-26-2026 (16:10:00) list) and the shared
    types the batch carries (`MailData`, `Item`, `OnlinePlayerInfo`, `MapMarkPoint`,
    `PropValue`, `ContentAuditInfo`), whose numbers match the client's but whose same-typed groups
    were not read.
  - Next pass, the rest of the log by count: `PlayerFishingDataNotify`, `PlayerDataNotify`,
    `PlatformStartRouteNotify`, `PathfindingEnterSceneRsp`, `OpenStateUpdateNotify`,
    `MetNpcIdListNotify`, `LevelTagDataNotify`, `ItemCdGroupTimeNotify`, `HostPlayerNotify`,
    `HomeMarkPointNotify`, the home avatar and bgm notifies, `GivingRecordNotify`, the social,
    blacklist, emoji, bargain and investigation monster replies, the GCG data notifies,
    `GadgetChainLevelUpdateNotify`, `GachaSimpleInfoNotify`, `ForgeDataNotify`, the fireworks
    notifies, the finished talk and parent quest notifies, `DailyTaskUnlockedCitiesNotify`, the
    coop, cook, compound and combine data notifies, `CodexDataFullNotify`,
    `CityReputationDataNotify`, the catalogue watcher notify, `BlossomBriefInfoNotify`, the
    battle pass notifies, `AvatarPriorityListNotify`, `AvatarExpeditionDataNotify`,
    `AranaraCollectionDataNotify`, `ActivityScheduleInfoNotify` and `AchievementAllDataNotify`.
- [11-27-2026] (14:40:00) `fix/proto-v72-combat-avatar-activity-fields`, the avatar and activity
  blockers of CHECKLIST section 4, from static analysis of the 7.2 client. Each mapping is an
  `overrides.json` entry with a golden test seen failing first.
  - `TeamHexenzirkelChangeNotify` (base command 1870, 7.2 25838): `info` 9 holding
    `TeamHexenzirkelInfo.hexenzirkel_level` 1. The team counter module that handles 29960
    handles 25838 (0x151AADF00) and builds its state from it (0x150EA75E0); both read only the
    sum of the nested uint32s at 1 and 4 and compare it with a config threshold, so 057's single
    level at 1 reads the same as any split. 7.2 field 4 stays unmapped. Golden test
    `v72_team_hexenzirkel_change_notify_is_25838_with_the_level_at_9_1`; ACC-191.
  - `TreasureMapRegionInfo`: `current_progress` 6, `goal_points` 7, `is_find_mp_spot` 9,
    `is_done_mp_spot` 10. The region notify handler (0x14ED630A0) toasts the stored 7 with the new
    6 and its rise when 6 grows short of 7; the map mark refresh (0x14ED71220) marks a region's mp
    spot once its start time has passed, 9 is set and 10 is clear.
    `TreasureMapActivityDetailInfo`: `active_region_index` 2 (the end check at 0x1520FB6B0 ends
    the play once 2 passes the last region), `currency_num` 6 (the currency notify's handler
    writes its only uint32 there, and the dump gives both the same obfuscated name),
    `total_mp_spot_num` 9 by elimination (the last of the nine 3.4 fields; no 7.2 reader found).
    Golden test `v72_treasure_map_detail_reads_its_progress_currency_and_active_region`; FEA-273.
  - `AvatarWeaponSkinDataNotify` field 7 (uint64): the notify handler (0x1507FE9B0) stores it on
    the avatar module, whose only reader formats it as seconds since the epoch into the message
    the change reply handler (0x1508008F0) shows when it refuses a `USE_TIME_TYPE_LEY_LINE` skin
    (the row's use time type, `OHIOEHOEJMI`, at offset 0x6C) with `RET_BAN_WEAPON_SKIN` (188):
    a skin ban end. Not mapped: base has no such field and nothing here bans a skin, so the
    unset field already reads as no ban (056, ACC-156).
  - Not settled here: what refreshes the field weapon model after a skin change (056), the 7.2
    `Summon` keys of `hasDrop` and `isElite` (045, 048) and whether CMB-33's overridden area
    level reaches the non-reaction damage (045; the reaction coefficient reads it).
- [11-27-2026] (15:18:19) Client recovery on `fix/proto-v72-gear-picture-and-framing`, static
  analysis of the 7.2 client, finishing the two items the 14:51:05 entry left open.
  - FEA-286: the 7.2 client has no command for the gear picture flow. Every command class overrides
    the cmd id getter with a 16-byte-aligned `mov ax, imm16; ret`. The client holds 4023 such
    functions: one per `CmdId` of the version dump's single-file export (4012, with two classes each
    for 1004, 1017, 1027, 1028 and 2002, as the export has them), and 11 that are not command
    getters (18, 47, 59, 92, 256 three times, 257, 65535, a second 58 beside the 47 to 92 run, and
    21589 in a stream reader). The export's `GearActivityFinishPlayPictureRsp` (`retcode` 2 at 0x18,
    `is_success` 1 at 0x1C) has no `CmdId`, and no command class carries its pair of obfuscated
    field names, so the reply has no cmd id getter. The two 7.2 messages whose only field is
    `is_success` at 1 (the request's 3.4 shape) have none either. The empty start request cannot be
    told from the export's other empty commands by shape. The 7.1 client still had both: its getters
    return 24010 for the reply and 24411 for the request (Genshin-Reverse's 7.1 ids), so 7.2 dropped
    the flow and kept the classes. The activity dispatcher (0x14ED85190) routes 346 cmd ids, each
    with a class in the export. Nothing to map; FEA-286 is blocked on the 7.2 client lacking the
    request, and the server side stays unbuilt with the gear kind (062).
  - PLT-78, the client's send path: the KCP session send (0x147E01FE0) takes a pooled packet, sets
    the head's `client_sequence_id`, `sent_ms` and `flags` (a value the message gives) and hands it
    to the frame writer (0x14A44CA20). The writer emits `0x4567`, the cmd id, the head size, the
    head, the body size, the body from the message's own `WriteTo` and `0x89AB`, then XORs the frame
    with the session key. The head writer (0x14CD895B0) emits field 3 from 0x30, 6 from 0x20, 7 from
    0x34, `decompressed_len` 8 from 0x28, `chunk_id` 9 from 0x2C and `total_chunks_count` 10 from
    0x18; the send path never sets the last three, and the pool drops a packet's head when it takes
    the packet back, so they go out as 0. The writer calls no encoder and never splits: one message
    is one frame. A frame over 299 999 bytes is not sent at all (the send returns before queueing
    it); any other is copied and queued for the native KCP thread (0x141DF7FE0). The client never
    compresses or chunks its own frames.
  - The receive side, for 026: the frame reader (0x14A44D6F0) parses the body as one fixed message
    class instead of the cmd id's when `total_chunks_count` is not 0, and when `decompressed_len` is
    not 0 decodes the body into a buffer of that size with a shared-dictionary decoder whose
    signature is the Oodle Network TCP decoder's (state, dictionary, source, source size, target,
    target size), reporting client error 4009 when it fails. The chunk reassembly after that was not
    followed, so outbound chunking stays unbuilt.
  - Nothing mapped, no golden test changed, no protocol change.
- [11-27-2026] (15:40:00) `feat/proto-v72-recovered-command-ids-3`, third pass over the section 4
  command id blockers, static analysis of the 7.2 client. New route: the client registers every
  message class in one table ordered by cmd id, so a cmd id's rank among the dump's ids gives
  its class's type info, whose references are its builders and senders. Each mapping is an
  `overrides.json` entry with a golden test seen failing first.
  - `ReceivedTrialAvatarActivityRewardReq` 20742 (`trial_avatar_index_id` 2). Its one sender
    (0x14ED60F70), an activity module method, is called by two trial pages with their stored
    index; 27918 and 26598, the other unmapped commands holding only the index's name, have no
    sender and no dispatcher case (PRO-181).
  - The card game pick notifies, base commands 1871 to 1875: `GCGPickInfoNotify` 2783,
    `GCGPickSelectNotify` 5387 (`cur_pick_list` 11, `uid` 13), `GCGPickFinishNotify` 25013
    (`force_stop_uid` 1, `is_force_stop` 2), `GCGPickRoundInfoUpdateNotify` 23317 (`round_info`
    13) and `GCGPickDetailNotify` 25716 (`round_info` 3, `candidate_pick_list` 7,
    `player_info_list` 13, `game_id` 4, `match_id` 14, `first_hand_uid` 6, `business_type` 15),
    with `GCGPickRoundInfo` (`player_pick_info_list` 9, `cur_pick_list` 5, `round` 10) and
    `GCGPickPlayerInfo` (`card_face_list` 3, `pick_list` 10, `uid` 8). All are cases of the pick
    dispatcher (0x1505D1CC0) and carry the names the mapped select and confirm requests give.
    Left unmapped: the finish close time and the round expire time, fixed32 in 7.2 and uint32 in
    base, and the round's `cur_uid` and `cur_pick_num`, the uint32s at 14 and 12 that nothing
    orders (GCG-104).
  - Narrowed, not mapped (GCG-104): `GCGPickDetailReq` and `GCGPickGiveUpReq` are 23809 and
    26712, the pick module's only empty requests, both sent from one yes or no callback (yes
    sends 26712, no sends 23809); their replies are 25599 and 21488, which only toast. The
    select and confirm replies are 24510, which only toasts, and 6993, which on failure puts the
    reply's list back into the pick state.
  - Absent, by the obfuscated name rule: `EquipRoguelikeRuneReq` and `TriggerRoguelikeRuneReq`
    with their replies (only `RoguelikeDungeonActivityDetailInfo` holds the two rune lists'
    names, at 1 and 4, and only `RogueStageInfo`'s rune record the rune id's; PRO-178);
    `GravenInnocencePhotoFinishReq` (no command holds `object_id`'s name),
    `UpdateSalvageBundleMarkReq` (`challenge_type`'s), `BlessingAcceptGivePicReq` (`uid`'s and
    `index`'s together) and `SumoSwitchTeamReq` (`activity_id`'s and `stage_id`'s together;
    PRO-181).
  - Narrowed: `FurnitureMakeHelpReq` (HOM-42, PRO-158). Of the empty unmapped requests from
    5161 up, only 5161 and 7994 are sent by home module methods; 5161 pairs with 314 over the
    home manager's 0xF0 object, while the help reply is 2044, whose handler toasts the furniture
    make help retcodes 9756 to 9760. The ids below 5161 were not swept.
  - `PlayerGetForceQuitBanInfoReq` (FEA-331): 26756 is sent only by a co-op quick interaction
    with a cooldown, so it is not; 375 is sent when a match module page opens, and the 26490
    handler leads to the leave flow (`BackMyWorldReq` or a leave dialog) when no ban applies, so
    375 stays likely but unproven.
  - Still unknown, not reached: `GCGPVEStartGameRsp`, `FleurFairMusicGameStartReq` (no 7.2 name
    for `music_basic_id` is known), `HomeUpdateFishFarmingInfoRsp`, `JourneyInvitePickGameReq`,
    `AkaFesRhythmFinishPlayReq`, `GachaActivityTakeRewardReq`,
    `GearActivityFinishPlayPictureReq`, `SpiceActivityFinishMakeSpiceReq`,
    `HideAndSeekSelectAvatarRsp`, `HideAndSeekSetReadyRsp` and `BackRebornGalleryReq`.
- [11-27-2026] (20:01:13) `fix/proto-v72-gcg-pick-fields`, the card game pick leftovers (GCG-104,
  static, 7.2 client):
  - Base `GCGPickFinishNotify.close_time` and `GCGPickRoundInfo.expire_time` are now `fixed32`,
    the 7.2 wire type (agent assumption, open for the human to revisit). The lock forbids a type
    change in place, so each old number is reserved and the field moved to the next free one
    (`close_time` 4, `expire_time` 7). Both map: `close_time` 6 (the finish class's only fixed32;
    the finish handler raises event 1456 with it when the force stop flag is clear) and
    `expire_time` 8 (the round info's only fixed32). No server code writes either field yet.
  - `GCGPickRoundInfo.cur_uid` is 12 and `cur_pick_num` 14. The select notify handler
    (0x1512C39A0) checks 5387's uid against the round state's copy of 12 and toasts both uids on a
    mismatch, then checks the size of 5387's list against the copy of 14 and toasts the count.
    The client's own log lines for these checks name them "uid is inconsistent with local
    RoundData" and "CurPickList.Count". The round state merge (0x15381BFD0) swaps the four uint32s
    pairwise on copy, so 12 lands at state offset 0x30 and 14 at 0x34.
  - `GCGPickDetailReq` 26712 and `GCGPickGiveUpReq` 23809 (base commands 1876 and 1877). Only one
    callback (0x1512CCCD0) sends either: yes sends 26712 (0x1505DAFE0), no sends 23809
    (0x1505DBD30). The module's one two-button dialog (0x1512CE8B0, its delegate on the module)
    is armed only by the fieldless `GCGPickInfoNotify` 2783, whose handler first drops the pick
    state. Yes rejoins, since the detail notify's handler rebuilds a missing state and opens the
    page (the client also has a pick reconnect text key and a `RetGcgPickBackNoGame` retcode), so
    no gives the draft up. Inferred from that wiring: the dialog's text and the delegate's method
    are runtime values, so the in-game check on GCG-104 confirms it.
  - Still unmapped: the pick replies (select and confirm 24510 and 6993, detail and give up 25599
    and 21488, each pair in an unproven order) and `JourneyInvitePickGameReq`.
- [11-27-2026] (19:35:17) `fix/proto-v72-absent-commands-census`, the remaining unmapped commands
  of section 4 against the cmd id getter census (15:18:19 entry: one getter per `CmdId` of the
  single-file export, so an export class without a `CmdId` has no command in 7.2). Each message's
  3.4 shape was looked up in the export by its field names, and every class holding those names
  was checked for a `CmdId`. A field's obfuscated name is the same in every class, so a command
  that never holds a name cannot carry the field.
  - Absent from 7.2 (PRO-181, PRO-179, PRO-180):
    - `AkaFesRhythmFinishPlayReq` and `Rsp`: the export's only classes of their shapes (`level_id`
      1, `score` 2, `is_success` 3; and the same with `retcode` and `is_new_record`) have no
      `CmdId`. The one command holding `score`, `is_success` and `level_id` together is
      `FungusFighterTrainingGallerySettleNotify` (28314); 29306 holds `is_succ`, another name.
    - `GachaActivityTakeRewardReq` and `Rsp`: the classes holding only the robot map, and the map
      with `retcode`, have no `CmdId`; the map's obfuscated name is also the robot map of
      `GachaActivityDetailInfo`, and no command holds it.
    - `SpiceActivityFinishMakeSpiceReq`: its class (`stage_id`, `is_success`, the turn count and
      the material list) has no `CmdId`, nor has the named `SpiceActivityFinishMakeSpiceRsp`; no
      command holds the list's or the count's obfuscated name.
    - `SumoSwitchTeamReq`, `UpdateSalvageBundleMarkReq` and `Rsp`, `CoinCollectChooseSkillReq`
      and `Rsp`: named in the export without a `CmdId`; no command holds `activity_id` with
      `stage_id`, `challenge_type` or `choose_skill_no`.
    - `BlessingAcceptGivePicReq`: the export's two classes holding only `uid` and `index` have no
      `CmdId`, nor has the named `BlessingAcceptGivePicRsp`; no command holds the pair.
    - `GravenInnocencePhotoFinishReq` and `Rsp`: only `GravenInnocencePhotoObjectInfo` holds
      `object_id`, so no command can carry it.
    - `FleurFairMusicGameStartReq` and `Rsp`: the export has no class of their shape. Their one
      field's obfuscated name is fixed by the music game start classes, which hold it beside
      `import_from_ugc_guid` and a bool (3.4's `MusicGameStartReq` shape); every class holding
      it lacks a `CmdId`.
    - `GearActivityFinishPlayPictureReq`: as the 15:18:19 entry found, no command has its shape
      and its reply has no `CmdId`; PRO-181 listed it as an open id.
  - Not settled by the census: their 3.4 shapes (empty, a retcode, one id) fit commands that do
    have a `CmdId`, so each stays narrowed as the earlier passes left it.
    `FurnitureMakeHelpReq` (5161 or 7994), `PlayerGetForceQuitBanInfoReq` (375),
    `HomeUpdateFishFarmingInfoRsp` (28284), `HideAndSeekSelectAvatarRsp` (3599, 4006, 23009,
    26801) and `HideAndSeekSetReadyRsp` (3978, 7735, 20053, 27487), `BackRebornGalleryReq`
    (2858, 24472) and `GCGPVEStartGameRsp`. Official 3.4 answers `FurnitureMakeHelpReq` through
    `FurnitureMake::onHelpHomeOwner`: the visitor helps the owner of the realm they stand in,
    with no field naming the owner.
  - `JourneyInvitePickGameReq`: the export holds `JourneyStartPickGameReq`'s shape (`id`,
    `level_id`, a repeated uint32) without a `CmdId`, as the prerequisite says, and four classes
    holding only `id` at 1, and one holding `retcode` at 1 and `id` at 2, also without one. Three
    unmapped commands hold `id` alone: 23771, 8851 and 87. 23771's one sender (0x14C6AC2E0) is a
    confirm dialog callback that sends the id at its object's 0x250; whose dialog it is was not
    reached, so nothing is mapped (GCG-104).
  - Nothing mapped, no protocol change, no golden test.
- [11-27-2026] (15:14:05) `fix/world-combat-72-reaction-types`, client recovery for the reaction
  challenges, not reached. The 7.2 `ElementReactionType` past 37: the 7.0 and 7.1 dumps number 38
  to 48 identically (`PhlogistonSolidification` 38 to `StarSwirlWind` 48, `MoonCrystallizeWater`
  42, `StarSwirlIce` 47), but the 7.2 database has no local type for the enum and its string
  list cannot be built inside one small call, so neither the 7.2 numbering nor the client's
  grouping of the Moon and Star reactions was read; world-combat names none of them and the
  challenge sets stay official 3.4's. QST-240's Theater target code was not reached either.

- [11-27-2026] (14:58:17) `fix/proto-v72-gcg-settle-and-gauntlet`, card game fields from static
  analysis of the 7.2 client, each an `overrides.json` entry with a golden test seen failing
  first. 7.2 field names are the same obfuscated token wherever 3.4 uses the same field name
  (`skill_id`, `schedule_id` and `best_win_count` agree across the messages already mapped), which
  places a field once one of its messages is read.
  - `GCGArenaSettle`: `cur_win_count` 3, `cur_fail_count` 11, at `GCGSettleNotify.arena_settle`
    512 (named in the dump). The settle page's arena list (0x14B5F28A0) shows the uint32 at 3 as
    the wins and lights the fail hearts (0x14B5EA5D0) by the arena value row's fail limit minus
    the uint32 at 11. `GCGArenaScheduleDetailInfo` takes the same names: `cur_win_count` 5,
    `cur_fail_count` 4; its other three unmapped uint32s (12, 6 and 1) have no other message.
    Golden tests `v72_gcg_settle_notify_takes_the_arena_settle_at_512_with_wins_at_3_and_fails_at_11`
    and `v72_gcg_arena_schedule_detail_counts_the_run_s_wins_at_5_and_fails_at_4`; GCG-102.
  - `GCGMsgNoDamageSkillResult` (message 1663): `target_card_guid` 4 and `effect_element` 3, the
    7.2 names of `GCGMsgSkillResult`'s mapped target (6) and element (8); the duel history reader
    of the no damage result (0x1499E49D0) looks the card up by 4 and compares 3 against an
    element. Multi already fills both. Golden test
    `v72_gcg_no_damage_skill_result_names_its_target_at_4_and_its_element_at_3`; PRO-143.
  - PRO-143's list, narrowed: 7.2's `GCGMsgPhaseChange` has no map field (only the allowed list,
    both phases and the detail), and 7.2's `GCGMsgSkillLimitsChange` has none either (the list at
    3, a uint32 at 14 and a `GCGReason` at 13), so `allow_controller_map` and
    `card_limits_change_map` are absent in 7.2. The 7.2 `Discover` has two bools (2 and 6), neither
    under the 7.2 name of `DoRoguelikeDungeonCardGachaRsp.is_can_refresh`. Still unplaced:
    `GCGMsgSkillResult`'s `src_card_guid`, `result_seq` and `from_result_seq` are its 7, 2 and 12
    in some order (the three names it shares with the no damage result's 5, 2 and 7), its
    `last_hp`, `before_hp` and `flag` are 9, 10 and 5 in some order, and `GCGLimitsInfo`'s two
    uint32s (4 and 13) are unplaced; each needs its reader.
- [11-27-2026] (15:14:05) `fix/world-combat-72-reaction-types`, client recovery for the reaction
  challenges, not reached. The 7.2 `ElementReactionType` past 37: the 7.0 and 7.1 dumps number 38
  to 48 identically (`PhlogistonSolidification` 38 to `StarSwirlWind` 48, `MoonCrystallizeWater`
  42, `StarSwirlIce` 47), but the 7.2 database has no local type for the enum and its string
  list cannot be built inside one small call, so neither the 7.2 numbering nor the client's
  grouping of the Moon and Star reactions was read; world-combat names none of them and the
  challenge sets stay official 3.4's. QST-240's Theater target code was not reached either.

- [11-27-2026] (20:58:30) `docs/proto-v72-field-audit-7`, PRO-148's seventh batch: the 40 most-sent
  server-sent messages of a 7.2 client session's server log that no earlier pass had checked by
  reader (ties at five sends taken in reverse name order), plus the nested types they carry, all
  from static analysis of the 7.2 client. Each class was found by its cmd id; its parser (or, for
  a jump table parser, the table's targets) gives every tag's wire type and the instance offset
  it fills, and the class's field table gives that offset's type. A group of same-typed fields is
  settled by a reader or by the field's obfuscated instance name against a field another class
  maps under the same name, as in the sixth batch.
  - Fixed, golden tests seen failing first: `Quest` `finish_progress_list` 11 -> 10 and
    `fail_progress_list` 12 -> 11, `lacked_npc_list` unmapped; `QuestProgressUpdateNotify`
    (4955) `finish_progress_list` 10 -> 6 and `fail_progress_list` mapped at 10. The quest
    proxy's `initFinishProgress(i)` returns entry i of the `Quest` list at instance 0x30, which
    the parser fills from 10. The 4955 handler (0x15349D240) looks the quest up by 14, stores the
    list at 6 in the proxy's `_finishProgressList` and the list at 10 in its `_failProgressList`,
    and raises a progress tip when the finish list's first entry changes, falling back to the
    quest's 0x30 list for the old value. 6 shares its obfuscated name with `Quest`'s 10 and the
    notify's 10 with `Quest`'s 11. The proxy takes its lacked NPC and scene lists from the message
    at `Quest` 13 (0x14CB3A7A0, 0x14CB3A6C0), so 7.2 has no flat lacked list; the uint32 list at
    12 is only tested for being non-empty (0x14CB3D7C0) and stays unmapped with 13 and the
    uint32 at 14. The dump's labels (finish 11, fail 12, lacked 10, and the notify's finish 10
    and lacked 6) are the swapped ones, and the 11-26-2026 (18:21:55) reading, which took
    `Quest`'s numbers as official 3.4's, is wrong. Before the fix every finish counter the
    server sent reached the 7.2 client as a fail counter, and fail counters not at all. Golden
    tests `v72_quest_carries_the_finish_progress_at_10_and_the_fail_progress_at_11` and
    `v72_quest_progress_update_notify_carries_the_finish_progress_at_6_and_the_fail_progress_at_10`.
    The generator now lets an override take its number from a dump field too, so the dump's
    `lacked_npc_list` at 10 drops out (test `an_override_vacates_the_dump_field_at_its_number`).
  - Checked by their readers (2, plus 1 nested type): `QuestProgressUpdateNotify` (above),
    `FinishedParentQuestUpdateNotify` and `ParentQuest` (the quest var apply at 0x1534B1520 keys
    the parent by 5 and stores 14 beside the var list at 6, so 14 is `quest_var_seq` and
    `parent_quest_state` 1 the last uint32; `is_finished` 10 and `is_random` 13 by name),
    `ForgeQueueData`'s `queue_id` 7 (the `ForgeDataNotify` apply, 0x153CC8450, keys the queue
    dictionary by it).
  - Checked by their parsers, every tag, wire type and field type as mapped (40):
    `QuestListUpdateNotify`, `FinishedParentQuestUpdateNotify`, `QuestDelNotify`,
    `ServerGlobalValueChangeNotify`, `QuestProgressUpdateNotify`, `TeamMoonPhaseChangeNotify`,
    `CompoundDataNotify`, `UgcNotify` (27319), `TowerBriefDataNotify`, `PlayerRechargeDataNotify`,
    `PlayerFishingDataNotify`, `PlayerDataNotify`, `OpenStateUpdateNotify`, `MetNpcIdListNotify`,
    `LevelTagDataNotify`, `ItemCdGroupTimeNotify`, `HostPlayerNotify`, `HomeMarkPointNotify`,
    `HomeComfortInfoNotify`, `HomeBasicInfoNotify`, `HomeAvatarTalkFinishInfoNotify`,
    `HomeAvatarRewardEventNotify`, `HomeAvatarAllFinishRewardNotify`,
    `HomeAllUnlockedBgmIdListNotify`, `GivingRecordNotify`, `GetPlayerSocialDetailRsp`,
    `GetPlayerBlacklistRsp`, `GadgetChainLevelUpdateNotify`, `GachaSimpleInfoNotify`,
    `GCGWeekChallengeInfoNotify`, `GCGTCTavernChallengeDataNotify`, `GCGLevelChallengeNotify`,
    `GCGDSDataNotify`, `GCGBasicDataNotify`, `ForgeDataNotify`, `FireworksReformDataNotify`,
    `FireworksLaunchDataNotify`, `FinishedTalkIdListNotify`, `FinishedParentQuestNotify`,
    `EntityTagChangeNotify`, and their nested types.
  - Same-typed groups settled by name and elimination: `Quest` (1, 2, 4, 6, 7 and 9 by name,
    `start_game_time` 8 the last uint32), `ChildQuest`, `ParentQuestRandomInfo`,
    `ServerGlobalValueChangeNotify`, `ProductPriceTier`, `HostPlayerNotify`, `HomeMarkPointNPCData`,
    `HomeMarkPointFurnitureData`, `HomeModuleComfortInfo`, `HomeAvatarRewardEventInfo`,
    `GivingRecord`, `GCGWeekChallengeInfo` (a jump table parser), `GCGBasicDataNotify`,
    `GCGDSCardData`'s four uint32s, and `TowerBriefDataNotify` (4, 7, 13 and 14 by name, 5 and 12
    by the 11-19 setter reading).
  - Not settled, no reader reached (the numbers and types match; which same-typed field is which
    rests on the dump's labels): `InferenceWordInfo`'s bools 4, 7 and 14 (the three inference
    replies' handlers only toast their retcodes), `CompoundQueueData` 6, 9 and 10 (the notify's
    apply, 0x1507E4D80, keys the record by 1 and copies the three in that order), `ForgeQueueData`
    3, 11, 14 and 15, `HomeMarkPointSceneData`'s Vectors 9 and 13 (the handler stores the notify
    whole), `HomeLimitedShopInfo`'s `fixed32` 1, 3 and 5, `GCGDSCardData`'s lists 10 and 14,
    `GCGDSDeckData` 3 and 12, `TowerBriefDataNotify` 6 against the unmapped 10,
    `TeamMoonPhaseChangeNotify` 7 against the unmapped 11, and the `SocialDetail` and
    `FriendBrief` groups no other class names (`SocialDetail` 11, 15, 18 to 20, 27, 28, 32, 34,
    35 and 37 to 39; `FriendBrief` 12, 14, 16, 25, 26, 28 and 29).
  - Left unmapped, none filled by the server: `Quest` 12 to 14, `ParentQuest` 4, 7, 9 and 773,
    `TeamMoonPhaseChangeNotify` 9 and 11, `TowerBriefDataNotify` 10,
    `GetPlayerSocialDetailRsp` 12, `GCGWeekChallengeInfoNotify` 4 and 15, `HomeBasicInfo` 12,
    `HomeAvatarTalkFinishInfo` 9, `UgcNotify`'s bools 2, 6, 9, 12, 14 and 15, `SocialDetail` 29
    and 40 to 44, `FriendBrief` 30, 31 and 33.
  - Next pass, the rest of the log by count: `DailyTaskUnlockedCitiesNotify`, the coop, cook and
    combine data notifies, `CodexDataFullNotify`, `CityReputationDataNotify`, the catalogue
    watcher notify, `BlossomBriefInfoNotify`, `BattlePassAllDataNotify`,
    `AvatarPriorityListNotify`, `AvatarExpeditionDataNotify`, `AranaraCollectionDataNotify`,
    `ActivityScheduleInfoNotify`, `AchievementAllDataNotify` and the less-sent social, bargain,
    investigation and scene replies.
- [11-27-2026] (21:04:02) `fix/proto-v72-field-audit-batch-8`, PRO-148's batch 8, the long tail:
  the 40 server-sent messages the server can send that a 7.2 client session's server log never
  shows, taken in reverse name order from Z (three client-sent notifies and one the server never
  builds skipped), plus the nested types they carry, all from static analysis of the 7.2 client.
  Each class was found by its cmd id; its parser gives every tag's wire type and instance offset,
  and the field table that offset's type. A group of same-typed fields is settled by a reader or
  by the field's obfuscated instance name against a field another class maps under that name.
  - Fixed, golden test seen failing first: `TowerMonthlyBrief`, the brief each
    `TowerRecordHandbookRsp` (23737) detail carries at 15 and `TowerAllDataRsp` and
    `TowerBriefDataNotify` carry too, moves `best_floor_index` 8 -> 7, `total_star_count` 14 -> 8
    and `best_level_index` 7 -> 14. The record book page (0x147AAFC60) formats 7 and 14, in that
    order, into its floor and chamber title (the 6.7 client's same page names the template
    `UI_TOWER_LEVEL_TITLE`, "Floor {0} Chamber {1}"); each row (0x147AB21B0) prints 8 alone
    beside the schedule title; both look 11 up in the schedule config. The server's floor
    therefore showed as the chamber, its stars as the floor and its chamber as the star count
    (DUN-55). Golden test
    `v72_tower_monthly_brief_puts_the_floor_at_7_the_stars_at_8_and_the_chamber_at_14`.
  - Already client-pinned, the parser agrees (3): `WeaponPromoteRsp`,
    `TribalReputationExpNotify`, `TowerLevelEndNotify`.
  - Settled by name and elimination, no change (6, plus 6 nested types): `WeaponUpgradeRsp` (4
    and 5 carry the names of `ReliquaryUpgradeRsp`'s client-checked `old_level` 7 and `cur_level`
    15), `WidgetUpdateExtraCDRsp` (`material_id` 12 by name, `cd_group` 3 the other uint32),
    `WidgetCaptureAnimalRsp`, `VehicleInteractRsp` (`gadget_id` 7, `entity_id` 9 and
    `vehicle_type` 15 by name), `UnfreezeGroupLimitNotify`, `WearEquipRsp` (virtualized parser;
    the field table holds the int32 and two uint64s, both guids by name); `WorldRoutineInfo`,
    `WidgetSlotData`, `TreasureMapDetectorData`,
    `TowerFightRecordPair`, `ItemParam` and `VehicleMember` (virtualized; `uid` 1 and `pos` 3 by
    name, `pos` a uint32 in the field table).
  - Checked by their parsers, single fields or one field per type (31):
    `WorldRoutineTypeRefreshNotify`, `WorldRoutineTypeCloseNotify`, `WorldRoutineChangeNotify`,
    `WorldPlayerReviveRsp`, `WorldOwnerBlossomScheduleInfoNotify`,
    `WidgetWeatherWizardDataNotify`, `WidgetSlotChangeNotify`, `WidgetReportRsp`,
    `WidgetQuickHitTreeRsp`, `WidgetGadgetDestroyNotify`, `WidgetGadgetDataNotify`,
    `WidgetDoBagRsp`, `ViewCodexRsp`, `VehicleStaminaNotify`, `UseWidgetCreateGadgetRsp`,
    `UpdatePlayerShowNameCardListRsp`, `UpdatePlayerShowAvatarListRsp`, `UnlockTransPointRsp`,
    `UnlockNameCardNotify`, `UnlockCoopChapterRsp`, `UnlockAvatarTalentRsp`, `TryEnterHomeRsp`,
    `TreasureMapDetectorDataNotify`, `TowerTeamSelectRsp`, `TowerSurrenderRsp`,
    `TowerRecordHandbookRsp`, `TowerGetFloorStarRewardRsp`, `TowerFloorRecordChangeNotify`,
    `TowerCurLevelRecordChangeNotify`, `TowerBuffSelectRsp`, and the empty
    `TowerMiddleLevelChangeTeamNotify`.
  - Left unmapped, the server fills them: `TowerMonthlyCombatRecord`'s five single pairs at 1, 6,
    10, 11 and 12. The server sets the most kills, strongest hit, most damage taken and most
    skill and burst pairs, but v72 maps none, so only the most used list at 13 reaches the
    client. The record book page lists them in the order 0x28, 0x38, 0x40, 0x18, 0x30 against a
    label list another method builds, which this pass did not follow.
  - Left unmapped, none filled by the server: `ViewCodexRsp`'s uint32 lists at 3 and 12,
    `VehicleInteractRsp`'s Vectors at 2 and 5, `UpdatePlayerShowAvatarListRsp`'s bool at 11 (the
    dump's `is_show_constellation_num`) and the tag the parser compares at 336 with no instance
    field behind it, and `TowerMonthlyDetail`'s bools at 2 and 6 and uint32 at 4.
  - Next pass, from `TakeBattlePassRewardRsp` down: the `Take*` replies, `SubmitInferenceWordRsp`,
    `StoreItemDelNotify`, `StartFishingRsp`, `StartCoopPointRsp`,
    `SkyCrystalDetectorDataUpdateNotify` and on through the rest of the alphabet.
- [11-27-2026] (21:45:00) `fix/proto-v72-field-audit-batch-9`, PRO-148's batch 9: the 40 most-sent
  server-sent messages of a 7.2 client session's server log that no earlier pass had checked by
  reader, the fourteen the seventh batch left first, then the rest by count (the messages the log
  never shows are batch 8's), plus the nested types they carry, all from static analysis of the
  7.2 client. Same method as the sixth batch: each class by its cmd id, its parser for every
  tag's wire type and instance offset, its field table for that offset's type, and a reader, a
  client pin or the obfuscated instance name another class maps for each group of same-typed
  fields.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and no shared instance name pairs with a different v72
    field, so no override, proto line or golden test changes.
  - Checked by their readers (4, plus 2 nested types): `ServerBuffChangeNotify` and `ServerBuff`
    (the 714 handler, 0x14BDACB80, takes the guid list at 4 and switches on the enum at 1, 0
    adding and 1 removing; the add path, 0x151855A70, keys each buff by 1 and copies 4 and the
    bool 5, and 0x15185DCE0 looks 2 up in the server buff config and accepts 3 only as 1 or 2,
    so 2 is `server_buff_id` and 3 `server_buff_type`), `CodexDataFullNotify` (the 26852
    handler, 0x152CA98C0, stores 8 and 15 in the module slots the `SetCodexPushtipsReadRsp`
    handler fills with the reply's 3 and 1, which carry the names of the request's client-pinned
    type 14 and codex id 5, so 8 is the type and 15 the codex id), `AvatarEquipAffixStartNotify`
    and `AvatarEquipAffixInfo` (0x1507FCD00 looks the avatar up by 11 and hands the affix's 1
    alone to the entity's affix component, 2 only beside it), `CoopDataNotify` (0x14EA52440 adds
    each id of 6 to the viewed set, takes the current point from 8 only while the bool at 4 is
    set, and hands the list at 10 to 0x1514CACA0, which keys each chapter by 6 and skips it while
    its state at 2 is 0).
  - Checked by their parsers, every tag, wire type and field type as mapped (36):
    `DailyTaskUnlockedCitiesNotify`, `CookDataNotify`, `CombineDataNotify`,
    `CityReputationDataNotify`, `CataLogFinishedGlobalWatcherAllDataNotify`,
    `BlossomBriefInfoNotify`, `BattlePassAllDataNotify`, `AvatarPriorityListNotify` and
    `GetBeyondPlayerSocialInfoRsp` (both already client-pinned), `AvatarExpeditionDataNotify`,
    `AranaraCollectionDataNotify`, `ActivityScheduleInfoNotify`, `AchievementAllDataNotify`,
    `TriggerCreateGadgetToEquipPartNotify`, `MonsterSummonTagNotify`, `EvtBulletHitNotify`,
    `AbilityInvocationFailNotify`, `GroupUnloadNotify`, `ScenePlayerBackgroundAvatarRefreshNotify`,
    `AbilityChangeNotify`, `WidgetUseAttachAbilityGroupChangeNotify`, `StoreItemChangeNotify`,
    `GuestPostEnterSceneNotify`, `WorktopOptionNotify`, `SceneAvatarStaminaStepRsp`,
    `DelTeamEntityNotify`, `ChangeAvatarRsp` (virtualized parser; the field table holds one field
    per type, `skill_id` 8 by name), `GetInvestigationMonsterRsp`,
    `GetAllActivatedBargainDataRsp`, `GetChatEmojiCollectionRsp`, `AvatarDieAnimationEndRsp`,
    `TakeMaterialDeleteReturnRsp`, `PlayerChatNotify`, `GetPlayerAskFriendListRsp`,
    `AvatarExpeditionAllDataRsp`, `ActivityCondStateChangeNotify`, and their nested types.
  - Same-typed groups settled by pins, name and elimination: `CoopPoint` (`id` 13 by name),
    `CookRecipeData` (`proficiency` 2 by `GCGDSCardData`'s name, `recipe_id` 3),
    `CityReputationSimpleInfo` (`level` 13 by name), `BattlePassAllDataNotify` (13 pinned, 5 the
    other bool), `BattlePassMission` (4 and 8 pinned, 3 and 10 by name, 9 the last),
    `BattlePassSchedule` (7 and 14 pinned, 5, 9, 10 and 15 by name, `point` 3 the last;
    `is_viewed` 12 by name, 11 the other bool), `BattlePassRewardTag` (6 and 9 by name),
    `BattlePassCycle` (2 and 8 by name, `cycle_idx` 15 the last),
    `BattlePassRewardPlanOption` (`battle_pass_plan` 11 by name, `option_value` 7),
    `AvatarExpeditionInfo` (2 and 3 by the names of `AvatarExpeditionBasicInfo`'s
    reader-checked 5 and 12, `start_time` 4 by name),
    `ActivityScheduleInfo` (5 pinned, 4, 10 and 11 by name), `Achievement` (6, 8 and 9 by name,
    `finish_timestamp` 4 the last), `TriggerCreateGadgetToEquipPartNotify` (6 by the name of
    `GadgetStateNotify`'s client-checked 2, 9 by name, `gadget_id` 3 the last),
    `EvtBulletHitNotify` (1 and 15 pinned, 12 by name, `forward_peer` 9 the last; `hit_point`
    14 by `HitCollision`'s name, `hit_normal` 5 the other Vector), `ActivityCondStateChangeNotify`
    (6 and 11 pinned, 4 the last list; `schedule_id` 8 by name, `activity_id` 1),
    `GuestPostEnterSceneNotify`, `InvestigationMonster` (`id` 15 by name),
    `InvestigationMonsterInfo` (5, 7 and 9 by name), `InvestigationMonsterBasicInfo` (all three
    by name), `AbilityEmbryo` (virtualized parser; the field table's 2 carries
    `ShortAbilityHashPair`'s `ability_name_hash` name, 3 the other fixed32) and `Uint32Pair`.
  - Not settled, no reader reached (the numbers and types match; which is which rests on the
    dump's labels): `CoopChapter`'s `finished_end_count` 8 against `total_end_count` 15 (the
    chapter store, 0x1514C5FF0, keeps each chapter whole, and no other class shares their
    names).
  - Left unmapped, the server fills them: `CoopChapter.lock_reason_list` (base 6), so the lock
    reasons the server sets never reach the 7.2 client; 7.2 has three unmapped uint32 lists at 1,
    11 and 14, which also hold base's `finish_dialog_list`, and no reader told them apart.
    `InvestigationMonsterInfo.is_area_locked` (base 10), against the unmapped bools at 3 and 4.
  - Left unmapped, none filled by the server: `BattlePassAllDataNotify` 10, `BattlePassSchedule`
    8, `BattlePassRewardTag` 3, `AvatarExpeditionInfo` 7, `GetBeyondPlayerSocialInfoRsp`'s list
    at 8, `ChatEmojiCollectionData` 2, `BargainSnapshot` 7 and 9, `InvestigationMonsterInfo` 2, 8,
    11, 13 and 14, `BlossomBriefInfo` 9 and `FriendBrief` 30, 31 and 33 (as before).
  - Not re-read, shared types earlier passes left partly checked: `SceneEntityInfo` (the
    background avatar refresh's list), `AbilityInvokeEntry` (the invocation failure's entry),
    `ChatInfo` (`sequence` still 15 or 4) and `FriendBrief`'s groups the seventh batch left.
  - Next pass, the rest of the log by count: `ToTheMoonLeaveSceneRsp`,
    `EvtLocalGadgetOwnerLeaveSceneNotify`, `SetUpAvatarTeamRsp`, `ClientReconnectNotify`,
    `ChangeMpTeamAvatarRsp`, `AvatarTeamUpdateNotify`, `ServerUpdateGlobalValueNotify`,
    `SceneOwnerGadgetChainLevelNotify`, `ProudSkillExtraLevelNotify`, the enter-mp apply and
    result replies and notifies, `PlayerPreEnterMpNotify`, `JoinPlayerSceneRsp`,
    `GetRecentMpPlayerListRsp`, `EvtBulletDeactiveNotify`, `AvatarAddNotify`,
    `ActivitySaleChangeNotify`, and the single-send dungeon, challenge, combat end, quit, tutorial
    and disconnect messages.

- [11-27-2026] (21:57:02) `fix/proto-v72-field-audit-batch-10`, PRO-148's batch 10, the long
  tail: the next 40 server-sent messages the server can send that a 7.2 client session's server
  log never shows, in reverse name order from `TakeBattlePassRewardRsp`, where batch 8 stopped, to
  `ServerBuffChangeNotify`, plus the nested types they carry, all from static analysis of the 7.2
  client by batch 8's method (parser tags, wire types and instance offsets, the field table's
  types, and readers or shared obfuscated names for same-typed groups).
  - Fixed, golden test seen failing first: `TowerMonthlyCombatRecord`, the summary each
    `TowerRecordHandbookRsp` (23737) detail carries at 9, maps its five single pairs: most kills
    (`most_kill_avatar_pair`) 11, strongest hit (`highest_dps_avatar_pair`) 10, most damage taken
    (`most_take_damage_avatar_pair`) 6, most skills (`most_cast_normal_skill_avatar_pair`) 12
    and most bursts (`most_cast_energy_skill_avatar_pair`) 1. The parser (0x14C150520) reads 11
    into 0x28, 10 into 0x38, 6 into 0x40, 12 into 0x18 and 1 into 0x30. The record book page
    (0x147AAFC60) queues the pairs in that offset order and shows the n-th against the n-th label
    of a list its dialog setup (0x147AAF320) fills from five string literals, placed between the
    dialog's name and path and its two colour strings. The 6.7 client's literal table holds the
    same run, `TowerBookDialog`, its path, `UI_TOWER_BOOK_ACE`, `_ONEPUNCH`, `_DEFENSE`,
    `_SKILL`, `_BURST`, `FFFFFF0C` and `00000020`, so the labels are most defeats, strongest
    single strike, most damage taken, elemental skills and elemental bursts, base's five names in
    that order. Each pair's 5 is the avatar the page looks up in the avatar table and 15 the
    count it prints. Before this only the most used list at 13 reached a 7.2 client though the
    server fills all five (DUN-55). Golden test
    `v72_tower_combat_record_puts_kills_at_11_strike_10_taken_6_skills_12_bursts_1`.
  - Already client-pinned, the parser agrees (1): `ShowTemplateReminderNotify`.
  - Settled by name and elimination, no change (5, plus 7 nested types):
    `SubmitInferenceWordRsp` (`page_id` 11 and `word_id` 14 carry the names of
    `InterpretInferenceWordRsp`'s and `InferenceWordInfo`'s, `conclusion_id` 2 the other
    uint32), `SetOpenStateRsp` (`key` 6 as `Uint32Pair.key`, `value` 11 as `QuestVarOp.value`),
    `ServerUpdateGlobalValueNotify` (`key_hash` 2 as `ServerGlobalValueChangeNotify`'s 11,
    `entity_id` 10 by name, `value` 15 as `SetOpenStateRsp`'s, `delta` 11 the other float),
    `ShowCommonTipsNotify` (`title` 7 and `content` 13 as `MailTextContent`'s),
    `SetCodexPushtipsReadRsp` (parser virtualized; the field table holds two uint32s whose names
    the request's client-pinned `type_id` 14 and `codex_id` 5 carry, giving 3 and 1);
    `BattlePassRewardTag` (`level` 6 and `reward_id` 9 by name), `MainCoop` (`self_confidence`
    4 as `CoopPoint`'s 10, `id` 9 by name), `SkyCrystalDetectorData` (`config_id` 1 and
    `group_id` 5 by name), `ProfilePicture` (`avatar_id` 1 and `costume_id` 2 by name,
    `picture_id` 3 by the head image request's pinned name, `frame_id` 4 the other), and the
    shared `Birthday`, `ServerBuff` and `EntityClientData` (virtualized parser), whose every field
    the version dump names at the tag and type the client has.
  - Checked by their parsers, single fields or one field per type (34):
    `TakeBattlePassRewardRsp` and `BattlePassRewardTakeOption`, `TakeBattlePassMissionPointRsp`,
    `TakeBackGivingItemRsp`, `TakeAchievementRewardRsp`, `TakeAchievementGoalRewardRsp`,
    `StoreItemDelNotify`, `StartFishingRsp`, `StartCoopPointRsp`,
    `SkyCrystalDetectorDataUpdateNotify`, `ShowMessageNotify` and `MsgParam` (the oneof's 4, 9
    and 14 share one instance slot), `ShowClientTutorialNotify`, `ShowClientGuideNotify`,
    `SetWidgetSlotRsp` (the tag list at 4 is read packed and unpacked), `SetWidgetQuickSlotListRsp`,
    `SetUpLunchBoxWidgetRsp` and `LunchBoxData`, `SetPlayerSignatureRsp`, `SetPlayerPropRsp`,
    `SetPlayerNameRsp`, `SetPlayerHeadImageRsp`, `SetPlayerBornDataRsp`, `SetPlayerBirthdayRsp`,
    `SetNameCardRsp`, `SetIsAutoUnlockSpecificEquipRsp`, `SetFriendRemarkNameRsp`,
    `SetFriendEnterHomeOptionRsp`, `SetEquipLockStateRsp`, `SetEquipLockStateBatchRsp`,
    `SetEntityClientDataNotify`, `SetCoopChapterViewedRsp`, `SetChatEmojiCollectionRsp`,
    `SetBattlePassViewedRsp`, `ServerDisconnectClientNotify`, `ServerCombatEndNotify` and
    `ServerBuffChangeNotify`. The nested enums `MainCoop.Status`,
    `ServerUpdateGlobalValueNotify.UpdateType` and `ServerBuffChangeNotify.ServerBuffChangeType`
    keep their values in 7.2.
  - Left unmapped: `MainCoop`'s two `map<uint32, int32>` at 2 and 7, which the server fills as
    the normal and temp var maps; which is which is QST-239's open pair. None filled by the
    server: `BattlePassRewardTakeOption`'s uint32 at 14 and `BattlePassRewardTag`'s at 3.
  - Next pass, from `ServerAnnounceNotify` down: `SelectWorktopOptionRsp`, the seal battle and
    scene notifies, `SaveUgcRsp`, the coop saves, `ReliquaryUpgradeRsp`, `RegionSearchNotify` and
    on through the rest of the alphabet.
- [11-27-2026] (22:21:02) `fix/proto-v72-field-recovery-batch-445`, seven section 4 field
  recoveries from static analysis of the 7.2 client. A class's readers were found through the
  methods that take it as a parameter; its parser ties each tag to an instance offset.
  - Mapped: `CoopChapter.lock_reason_list` 11 (QST-129). The parser (0x147F9A3B0) reads tags 88
    and 90 into the list at 0x40; the co-op page's lock text (0x14D66AD30) takes each entry minus
    one as an index into the chapter row's unlock cond tips, so the 1-based reasons the server
    sends now reach it. The other two unmapped uint32 lists, 1 (0x18) and 14 (0x28), are not read
    there.
  - Fixed: `CoopChapter.finished_end_count` 8 -> 15 and `total_end_count` 15 -> 8. The page row
    (0x14D669070) shows its all endings text when 0x50 (tag 120, field 15) equals 0x54 (tag 64,
    field 8), and otherwise formats 0x50 as `{0}` and 0x54 as `{1}` of an endings template
    (`UI_COOP_CHAPTER_ENDING_DESC2` "{0}/{1}" or `UI_COOP_TASK_ENDING_NUM` "Endings: {0}/{1}"),
    so 15 is the reached count. Golden test
    `v72_coop_chapter_carries_the_lock_reasons_at_11_the_finished_ends_at_15_and_the_total_at_8`.
  - Mapped: `SceneGalleryLuminanceStoneChallengeInfo` `kill_monster_count` 4,
    `kill_special_monster_count` 3 and `clean_mud_count` 8 (WLD-341). The gallery module's copy
    (0x151F4F760) puts 4, 3 and 8 in its challenge data's 0x10, 0x14 and 0x18 and the mapped
    score 14 in 0x1C; the 2.8 client's same class names those slots `killMonsterCount`,
    `killSpecialMonsterCount`, `cleanMudCount` and `finalScore`, and the HUD (0x149D1A210) shows
    the first three as its rows under the score. Golden test
    `v72_luminance_stone_info_carries_the_mud_at_8_the_kills_at_4_and_the_special_kills_at_3`.
  - Settled, nothing to build: `LuminanceStoneChallengeGallerySettleInfo` has a 7.2 type after
    all (the dump's six-field class whose counts carry the info's obfuscated names, inside the
    settle info and a notify shaped as `LuminanceStoneChallengeSettleNotify`), but that notify has
    no command id getter and its handler (0x151F45A10) has no caller, so no settle reaches the
    7.2 client.
  - Settled, nothing to build: `SceneEntityAiInfo.monster_route` 9 (WLD-321) was confirmed in
    batch 4; the dump names every field of the route type it carries (`route_points` 1,
    `speed_level` 2, `route_type` 3, `arrive_range` 4) and of `RoutePoint` (`position` 1,
    `arrive_range` 2, `has_reach_event` 3, the two oneofs), all at base's numbers, so the route
    reaches the client as sent.
  - Narrowed, not decided: `InvestigationMonsterInfo.is_area_locked` against 3 and 4. The tracked
    monster refresh (0x1513881C0) and the Enemies page fill (0x14B931880) copy the bools at 0x49
    (4) and 0x4A (3) into their records beside `is_alive`; no reader of those record bytes was
    located. Starlight-Protocol's 7.0 schema names the 7.0 class's two new bools
    `is_respawning` and `is_area_locked`, which is not a reader.
  - Narrowed, not decided: `GetCityReputationMapInfoRsp` (PRO-97). 7.2 replaced the two city
    lists: 1 is a list of a new message keyed by a reputation reward type enum (`LEVEL` 1,
    `QUEST` 2, `EXPLORE` 3, `HUNTING` 4) holding two uint32 lists (4, 5). The map model's fill
    (0x14AF97800) keys a dictionary by the type and keeps 4 and 5 as two sets; its red dot checks
    (0x14AF97000, 0x14AF97120) test a city in the set the boolean argument picks, and the area
    check (0x14AF97490) asks the false set for the city and the true set for each of its child
    ids. The bools 2, 10 and 3 go to the model's 0x18, 0x19 and 0x1A, whose getters have no code
    caller. Mapping needs new base types and the server's fill, a design this pass did not make.
  - Not settled, no reader: `ChapterStateNotify` 8 and 11 (PRO-164). The handler's deferred
    path only clones the notify for a later replay; both bools go to debug toasts and neither
    uint32 is read. `ExpeditionActivityDetailInfo` 2 and 6 (PRO-182): the activity's detail getter
    (0x14ED53F10) has no code caller and no logic class takes the expedition page views.
- [11-27-2026] (22:35:35) `fix/proto-v72-field-audit-batch-11`, PRO-148's batch 11, the long
  tail: the next 40 server-sent messages the server can send that a 7.2 client session's server
  log never shows, in reverse name order from `ServerAnnounceNotify`, where batch 10 stopped, to
  `PlayerQuitFromHomeNotify`, plus the nested types they carry, all from static analysis of the
  7.2 client by batch 8's method. Skipped as read by earlier passes: `SealBattleProgressNotify`,
  `SceneAvatarStaminaStepRsp`, `SalesmanTakeRewardRsp`, `QuestUpdateQuestVarRsp`,
  `QuestDestroyNpcRsp` and `PlayerStartMatchRsp`; skipped as client-sent: `RefreshEntityAuthNotify`
  and `ReadMailNotify`. A oneof is settled by its class's case enum, whose member names the 7.2
  client keeps unobfuscated.
  - Fixed, golden test seen failing first: `SceneGalleryHideAndSeekInfo`, the gallery info's
    oneof member 6 (case `HideAndSeekInfo`), maps `visible_uid_list` 1 and `caught_uid_list` 2.
    v72 mapped neither, so a 7.2 client got the info empty though the server fills both lists
    (051's hide and seek gallery). The parser (0x1491DFCF0) reads 1 into the uid list at 0x18
    and 2 into the one at 0x20. The gallery info apply (0x151F47950) shows the hunter every other
    player whose uid the 0x18 list holds and hides the rest; it copies the 0x20 list into the play
    state and raises UI event 1190 when that list is non-empty, and never tests visibility
    against it. Golden test
    `v72_hide_and_seek_gallery_info_puts_the_visible_uids_at_1_and_the_caught_at_2`.
  - Checked by their readers (1, plus 3 oneofs): `AnnounceData`, which `ServerAnnounceNotify`
    carries at 2. The top tips bar's countdown (0x14955F770) formats 7 with 15 minus now every 11
    minutes from 4; its centre notice (0x14955F560) shows 9 every 6 minutes from 4, or on each
    minute of the last five when the bool 1 is set. So `count_down_text` 7,
    `count_down_frequency` 11, `center_system_text` 9 and `center_system_frequency` 6, and
    `dungeon_confirm_text` 8 by elimination. The case enums settle `SceneGalleryInfo`'s 61
    member oneof at the numbers mapped for every member the server fills (bullet 2, broken
    floor 3, flower 4, balloon 5, hide and seek 6, fall 10, char amusement 197, effigy challenge
    1127, luminance stone 1469, coin collect 1556, handball 1626), `CreateEntityInfo`'s
    (`MonsterId` 1, `NpcId` 2, `GadgetId` 3, `ItemId` 4) and `QuickUseWidgetRsp`'s (detector
    data 11, client collector 1, sky crystal result 2168, client detector result 9577).
  - Already client-pinned, the parser agrees (4, plus 2 nested types): `SealBattleBeginNotify`
    (`seal_entity_id` 8 by name), `SaveCoopDialogRsp`, `ReliquaryUpgradeRsp` (`power_up_rate` 14
    the last uint32), `ProudSkillExtraLevelNotify` (`extra_level` 9 the last uint32);
    `ClientCollectorData` (`max_points` 2 the other uint32), `ClientDetectorResult`.
  - Settled by name and elimination, no change (14, plus 8 nested types):
    `SelectWorktopOptionRsp` (`gadget_entity_id` 2 by name, `option_id` 15),
    `SceneTransToPointRsp`, `SceneKickPlayerNotify` (`target_uid` 3 by name, `kicker_uid` 14),
    `SaveUgcRsp` (pinned from the dump; the enum at 12 holds the music game at 1),
    `RegionSearchNotify`, `ReceivedTrialAvatarActivityRewardRsp`, `QuestUpdateQuestVarNotify`,
    `QuestTransmitRsp`, `QuestDestroyEntityRsp`, `QuestCreateEntityRsp`, `ProudSkillChangeNotify`,
    `PullPrivateChatRsp`, `PrivateChatRsp` (virtualized parser; the field table holds one uint32
    and one int32), `PlayerReportRsp` (virtualized parser; `cd_time` 5 and `target_uid` 9 by
    name); `SceneGalleryInfo` (all six uint32s by name), `SceneGalleryProgressInfo` (`progress`
    12 by name, `ui_form` 14), `SceneGalleryCharAmusementInfo` (`is_last_level` 3 the last
    bool), `SceneGalleryFlowerInfo`, `BalloonPlayerInfo` (`combo_disable_time` 4 the last
    uint32), `FallPlayerInfo`, `RegionSearch`, `CreateEntityInfo` (`client_unique_id` 12 the
    last uint32).
  - Checked by their parsers, single fields or one field per type (21): `SealBattleEndNotify`,
    `SceneWeatherForcastRsp`, `ScenePlayerSoundNotify`, `SceneKickPlayerRsp`,
    `SceneGalleryInfoNotify`, `SceneForceLockNotify`, `SceneAreaUnlockNotify`,
    `SaveMainCoopRsp`, `RemoveRandTaskInfoNotify`, `RemoveBlacklistRsp`, `ReformFireworksRsp`,
    `RedeemLegendaryKeyRsp`, `RechargeRsp`, `ReadPrivateChatRsp`, `QuickUseWidgetRsp`,
    `QuestRenameAvatarRsp` and `RenameCooldownInfo` (`cd_time` 2 a `fixed32`),
    `PushTipsReadFinishRsp`, `PrivateChatNotify`, `PlayerSignatureNotify`, `PlayerSetLanguageRsp`,
    `PlayerQuitFromHomeNotify`; the gallery's bullet, broken floor, balloon, fall and handball
    infos, `PlaceInfo` and `RegionSearchInfo`. The nested enums
    `ScenePlayerSoundNotify.PlaySoundType`, `RemoveRandTaskInfoNotify.FinishReason` and
    `PlayerQuitFromHomeNotify.QuitReason`, and `SealBattleType`, `RegionSearchState` and
    `UgcType`, keep their values in 7.2; `GalleryStageType` gains `GALLERY_INIT` 3, which the
    server never sends.
  - Left unmapped, the server fills them, no reader settles which is which:
    `SceneGalleryCoinCollectInfo`'s two uint32s at 1 and 2 (the apply, 0x151F3E380, stores 2
    then 1 in a struct whose getter no code calls directly), so the 7.2 coin collect gallery gets
    no coin counts, and `SceneGalleryEffigyChallengeV2Info`'s 3 and 4 (as 051's 11-23 entries
    left them). `SceneGalleryLuminanceStoneChallengeInfo`'s 3, 4 and 8, unmapped when this pass
    read them, were mapped meanwhile in the protocol repository by their HUD reader.
  - Not re-read, shared types earlier passes left partly checked: `ChatInfo` (the private chat
    reply and notify carry it) and `OneoffGatherPointDetectorData` (the quick use reply's
    detector data).
  - Next pass, from `PlayerQuitDungeonRsp` down: the player prop change reason and nickname
    notifies, the match notifies and replies, the game time by Lua and death zone notifies, the
    dungeon entry, cook, compound and chat replies, the home apply result reply and notify, and on
    through the rest of the alphabet.
- [11-27-2026] (22:32:05) `fix/player-core-refine-auto-add-refill`, L12-6 (ACC-288), from static
  analysis of the 7.2 client; corrects the 11-26 (00:18:12) entry:
  - The refine page's listener (0x14AEAE6E0) is not a 1719 listener. The page's event switch
    (0x14AD72CB0) calls it on client event 2381, and the only raiser found is the 8244 handler
    (0x153CC0550): it shows a nonzero `retcode` (the `int32` at 0x18) and raises 2381 with
    `retcode == 0` and the `bool` at 0x1C, the pair the listener reads before it adds the
    pending materials (list 0x398) to the selection (0x300) and refreshes. The 26917 handler
    (0x153CC0390) raises 1719, which only the two toast listeners take, so a 26917 reply never
    refills the slots.
  - The item module's reply switch (0x153CB4130) routes 26917 and 8244 to those two handlers. The
    refine page sends 26018 (0x153CCD980, whose only caller is the prompt callback) and waits on
    8244's event, so 26018's reply is 8244, not 26917. The request 26917 answers is not
    recovered.
  - `SetEquipLockStateBatchRsp` moves to 8244: the class's cmd id getter (0x14A2DB6C0) returns
    8244 and its parser (0x14A2DB420) reads tag 72 (9) into the `retcode` at 0x18 and tag 48 (6)
    into the `bool` at 0x1C. 26917 is left unmapped. Override entries and golden test changed,
    the test seen failing first; the server handler is unchanged (L12-6 fixed for rerun).
  - Events 336 and 337 on the page carry `SetEquipLockStateRsp` (28792) and a second lock reply
    with a guid, a `bool` and a `retcode`; on the refine tab a `retcode` 0 lock of a selected guid
    takes it out of the selection. An unlock never does, so they play no part in L12-6.
- [11-27-2026] (22:46:20) `fix/proto-v72-field-recovery-batch-451`, five section 4 field items from
  static analysis of the 7.2 client (and, for WLD-356, the 6.7 and 7.0 client binaries):
  - Mapped (QST-239): `SaveMainCoopReq.temp_var_map` 4 and `normal_var_map` 5, `MainCoop`
    `temp_var_map` 2 and `normal_var_map` 7. The writer (0x14A962820) puts 4 and 5 from the
    request's 0x20 and 0x18 maps, which the sender (0x14EA53970) fills from the client coop data's
    0x28 and 0x20 dictionaries. The coop data's init (0x14D22AE40) seeds 0x28 from the hangout
    config's temp value map, whose entries carry the `isCoopVar` bool the reload (0x14D22A400)
    tests before copying `MainCoop`'s 0x28 map back, the map official 3.4 seeds `temp_var_map`
    from; `MainCoop`'s 2 and 7 carry the request's 4 and 5 obfuscated names. Golden tests
    `v72_save_main_coop_req_puts_the_temp_vars_at_4_and_the_normal_vars_at_5` and
    `v72_main_coop_puts_the_temp_vars_at_2_and_the_normal_vars_at_7`, seen failing first.
  - Settled, nothing to map (WLD-356): the 6.7 and 7.0 clients hard-code the scene entity as
    0x0270_0001 (about 310 immediates each, written beside the invoke's op type as 7.2 writes
    0x9810_0001), which is the 7.2 id at shift 21, so the gate's conversion already gives those
    clients their own id. No 6.5 or 6.6 binary was on hand; both share the 21-bit layout.
    Test `the_7_2_scene_entity_id_is_the_one_the_6_7_and_7_0_clients_hard_code` (open-shen-protobuf).
  - Narrowed, not mapped (GCG-104): the cmd id getters of 23608, 8159, 24510 and 6993 are
    0x1480D8FF0, 0x14E4D6CB0, 0x152353CB0 and 0x14E86A170, but their method table slots are
    scattered, so the classes' order gives no select or confirm pairing. The 6993 handler
    (0x1505D28E0) copies the reply's list into the pick state only when its size matches the
    round's `cur_pick_num` and the state's list, then raises event 1459 for whose turn it is;
    24510 and the detail and give up replies (25599, 21488) only toast. The select and confirm
    senders were not among the pick module functions from 0x1505D9950 to 0x1505DBD30. Round
    count, pick numbers and candidates were not reached.
  - Not reached (PRO-143): `GCGMsgSkillResult`'s readers. The no damage result's history reader
    (0x1499E49D0) reads only its target and element; the case 1 reader was not among the card
    lookup's (0x150467030) callers checked (0x14A116410, 0x14BBFC8C0). `GCGLimitsInfo`'s 4 shares
    its obfuscated name with an enum field of two unnamed 7.2 commands, which places nothing.
  - Narrowed (ACC-156): `AvatarEquipChangeNotify` 5724's handler (0x15167F030, 0x1516805B0)
    rebuilds the avatar's weapon data from `SceneWeaponInfo` (0x151852F00), copying the skin at
    0x50 (field 11) into the weapon data's 0xA0, then raises event 359; that event's three
    listeners (0x14FCC3040, 0x1497D06B0, 0x14AD73430) are UI pages. The field model refresh was
    not reached.
- [11-27-2026] (23:03:03) `feat/feature-reputation-72-map-entries`, PRO-97 built from the 7.2
  client by static analysis, on the 22:21:02 reading. Base gains `CityReputationRewardType` and
  `CityReputationRewardInfo` (`type`, `reward_city_list`, the Open Shen `reward_tribe_list`) and
  `GetCityReputationMapInfoRsp.reward_info_list` (6, replacing the `unknown_2` placeholder); v72
  maps the list at 1 and the entry's type at 6, cities at 5 and tribes at 4. Golden test seen
  failing first.
  - The entry's parser (0x151912480) reads 5 into the list the map fill keeps first and 4 into
    the second. The red dot checks ask the first with false and the second with true; the area
    check asks false with the city when it has no tribal reputation rows, else true with each
    tribe id of them. So the two sets are cities and Natlan tribes, not "has reward" and "is
    new": each entry lists who has a reward of its type waiting.
  - Still unread: the bools 2, 10 and 3 (the model's 0x18 to 0x1A) keep no located reader, so
    3.4's `is_new_request` and `is_new_hunting` stay unmapped. The type enum's `TOTAL` (5) has no
    3.4 counterpart and is never sent.
- [11-27-2026] (23:03:30) `fix/proto-v72-field-audit-batch-12`, PRO-148's batch 12, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log never
  shows, in reverse name order from `PlayerQuitDungeonRsp`, where batch 11 stopped, to
  `MultistagePlayInfoNotify`, plus the nested types they carry, all from static analysis of the 7.2
  client by batch 8's method. Skipped as read by earlier passes: `PlayerMatchSuccNotify`,
  `PlayerMatchInfoNotify`, `PlayerEyePointStateNotify` and `NpcTalkRsp`. Some parsers dispatch
  through a jump table on the tag rotated right by 3 instead of comparing tags; their table gives
  each field number's store.
  - Fixed, golden test seen failing first: `OrderFinishNotify` (28788) maps `add_mcoin` 8. v72
    mapped it nowhere, so a 7.2 client never learned the crystals an order added though the server
    fills them (FEA-64). The parser reads 8 into the uint32 at 0x28; the handler (0x14899E9A0) adds
    that value, when non-zero, to the order's reward list as item 203, the Genesis Crystal (055's
    `Currency::Genesis`), ahead of the item list at 4, and stores 10 apart. Golden test `v72_order_finish_notify_puts_the_added_genesis_crystals_at_8`.
  - Checked by their readers (2): `PlayerCookRsp` (the result page, 0x14CCFA370, takes 1 as the
    cooking quality, 3 when the dish was auto-cooked, and selects the quality widget at that number
    minus one, so 1 is `qte_quality` and 14 `cook_count`; its setup, 0x14CCFD200, lists the 0x18
    list plainly and flags each entry of the 0x20 list, `item_list` 5 and `extra_item_list` 11),
    `OpenBlossomCircleCampGuideNotify` (no slot 12 parser; its writer, 0x148B18010, writes the
    static-codec list the field table puts at 4, then tag 0x70 from the uint32 at 0x20).
  - Already client-pinned, the parser agrees (2, plus 2 nested types): `PathfindingLeaveSceneRsp`,
    `PlayerApplyCreateBlueprintResultRsp`; `CompoundQueueData` and `InferenceWordInfo`, whose
    same-typed groups the seventh batch left unread and later entries pinned.
  - Settled by name and elimination, no change (12, plus 9 nested types):
    `PlayerPropChangeReasonNotify` (`cur_value` 15 as `AvatarPropChangeReasonNotify`'s 4,
    `old_value` 1), `PlayerGetForceQuitBanInfoRsp` (`match_id` 7 and `expire_time` 11 by name),
    `PlayerGeneralMatchConfirmNotify` and `PlayerGCGMatchConfirmNotify` (`uid` and `match_id` by
    name), `PlayerGameTimeByLuaNotify` (`uid` 7, `game_time` 11 as `PlayerGameTimeNotify`'s 9,
    `sim_speed` 9 the last), `PlayerEnterDungeonRsp` (`dungeon_id` 9, `point_id` 11 by name),
    `PlayerApplyEnterHomeResultRsp` (`apply_uid` 9, `param` 12 by name), `PlatformStopRouteNotify`
    and `PlatformChangeRouteNotify` (`entity_id` and `scene_time` by name), `PerformOperationNotify`
    (`pos` 6, `rot` 12, `entity_id` 9, `index` 10 by name), `NormalUidOpNotify` (all four by name),
    `MultistagePlayStageEndNotify` (`group_id` 9, `play_index` 13 by name); `PlayerOfferingData`
    (`offering_id` 7, `level` 11 and `is_first_interact` 5 by name, `is_new_max_level` 14 the other
    bool), `MultistagePlayInfo` (six uint32s by name, `stage_index` 4 the last),
    `HideAndSeekStageInfo` (`map_id` 10 by name, `hunter_uid` 11), `HideAndSeekPlayerBattleInfo`,
    `CharAmusementInfo` (`level_id` 3 and `stage_id` 5 by name, `preview_stage_index` 1 as
    `InBattleFleurFairInfo`'s 3, `total_cost_time` 2 the last), `CharAmusementAvatarInfo` (`uid` 1,
    `punish_time` 3), `HideAndSeekV4StageInfo` and `HideAndSeekV4PlayerBattleInfo` (as the 11-26 v4
    entry read them), `CookRecipeData`.
  - Shared types at base's numbering, every tag and type as the 7.2 parser reads it (8):
    `OnlinePlayerInfo`, `PlatformInfo`, `Route`, `RoutePoint`, `MathQuaternion`, `Vector`,
    `ProfilePicture` and `ItemParam`.
  - Checked by their parsers, single fields or one field per type (23, plus 1 nested type):
    `PlayerQuitDungeonRsp`, `PlayerOfferingRsp`, `PlayerNicknameNotify`, `PlayerMatchStopNotify`
    (jump table at 0x1504DC830: 2 the uint32 at 0x20, 3 `MatchReason` at 0x18, 5 `MatchType` at
    0x1C), `PlayerMatchAgreedResultNotify`, `PlayerGeneralMatchDismissNotify`,
    `PlayerGCGMatchDismissNotify`, `PlayerDeathZoneNotify`, `PlayerCookArgsRsp`,
    `PlayerConfirmMatchRsp`, `PlayerCompoundMaterialRsp`, `PlayerCompoundMaterialBoostRsp`,
    `PlayerChatRsp`, `PlayerChatCDNotify`, `PlayerCancelMatchRsp`,
    `PlayerApplyEnterHomeResultNotify`, `PlayerApplyEnterHomeNotify`, `PersonalSceneJumpRsp`,
    `PersonalLineNewUnlockNotify`, `ParentQuestInferenceDataNotify`, `OtherPlayerEnterHomeNotify`,
    `OfferingInteractRsp`, `MultistagePlayInfoNotify`; `InferencePageInfo`. `MultistagePlayInfo`'s
    31 member oneof sits at the dump's numbers, the server's hide and seek 1117, v4 1726 and char
    amusement 1841 among them (1841's compare, 0x398A, follows 1831's in the parser). The enums
    `MatchReason`, `MatchType`, `MpSettingType`, `MovingPlatformType`, `HideAndSeekStageType`,
    `CompoundBoostTakeStatusType`, the three nested `Reason`s and
    `PerformOperationNotify.OperateType` keep their values in 7.2; `PropChangeReason` gains 14 to
    17, which the server never sends.
  - Left unmapped, none filled by the server: `OrderFinishNotify` 5, 11 and 14 (the handler lists 5
    as item 244 and 14 as item 231 and hands 11 to a check that gates the popup; no reader shows
    base's `order_id`), `PlayerOfferingData`'s map at 2 and `OfferingPariDetailData`'s 2 and 13,
    `PlayerChatCDNotify` 11, `PlayerApplyEnterHomeNotify` 5, `ParentQuestInferenceDataNotify` 14,
    `OnlinePlayerInfo` 14 to 23, `PlatformInfo` 17, `MultistagePlayInfo`'s 20 members v72 leaves
    out, and the unfilled members' own fields (mechanicus, chess, Irodori chess, fleur fair, brick
    breaker).
  - Next pass, from `MultistagePlayEndNotify` down: the multiplayer play invites and replies, the
    monster alert notifies, the mist trial messages, `McoinExchangeHcoinRsp`,
    `MaterialDeleteReturnNotify`, the Lua option notify, `LaunchFireworksRsp`, the join fail
    notifies, `ItemRenameAvatarRsp`, `InvestigationMonsterUpdateNotify`, `InterruptGalleryRsp`,
    `InteractDailyDungeonInfoNotify`, `HuntingV2GiveUpRsp`, the home blueprint, fish farming,
    resource and plant replies, and on through the rest of the alphabet.
- [11-27-2026] (23:23:09) `fix/proto-v72-field-audit-batch-13`, PRO-148's batch 13, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log never
  shows, in reverse name order from `MultistagePlayEndNotify`, where batch 12 stopped, to
  `HomeSetBlueprintSlotOptionRsp`, plus the nested types they carry, all from static analysis of
  the 7.2 client by batch 8's method. Skipped as read by earlier passes: `MonsterSummonTagNotify`,
  `MailChangeNotify`, `ItemGivingRsp`, `HuntingRevealClueNotify` and `HuntingOngoingNotify`; skipped
  with no 7.2 id: `LanternRiteDoFireworksReformRsp` and `HomeUpdateFishFarmingInfoRsp`. The monster
  alert, investigation monster mark and daily dungeon interact notifies batch 12 queued are
  client-sent, and `MaterialDeleteReturnNotify` now shows in the log, so it is the most-sent pass's.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and no shared instance name pairs with a different v72 field,
    so no override, proto line or golden test changes.
  - Checked by their readers (1): `MistTrialSettleNotify` (the 1059 handler, 0x14ED41D00, keys the
    settle record it stores by the uint32 at 0x3C, which the parser fills from 13, so 13 is
    `dungeon_scene_id` and `first_pass_time` 3 the other uint32, also by `MistTrialLevelData`'s 3).
  - Already client-pinned, the parser agrees (2): `MistTrialSelectAvatarAndEnterDungeonRsp`,
    `MistTrialFloorLevelNotify`.
  - Settled by name and elimination, no change (8, plus 3 nested types):
    `MultistagePlayEndNotify` (`group_id` 7 and `play_index` 14 by name, 14 as
    `MultistagePlayStageEndNotify`'s 13), `MpPlayOwnerCheckRsp` (`wrong_uid` 6 as
    `ScenePlayOwnerCheckRsp`'s 13, `mp_play_id` 9 by name), `MpPlayGuestReplyNotify` (`mp_play_id`
    2 and `uid` 12 by name), `McoinExchangeHcoinRsp` (`hcoin` 14 as `ShopGoods`'s 2, `mcoin_cost` 1
    the other uint32), `LevelupCityRsp` (`scene_id` 7 and `area_id` 10 by name),
    `ItemRenameAvatarRsp` (`cd_time` 7 as `PlayerReportRsp`'s 5 and `RenameCooldownInfo`'s 2,
    `rename_id` 14 as `QuestRenameAvatarRsp`'s 2), `InterpretInferenceWordRsp` (`word_id` 3 and
    `page_id` 10 as `SubmitInferenceWordRsp`'s 14 and 11), `HuntingV2GiveUpRsp` (`city_id` 12 by
    name, `region_id` 11 the other uint32); `MistTrialBestAvatar` (`avatar_id` 3 and `costume_id` 11
    by name), `CityInfo` (`level` 7 and `city_id` 14 by name, `crystal_num` 12 the last),
    `HomePictureFrameInfo` (`guid` 12 by name, `picture_id` 11).
  - Shared types at base's numbering, every tag and type as the 7.2 parser reads it and the version
    dump names it (5): `MonsterRoute` (`route_type` 3 as `Route`'s 2, `arrive_range` 4 as
    `RoutePoint`'s 2, `speed_level` 2 the last uint32), `MapMarkPoint`, `MapAreaInfo`,
    `WeeklyBossResinDiscountInfo` and `RenameCooldownInfo` (`cd_time` read as a fixed32 at 2).
  - Checked by their parsers, single fields or one field per type (29):
    `MpPlayOwnerStartInviteRsp`, `MpPlayInviteResultNotify`, `MpPlayGuestReplyInviteRsp`,
    `MonsterPointArrayRouteUpdateNotify`, `MonsterForceAlertNotify`, `MistTrialDunegonFailNotify`,
    `MarkNewNotify`, `MarkMapRsp`, `MapAreaChangeNotify`, `MainCoopUpdateNotify` (`MainCoop` as
    batch 10 and the 22:46:20 recovery read it), `MainCoopFailNotify`, `LuaSetOptionNotify`,
    `LuaEnvironmentEffectNotify`, `LaunchFireworksRsp`, `JoinPlayerSceneRsp`,
    `JoinPlayerFailNotify`, `JoinHomeWorldFailNotify`, `InvestigationMonsterUpdateNotify`,
    `InterruptGalleryRsp`, `HuntingSuccessNotify`, `HuntingStartNotify`,
    `HuntingRevealFinalNotify`, `HuntingGiveUpRsp`, `HuntingFailNotify`,
    `HomeUpdateScenePointFishFarmingInfoRsp`, `HomeUpdatePictureFrameInfoRsp`,
    `HomeUpdateArrangementInfoRsp`, `HomeTransferRsp`, `HomeSetBlueprintSlotOptionRsp` (jump table
    at 0x147BA36EC: 3 the bool at 0x18, 7 the int32 at 0x20, 8 the uint32 at 0x1C). The enums
    `LuaSetOptionNotify.LuaOptionType`, `AvatarType`, `MapMarkPointType`, `MapMarkFromType`,
    `InvestigationMonster.LockState` and `MainCoop.Status` keep their values in 7.2.
  - Left unmapped, none filled by the server: `MistTrialSettleNotify`'s two `map<uint32, uint32>`
    at 2 and 7 (base's exhibition record and result maps at 3 and 4), the bool at 4 of
    `InvestigationMonsterUpdateNotify`, `MapMarkPoint` 8 and `MonsterRoute` 5 to 11 (the dump's
    `route_id` 8 among them).
  - Seen in passing, not followed: `MapMarkPoint.pos`'s obfuscated name is the one v72 maps as
    `HomeBlockSubFieldData.rot` 1 and `WeekendDjinnInfo.rot` 5, so one of those two may hold a
    position where v72 reads a rotation.
  - Next pass, from `HomeSetBlueprintFriendOptionRsp` down: the home blueprint search and preview,
    scene jump and init, arrangement, resource, plant, picture frame, bgm, module and limited shop
    replies and notifies, `HomeKickPlayerRsp`, the online status and group record replies and on
    through the rest of the alphabet.
- [11-27-2026] (23:10:58) `fix/proto-v72-generator-drift`, PLT-310: a fresh run of the tool
  changed eleven `v72/proto` files that nobody's overrides touched, so every mapping branch had
  been keeping only its own hunks. Causes, each checked against the committed tree message by
  message:
  - Hand edits with no override behind them: `DungeonRestartResultNotify.is_add_accept` 4 and
    `GetBeyondPlayerInfoRsp.player_info_list` 12, whose `names.toml` entries name obfuscated
    fields while the dump spells them `is_add_accpet` and `beyond_player_info`, so a run dropped
    both; and `MistTrialSelectAvatarAndEnterDungeonReq.SelectAvatarIndex` (trial avatar 6,
    formal guid 1), which a run left unwritten. All three now come from `overrides.json` (the
    nested pair on the evidence its golden test already pins); none was wrong.
  - A hand deletion: `BartenderGetFormulaRsp` on 3364 (11-27, third pass), which the dump names
    and so a run paired again. The new `unpaired` override keeps a base message off the dump
    message of its name, and off any AstaPS opcode.
  - Hand placement: fields appended at the end of a message, messages appended at the end of a
    file, and two hand-written `oneof` blocks (`GCGPhaseDetail`, the mist trial slot). The tool
    writes base order and flat fields, as in every other message with a base oneof; the wire is
    the same.
  - Drift, not a dump change: the dump has named `MirrorAvatarDataUpdateNotify` on 922
    (`avatar_list` 15) since at least the 11-24 regeneration, and each mapping branch dropped it
    with the rest of the hunks it did not own; mapped, golden test
    `v72_mirror_avatar_data_update_notify_carries_the_avatars_at_15`.
  - Not the tool: two runs give identical output, and no tool change since 11-16 moves fields.
  - Check: `--check` lists each file a fresh run would change and exits 1; the regenerated tree
    passes it, also after rebasing onto the mapping commits pushed meanwhile. The dump is not
    versioned with this repository, so a dump change shows up there too. Bun tests
    `an_unpaired_override_keeps_the_same_named_dump_message_off` and
    `a_generated_tree_differing_from_the_committed_one_is_listed`, seen failing first.
  - The protocol repository's root is now a bun workspace over `scripts/` (one `bun.lock` at
    the root), so `bun install && bun test` work from a fresh checkout; CI's install in
    `scripts/` still uses the root lock.
- [11-27-2026] (23:35:48) `fix/proto-v72-generator-drift`, review fixes: overrides that would
  silently do nothing now fail the run: a `number` on an entry that sets no field, `unpaired`
  beside a `dump` rename of the same message (in either order), and an `unpaired` entry whose
  same-named dump message is gone. `--check` needs `--astaps` (without it a correct tree reads as
  24 stale files) and reads a missing `--out` folder as empty. The prettier config moved to the
  protocol root so the root `package.json` is checked too. Bun tests in
  `an_unpaired_override_keeps_the_same_named_dump_message_off` and
  `check_compares_against_the_committed_tree_only_with_astaps`, seen failing first.
- [11-27-2026] (23:47:06) `fix/proto-v72-field-audit-batch-14`, PRO-148's batch 14, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log never
  shows, in reverse name order from `HomeSetBlueprintFriendOptionRsp`, where batch 13 stopped, to
  `HomeBlueprintInfoNotify`, plus the nested types they carry, all from static analysis of the 7.2
  client by batch 8's method. None was read by an earlier pass. `HomePlantInfoRsp` is in the batch
  though no handler builds it yet. Settles the clash batch 13 saw in passing.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and every obfuscated field name pairs only with v72 fields of
    the same name, so no override, proto line or golden test changes.
  - Settled, no change: no position is read as a rotation. `MapMarkPoint.pos` (its only Vector) is
    the instance every v72 `pos` pairs with; the rotation one is the instance `PlayerLocationInfo`
    13 and `VehicleLocationInfo` 15 carry. `WeekendDjinnInfo`'s parser (0x14BD91DB0) reads 14 into
    the position instance at 0x18 and 5 into the rotation one at 0x20, and
    `HomeBlockSubFieldData`'s (0x14EC744C0) reads 7 into the position at 0x20 and 1 into the
    rotation at 0x18, as v72 maps them (`pos` 14 and `rot` 5, `pos` 7 and `rot` 1), so batch 13's
    note does not hold; each tag loads its own instance before a store tail the two tags share.
    `HomeBlockPlaceInfo`'s parser (0x14CAED3E0) dispatches through a jump table
    (0x14CAED5B4): 1 the position at 0x20, 2 the rotation at 0x18, 3 the uint32 at 0x28, so `pos`
    1, `rot` 2 and `block_id` 3.
  - Already client-pinned, the parser agrees (5, plus 5 nested types):
    `HomeSetBlueprintFriendOptionRsp` and `HomeBlueprintInfoNotify` (both bools by the request's
    names), `HomeResourceTakeHomeCoinRsp`, `HomeResourceTakeFetterExpRsp`, `HomeExchangeWoodRsp`;
    `HomeResource` (`next_refresh_time` 15 read as a fixed32), `HomeSceneArrangementInfo`
    (`is_set_born_pos` 4, `born_rot` 7, `djinn_pos` 14, `stair_list` 8, `door_list` 10; `born_pos` 5
    by name), `HomeBlockArrangementInfo` (`deploy_furniture_list` 1, `persistent_furniture_list`
    9), `HomePlantSubFieldData` (`end_time` 4 read as a fixed32) and `HomeLimitedShopGoods`
    (`bought_num` 4 by name).
  - Settled by name and elimination, no change (14 nested types): `HomeBlueprintSearchInfo`,
    `HomeScenePointFishFarmingInfo` (`scene_id` 13 by name, `local_entity_id` 14),
    `HomeFurnitureData`, `HomeBlockFieldData` (`pos` 9, `rot` 13), `HomeAnimalData`,
    `HomeNpcData`, `HomeFurnitureSuiteData`, `HomeBlockDotPattern`, `HomePlantFieldData`,
    `HomeBlueprintSlotInfo` (five uint32s by name), `HomeBalloonGalleryRecord`,
    `HomeRacingGalleryRecord`, `HomeGroupPlayerInfo` and `HomeGroupRecord` (`group_id` 9; its
    case enum keeps the oneof at seek furniture 1251, stake 1262, balloon 1431 and racing 1978).
  - Shared types at base's numbering, as earlier passes read them (3): `ItemParam`,
    `ProfilePicture` and `Vector`.
  - Checked by their parsers, single fields or one field per type (35, plus 13 nested types):
    `HomeSearchBlueprintRsp`, `HomeScenePointFishFarmingInfoNotify`, `HomeSceneJumpRsp`,
    `HomeSceneInitFinishRsp`, `HomeSaveArrangementNoChangeRsp`, `HomePreviewBlueprintRsp`,
    `HomePreChangeEditModeNotify`, `HomePlantWeedRsp`, `HomePlantSeedRsp`, `HomePlantInfoRsp`,
    `HomePlantInfoNotify`, `HomePlantFieldNotify`, `HomePictureFrameInfoNotify`,
    `HomeNewUnlockedBgmIdListNotify`, `HomeModuleUnlockNotify`, `HomeModuleSeenRsp`,
    `HomeLimitedShopInfoChangeNotify`, `HomeLimitedShopGoodsListRsp`, `HomeLimitedShopBuyGoodsRsp`,
    `HomeKickPlayerRsp`, `HomeGetGroupRecordRsp`, `HomeGetBlueprintSlotInfoRsp`,
    `HomeGetArrangementInfoRsp`, `HomeFishFarmingInfoNotify`, `HomeEnterEditModeFinishRsp`,
    `HomeEditCustomFurnitureRsp`, `HomeDeleteBlueprintRsp`, `HomeCustomFurnitureInfoNotify`,
    `HomeCreateBlueprintRsp`, `HomeClearGroupRecordRsp`, `HomeChooseModuleRsp`,
    `HomeChangeModuleRsp`, `HomeChangeEditModeRsp`, `HomeChangeBgmRsp`, `HomeChangeBgmNotify`;
    `HomeLimitedShop`, `HomeFishFarmingInfo`, `HomeCustomFurnitureInfo`, `CustomCommonNodeInfo`,
    `HomeFurnitureCustomSuiteData`, `HomeFurnitureGroupData`, `HomeSeekFurnitureAllRecord`,
    `HomeSeekFurnitureOneRecord`, `HomeSeekFurniturePlayerScore`, `HomeStakeRecord`,
    `HomeStakePlayRecord`, `HomeBalloonRecord` and `HomeRacingRecord`. `HomePlantFieldStatus`
    keeps its values in 7.2.
  - Left unmapped, none filled by the server: `HomeSceneArrangementInfo`'s Vectors at 3 and 512 and
    bool at 11, `HomeBlueprintSlotInfo`'s bool at 4 (base's `is_save_from_other` is the only
    candidate; the server never sets it), `HomeGroupRecord`'s explosion member at 130,
    `HomeGroupPlayerInfo`'s strings at 2 and 14 (the dump's `xbox_id` 14) and
    `CustomCommonNodeInfo`'s int32 list at 4 (the dump's `param_list`).
  - Next pass, from `HomeAvatarTalkRsp` down: the home avatar summon, reward event and costume
    replies and notifies, the hide and seek replies and notifies, the group link notifies,
    `GivingRecordChangeNotify`, the `Get*` replies from `GetWorldMpInfoRsp` and on through the
    rest of the alphabet. `HitTreeNotify` is client-sent and `GuestPostEnterSceneNotify` was
    batch 9's.
- [11-28-2026] (00:08:25) `fix/proto-v72-field-audit-batch-16`, PRO-148's batch 16, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log never
  shows, in reverse name order from `HomeAvatarTalkRsp`, where batch 14 stopped, to
  `GetAvatarRecommendationRsp`, plus the nested types they carry, all from static analysis of the
  7.2 client by batch 8's method. Skipped as read by earlier passes: `GetGachaInfoRsp`,
  `GetCityHuntingOfferRsp` and `GetBattlePassProductRsp`; `HitTreeNotify` is client-sent and
  `GuestPostEnterSceneNotify` was batch 9's. `GetAllMailRsp`, further down, was read by the 11-26
  batch and stays skipped.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, so no override, proto line or golden test changes.
  - Named wrong, no wire effect: `LanV5CardBriefInfo` maps base's `import_from_ugc_guid` at 5, as
    the version dump labels it, but 5 is the class's only uint64 and carries the obfuscated name
    of every 7.2 `ugc_guid` (`GetUgcReq` 7, `SaveUgcRsp` 11, `GetUgcRsp` 8, `UgcMusicBriefInfo` 5);
    AstaPS and Starlight-Protocol's 6.6 and 7.0 classes also name it `ugc_guid`. The server never
    fills the brief, so nothing reaches the wire. Not changed: base has no `ugc_guid` here and the
    overrides cannot unmap a field, so it needs a base decision (rename base's field or add
    `ugc_guid`).
  - Checked by their readers (1, plus 1 nested type): `HomeAvatarSummonAllEventNotify` and
    `HomeAvatarSummonEventInfo` (the expiry check, 0x151B6C9C0, takes the server time in seconds
    and reports the event over once it passes the uint32 at 0x20, which the parser fills from 14,
    so 14 is `event_over_time` and `suit_id` 3 the other unnamed uint32; the server fills both).
  - Already client-pinned, the parser agrees (11, plus 4 nested types):
    `GetAvatarRecommendationRsp`, `GetBeyondPlayerInfoRsp`, `GetHomeLevelUpRewardRsp`,
    `GetParentQuestVideoKeyRsp`, `GetProfilePictureDataRsp`, `GetReliquaryRecommendationRsp`,
    `GetTribalReputationInfoRsp`, `GetHuntingV2OfferRsp`, `HideAndSeekPlayerReadyNotify`,
    `HideAndSeekPlayerSetAvatarNotify`, `HideAndSeekSelectSkillRsp`; `TribalReputationInfo`
    (`tribe_id` 14 by `HuntingV2OfferData`'s 4), `HuntingV2OfferData`, `CityReputationQuestInfo`
    and `CompoundQueueData`.
  - Settled by name and elimination, no change (6, plus 15 nested types):
    `HomeAvatarCostumeChangeNotify` (`avatar_id` 2 and `costume_id` 4 by name),
    `GetOnlinePlayerInfoRsp` (`target_uid` 3 and `param` 14 by name),
    `GetPlayerMpModeAvailabilityRsp` (`retcode` 8 by name, `mp_ret` 15 the other int32),
    `GetGameplayRecommendationRsp` (`type` 3 and `avatar_id` 9 by name), `GetSignInRewardRsp`,
    `GetBlossomBriefInfoListRsp`; `GivingRecord` (`config_id` 5, `group_id` 6 and `giving_id` 11
    by name, `last_group_id` 1 the last; `is_finished` 13 by name, `is_gadget_giving` 14 the other
    bool), `HuntingPair` (`monster_config_id` 3 and `refresh_id` 4 by name), `SignInInfo` (six
    uint32s by name), `BlossomBriefInfo` (seven uint32s by name, `monster_level` 4 the last),
    `CityReputationInfo` (`next_refresh_time` 4, `exp` 6 and `level` 12 by name),
    `CityReputationHuntInfo` (`is_open` 15 and `has_reward` 9 by name),
    `CityReputationRequestInfo.RequestInfo` (`request_id` 11 and `quest_id` 12 by name),
    `DailyDungeonEntryInfo`
    (`recommend_dungeon_id` 5 and `dungeon_entry_config_id` 14 by name, `dungeon_entry_id` 15 the
    last), `DungeonEntryInfo` (`dungeon_id` 1 and `next_refresh_time` 9 by name),
    `BonusActivityInfo` (`state` 13 by name, `bonus_activity_id` 2), `GroupLinkBundle`
    (`bundle_id` 5, `radius` 10 and `scene_id` 15 by name; `is_activated` 1 by name,
    `is_show_mark` 14), `GameplayRecommendationElementReliquaryResponse` (`equip_type` 3 and
    `element_type` 7 by name), `SocialShowAvatarInfo` (`avatar_id` 1, `level` 2 and `costume_id` 3
    by name), `UgcMusicNote` (`end_time` 11 and `start_time` 12 by name), `LanV5CardEntry` (`id`
    11 and `value` 13 by name).
  - Shared types at base's numbering, as earlier passes read them (14): `ItemParam`, `Vector`,
    `ProfilePicture`, `OnlinePlayerInfo`, `EquipParam`, `ShowAvatarInfo`, `ShowEquip`,
    `PropValue`, `AvatarFetterInfo`, `FetterData`, `AvatarExcelInfo`, `Reliquary`, `Weapon` and
    `WeeklyBossResinDiscountInfo`.
  - Checked by their parsers, single fields or one field per type (22, plus 20 nested types):
    `HomeAvatarTalkRsp`, `HomeAvatarSummonFinishRsp`, `HomeAvatarSummonEventRsp`,
    `HomeAvatarRewardEventGetRsp`, `GroupLinkMarkUpdateNotify`, `GroupLinkDeleteNotify`,
    `GivingRecordChangeNotify`, `GetWorldMpInfoRsp`, `GetUgcRsp` (its two oneofs at the dump's
    numbers, record 9, 11 and 15 and brief 527, 798 and 861), `GetShopmallDataRsp`,
    `GetRecentMpPlayerListRsp`, `GetPushTipsRewardRsp`, `GetOnlinePlayerListRsp`,
    `GetMailItemRsp`, `GetHuntingOfferRewardRsp`, `GetFriendShowAvatarInfoRsp`,
    `GetDungeonEntryExploreConditionRsp`, `GetDailyDungeonEntryInfoRsp`, `GetCompoundDataRsp`,
    `GetCityReputationInfoRsp`, `GetBonusActivityRewardRsp`, `GetBargainDataRsp`;
    `HomeAvatarTalkFinishInfo`, `UgcMusicRecord`, `UgcMusicTrack`, `LanV5CardRecord`,
    `LanV5CardSocial`, `TribalReputationQuestInfo`, `TribalReputationHuntInfo`,
    `TribalReputationExploreInfo`, `CityReputationExploreInfo`, `DungeonEntryCond`,
    `BeyondPlayerInfo`, `BargainSnapshot`, the gameplay recommendation skill, reliquary, reliquary
    set, element reliquary set, element weapon and weapon responses, its main prop data and its
    weapon data. The enums
    `UgcType` (7.2 adds 2 and 3), `RecordUsage` (adds 5), `FriendOnlineState`,
    `FriendEnterHomeOption`, `PlatformType` (adds 15 to 22), `HuntingOfferState`,
    `DungeonEntryBlockReason` and `BeyondPlayerInfo`'s online state and world type keep their
    values in 7.2.
  - Left unmapped, the server fills them: `BargainSnapshot`'s `price_low_limit` and
    `expected_price` (the server fills both now, so batch 9's "none filled" no longer holds).
    7.2 has two unmapped uint32s, 7 and 9; the reply handler (0x148522C70) copies 9 into the
    bargain record's 0x18 and 7 into its 0x24, and the quest conditions 35 to 37
    (`QUEST_COND_BARGAIN_ITEM_GT`, `EQ` and `LT`, 0x1485F54C8) compare the player's count of the
    bargain item with 7; the bargain page (0x14834C3B0) reads only the record's mood and the
    value derived beside it. That did not settle which of base's two 7 is, so neither is mapped.
    `CityReputationInfo.total_accept_request_num` (base 8), against the unmapped uint32s at 2 and
    11 (2 shares its name with the uint32 of `TribalReputationInfo`'s unmapped member at 213, 11
    with `TribalReputationInfo`'s unmapped 15; the reply handler, 0x14EBAD3F0, keeps the info
    whole, and no reader of either was reached).
  - Not settled, none filled by the server: `UgcMusicBriefInfo`'s `publish_time` 2 against
    `save_time` 15 and its four bools, and `SocialShowAvatarInfo`'s `talent_level` 4 against
    `avatar_element_type` 5. `FriendBrief`'s groups stay as the seventh batch left them.
  - Left unmapped, none filled by the server: `HomeAvatarTalkFinishInfo` 9,
    `HomeAvatarCostumeChangeNotify` 7, `GroupLinkBundle` 7 and 12, `GetUgcRsp`'s short video
    members 15 and 527, `UgcMusicBriefInfo`'s 13 other fields, `LanV5CardBriefInfo` 4, 6 to 11 and
    15 (base's `is_liked` and `is_stored` among the bools), `LanV5CardEntry` 1, 5, 8, 10 and 15,
    `TribalReputationHuntInfo` 4, `SignInInfo`'s bools 3 and 13 (base's `is_cond_satisfied`),
    `GetShopmallDataRsp` 4, 10 and 14, `GetReliquaryRecommendationRsp` 2, 5, 8 and 14,
    `GetRecentMpPlayerListRsp` 11, `GetProfilePictureDataRsp` 5, `GetParentQuestVideoKeyRsp` 3,
    `GetMailItemRsp` 5, `GetAvatarRecommendationRsp` 6, `HuntingV2OfferData` 8, `ShowAvatarInfo`
    14 to 18, `Reliquary` 6 to 8, `Weapon` 5 and 6, `DungeonEntryCond` 1, 2 and 4 to 6,
    `DailyDungeonEntryInfo` 7 and 12, `DungeonEntryInfo` 5 and 15, `CityReputationInfo` 3,
    `BonusActivityInfo` 3, `BeyondPlayerInfo` 11 and the gameplay recommendation responses' lists
    and maps base has no counterpart for.
  - Next pass, from `GetAuthkeyRsp` down: `GetAllUnlockNameCardRsp`, the all-mail notifies,
    `GetActivityShopSheetInfoRsp`, the `GCG*` replies and notifies from
    `GCGWorldChallengeUnlockNotify` and on through the rest of the alphabet.
- [11-28-2026] (00:01:20) `fix/proto-v72-field-audit-batch-15`, PRO-148's batch 15, the most-sent
  pass: the server-sent messages a 7.2 client session's server log (two fresh sessions, 150
  server-sent kinds) shows that no earlier pass had read in the 7.2 client, by count, plus the
  nested types they carry and `MaterialDeleteReturnNotify`, which batch 13 handed over. Only 15
  qualify: every other kind in the log is checked by an earlier batch, so the pass stops short of
  40. Method as batch 8: each class by its cmd id, its field table for every tag's wire type and
  instance offset, and a parser or reader for each group of same-typed fields.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the field
    table gives, and no shared instance name pairs with a different v72 field, so no override,
    proto line or golden test changes.
  - Checked by their readers (4, plus 2 nested types): `DailyAttendanceDataNotify` (the 7297
    handler, 0x1501B8480, copies the seven uint32s into the daily task module; the stage check,
    0x1501B3AB0, divides 10 by the stage count for one stage's points, divides 12 by that to count
    reached stages and subtracts 7 from the stage total, the long-term ratio, 0x1501B67B0, divides 2
    by the same stage points, and the reset countdown, 0x1501B32A0, reads 4, all as overrides.json
    has them; 13 stays unmapped), `MaterialDeleteReturnNotify` (the parser, 0x1530FAC70, reads tag
    114 into the map at +0x18 and tag 122 into +0x20; the bag's reader, 0x14A8D3750, acts only
    while the enum at 4 is 0, the bag type, and opens the recycle dialog with +0x18 first),
    `SceneTeamUpdateNotify` and `SceneTeamAvatar` (the team builder, 0x1507CFFD0, looks the avatar
    entity up by the guid at 11, keys it by the entity id at 9 beside the uid at 3, compares 10
    with the current scene and copies the bool at 2 into the team manager only for the local
    player's avatar; `is_in_mp` 13 is the notify's only bool), `PlayerLoginRsp` (the 20835
    handler, 0x150803AE0, switches on the retcode at 8, folds the double at 1852 into a global
    time and compares 11 and 10 with two globals, named as `DataResVersionNotify`'s 1 and 11; the
    server fills only 1852 and `player_data_version` 7, which this handler does not read).
  - Already client-pinned, the field table agrees (5, plus 1 nested type):
    `GetWidgetQuickSlotListRsp`, `TeamHexenzirkelChangeNotify` and `TeamHexenzirkelInfo` (the
    handler sums 1 and 4, so a level at 1 reads the same), `GCGArenaScheduleBriefInfoNotify`
    (`cur_schedule_id` 2 as `GetBattlePassProductRsp`'s 15, `end_schedule_id` 6 the other uint32),
    `PathfindingEnterSceneRsp`.
  - Checked by their field tables, one field per type (6): `SceneEntityAppearNotify` (2, 9 and 1;
    batch 5 reached it only by its static constructor), `SceneInitFinishRsp`, `PostEnterSceneRsp`,
    `EnterSceneReadyRsp`, `EnterSceneDoneRsp` (each a uint32 token and an int32 retcode, their masks
    proven by scene entry) and `DeathZoneInfo` (`id` 5, `is_open` 6).
  - Settled by name, official numbering and elimination, no change (2, plus 1 nested type):
    `PlatformStartRouteNotify` (`entity_id` 1 and `scene_time` 14 by name, the latter as
    `PlatformStopRouteNotify`'s 15), `PlatformInfo` (official 3.4's numbering throughout;
    `route_id` 1 as `SceneRouteChangeInfo`'s 3, `point_id` 16 as the dungeon replies', `is_started`
    8 as `HuntingOngoingNotify`'s 7, `is_active` 14 as `WidgetSlotData`'s 15), `GetPlayerTokenRsp`
    (the uint32s and strings the server fills carry the version dump's names, `country_code` 1847
    also as the token request's 8; `sign` 208 and `server_rand_key` 477 are proven by the key
    exchange the login completes).
  - Not settled, no reader reached (the numbers and types match; which is which rests on the
    dump's labels): `SceneTeamAvatar`'s `is_on_scene` 549 against `is_player_cur_avatar` 15 (every
    reader the team builder has tests both together), `GetPlayerTokenRsp`'s
    `client_version_random_key` 658 against its other strings (the 27808 handler is a hotfix stub),
    and `HomeExchangeWoodInfo`'s `exchanged_count` 2 against `exchange_limit` 14 (the 25452 handler,
    0x151B84280, copies 13, 2, 14 and 10 into a sorted list whose consumers it does not reach;
    `wood_id` 13 by the exchange request's name).
  - Left unmapped, none filled by the server: `EnterSceneDoneRsp`'s message at 12, `PlayerLoginRsp`'s
    `msg` 154, `platform_type` 120, the uint32s at 259 and 1331, the bools at 548, 972 and 451 and
    the messages at 265, 288 and 470, `GetPlayerTokenRsp`'s strings at 410 (`game_biz` by name),
    1170, 1726, 1745 and 808, its bytes at 838, its bools at 646, 1352 and 74 and the uint32s at
    1031 and 1570, `DailyAttendanceDataNotify` 13, `PlatformInfo` 17 and `SceneTeamAvatar` 645.
  - Left for later passes: `SceneEntityMoveNotify` and `MassiveEntityElementOpBatchNotify`, batch
    5's other two partly checked messages, do not show in this log; `SceneEntityInfo` stays as
    earlier passes graded it.
- [11-28-2026] (00:32:02) `fix/proto-v72-command-id-recovery`, the section 4 command id blockers
  once more, static analysis of the 7.2 client checked against the 7.0 client and its string
  literals. Two routes the earlier passes missed: a page can register its own packet listener
  (a page override passing the cmd id, and a page override comparing it) instead of a module
  dispatcher answering, and the 7.0 client names the dialog texts its senders sit behind. Each
  mapping is an `overrides.json` entry with a golden test seen failing first; base gains commands
  1878 and 1879.
  - Placed: `TrialAvatarInDungeonIndexNotify` 27918 (`trial_avatar_index_id` 12, PRO-308). Of the
    seven commands holding the trial index's obfuscated name, 3605 is the first pass notify (the
    dungeon settle notify names its case `trial_avatar_first_pass_dungeon_notify`), four are the
    enter and reward pairs and 26598 holds the index with a training step; 27918 holds the index
    alone. The 7.0 client has the same seven, and neither client handles the notify.
  - Placed: `HomeUpdateFishFarmingInfoRsp` 21303 (`retcode` 13, HOM-57). The fish page that sends
    7256 registers a listener for 21303 (0x148F992A0) and closes on it (0x148F983B0); the 7.0
    fish page does the same for Starlight-Protocol's 7.0 id 20797. 28284, left by elimination
    before, is not it.
  - Placed: `BackRebornGalleryReq` 2858 (`gallery_id` 4, WLD-330, base 1878). The gallery
    manager's two gallery-id senders are 2858 (0x151F3BF00, from confirm dialogs) and 24472
    (0x151F5EB00, after an interrupt or from a settle page's restart). In the 7.0 client the same
    pair is 3890, behind the wind field reset and island party stop challenge confirms, and 27910,
    the restart button sent after an interrupt. An older client's named gallery module has one
    gallery-id request beside the parameterless interrupt, `RequestBackRebornGallery`, and 3.4
    has no generic gallery restart, so 24472 is a post-3.4 restart.
  - Placed: `PlayerApplyCreateBlueprintNotify` 9827 (`src_player_info` 3, `src_app_id` 8, HOM-77,
    base 1879). The mp module dispatcher routes 9827 to 0x148DE2D00, which queues an apply entry of
    type 3 (the client's `BlueprintCopyConfirm`) exactly as the 24164 handler queues type 2; the
    module's answer sends 25479 for type 3 (0x148DE6F70 through its jump table to 0x148DE7B00).
    The bool at 6, unmapped in 24164 too, stays unmapped.
  - Still open, `FurnitureMakeHelpReq` (HOM-42, PRO-158): the home module's only unmapped empty
    requests are 5161, sent from the realm building page and the quick get page, and 7994, sent on
    the building page's open; neither is the craft page's help.
  - Still open, `PlayerGetForceQuitBanInfoReq` (FEA-331): the 26490 handler always opens the
    leave dialog or leaves, and 375 is sent by the setup of an mp play avatar page (0x14F3B5E00),
    so 375 is ruled out as 26756 was; the mp module sends no other unmapped empty request.
  - Still open, `HideAndSeekSelectAvatarRsp` and `HideAndSeekSetReadyRsp` (WLD-347): all eight
    candidate replies reach the multistage dispatcher's shared retcode toast.
  - Still open, `EnterIrodoriChessDungeonReq` (WLD-389): 2275 is the only reply holding a retcode,
    the level and a bool; 24485 and 24677 hold the level and a bool and were not read.
  - Still open, the vintage camp notifies (FEA-263): the 7.0 client handles neither, and the 7.0
    group bundle field's obfuscated name sits only in a reminder pair 7.2 dropped, so no 7.2 name
    anchors it.
  - Still open, `GCGPVEStartGameRsp` (GCG-103): 330's sender is called from the card game PvE
    hard main page (0x150488490); its reply was not found.
- [11-28-2026] (00:25:20) `fix/proto-v72-field-audit-batch-17`, PRO-148's batch 17, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log never
  shows, in reverse name order from `GetAuthkeyRsp`, where batch 16 stopped, to
  `GCGDSChangeDeckNameRsp`, plus the nested types they carry, all from static analysis of the 7.2
  client by batch 8's method. Skipped: `GetAllMailRsp`, read by the 11-26 batch,
  `GadgetTalkChangeNotify`, which the log now shows, and `GetAllMailNotify`, which the 7.2 client
  only writes (its class has no reader) and the server only receives.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and no shared instance name pairs with a different v72
    field, so no override, proto line or golden test changes.
  - Checked by their readers (1, plus 1 nested type): `GetAllMailResultNotify` (the handler,
    0x150089E20, returns on a nonzero 5, picks the collected or the inbox list by the bool at 12,
    keys the run by the string at 2, sizes its page flags by the uint32 at 4 and sets the flag at
    the uint32 at 14 minus one, so `total_page_count` 4 and `page_index` 14, the order the dump
    pins); `MailData` (the mail copy, 0x147AC9B30, takes 1 as the id, as the 1675 handler keys
    it, and its sort, 0x147ACA8A0, puts mails whose bool at 12 is set or whose item list is empty
    last, then mails with a nonzero 10 first, then the larger 8 first, so `is_attachment_got` 12,
    `importance` 10 and `send_time` 8).
  - Already client-pinned, the parser agrees (18, plus 30 nested types):
    `GCGWorldChallengeUnlockNotify`, `GCGStartArenaChallengeRsp`, `GCGSkillPreviewNotify`,
    `GCGSettleOptionRsp`, `GCGSettleNotify` (its oneof at the case enum's arena 512 and PvE
    activity 1481), `GCGSetArenaDeckRsp`, `GCGOperationRsp`, `GCGLevelChallengeDeleteNotify`,
    `GCGInitFinishRsp`, `GCGGrowthLevelTakeRewardRsp`, `GCGGetArenaScheduleInfoRsp`,
    `GCGGetArenaHonorCharacterInfoRsp`, `GCGGetArenaHistoryInfoRsp`,
    `GCGGetArenaHistoryDeckDetailInfoRsp`, `GCGGameBriefDataNotify`, `GCGDSFieldUnlockNotify`,
    `GCGDSDeleteDeckRsp`, `GCGDSChangeFieldRsp`; the eight arena infos the replies carry,
    `GCGArenaSettle`, `GCGPVEActivitySettle`, `GCGGameBriefData`, `GCGPlayerBriefData`, the
    twelve skill preview and onstage change types, `GCGMsgPhaseChange`, `GCGPhaseDetail`,
    `Discover` (4 a packed uint32 list), `GCGMsgUpdateController`, `GCGMsgAddDice` and
    `GCGCostReviseInfo`.
  - Settled by name and elimination, no change (7, plus 7 nested types and the duel messages
    below): `GetAuthkeyRsp` (`game_biz` 5 and `auth_appid` 12 by name, `authkey` 1 the last
    string; the field table holds only the dump's six fields), `GCGTCTavernInfoNotify` (five
    uint32s by name), `GCGTavernNpcInfoNotify` (`character_npc` 10 the single info),
    `GCGStartChallengeRsp`, `GCGStartChallengeByCheckRewardRsp` (`config_id` and `level_id` by
    name), `GCGInviteGuestBattleRsp`, `GCGGrowthLevelNotify`; `MailTextContent` (`sender` 3 the
    last string), `ActivityShopSheetInfo` (`sheet_id` 4 the last uint32), `GCGTavernNpcInfo`,
    `GCGCard`, `GCGMessagePack` (`controller_id` 13 the other uint32), `GCGDamageDetail`,
    `GCGMsgOpTimer` and the duel messages whose uint32s pair by name (`GCGMsgDiceRoll`'s
    `dice_num` 2, `GCGMsgWaitingListChange`'s `cur_index` 3 and `GCGMsgMoveCard`'s
    `fail_guid_list` 3 the last of their groups).
  - `GCGMessage`: the 35 v72 cases sit at the numbers and types the oneof's case enum gives;
    7.2 adds 14 more (transfer to opponent 53, discover end 230, character index 248, legend
    469, replace 760, global variable 953, discover refresh count 1137, zone shuffle 1209, bust
    1310, attachment 1394, discover refresh 1539, element mastery 1884, field update 2038, break
    up 2040), none of which the server builds.
  - Shared types at base's numbering, as earlier passes read them (6): `ItemParam`,
    `ProfilePicture`, `EquipParam`, `MailItem`, `MaterialDeleteInfo` and `Uint32Pair`.
  - Checked by their parsers, single fields or one field per type (14, plus their nested types):
    `GetAllUnlockNameCardRsp`, `GetActivityShopSheetInfoRsp`, `GCGTCTavernChallengeUpdateNotify`,
    `GCGTCInviteRsp`, `GCGMessagePackNotify`, `GCGLevelChallengeFinishNotify`,
    `GCGInviteBattleNotify`, `GCGHeartBeatNotify`, `GCGGrowthLevelRewardNotify`,
    `GCGDuelPrepareRsp`, `GCGDSDeckUpdateNotify`, `GCGDSDeckSaveRsp` (`create_time` 11 read as a
    fixed32), `GCGDSDeckCodeRsp`, `GCGDSChangeDeckNameRsp`; `GCGTCTavernChallengeData` and the
    other duel messages and cost infos the pack carries (`GCGMsgDiceReroll`'s side list at 10
    read packed or not).
  - Left unmapped, the server fills them, as earlier passes left them: `GCGGameBriefData`'s
    `game_uid` and `verify_code` (the uint32s at 3 and 15, whose instance names only two unmapped
    7.2 commands share), and `GCGMsgSkillResult`'s and `GCGMsgNoDamageSkillResult`'s sequence,
    source and hp fields (PRO-143's list).
  - Left unmapped, none filled by the server: `GCGArenaScheduleDetailInfo` 1, 6 and 12 (base's
    last win and fail counts and schedule end among them), `GCGSkillPreviewNotify` 1,
    `GCGSkillPreviewTargetInfo` 14, `GCGSkillPreviewInfo` 5 and 9, `GCGSettleNotify` 13 and its
    infinite and auto battle settle cases 188 and 1843, `GCGCard` 2, 7 and 11,
    `GCGCostReviseInfo` 2, 3, 4, 7 and 13, `Discover` 1, 2, 5, 6 and 10, `GCGPlayCardCostInfo` 3
    and 11, `GCGInviteGuestBattleRsp` 2 and `GCGInviteBattleNotify` 7 (base's
    `festival_mode_type` is a candidate for each), `GCGGrowthLevelTakeRewardRsp` 2,
    `GCGPlayerBriefData` 2, `GCGDSChangeFieldRsp` 1, `GCGMsgSkillLimitsChange` 13 and 14 and
    `GCGLimitsInfo` 4 and 13.
  - Next pass, from `GCGDSChangeCurDeckRsp` down: the deck, card face and card back replies and
    notifies, `GCGCancelArenaChallengeRsp`, `GCGBossChallengeUpdateNotify`, `GCGBackToDuelRsp`,
    `GCGAskDuelRsp`, the invite battle reply and notify, `GalleryPreStartNotify`, the gadget
    notifies and on through the rest of the alphabet.
- [11-28-2026] (01:21:09) `fix/proto-v72-field-audit-batch-18`, PRO-148's batch 18, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log
  never shows, in reverse name order from `GCGDSChangeCurDeckRsp`, where batch 17 stopped, to
  `FishBaitGoneNotify`, plus the nested types they carry, all from static analysis of the 7.2
  client by batch 8's method. Skipped as read by earlier passes: `GadgetStateNotify`,
  `GadgetInteractRsp`, `GachaWishRsp` and `FinishMainCoopRsp`; `GachaOpenWishNotify` and
  `ForceDragBackTransferNotify` are client-sent (their classes have a writer and no reader).
  `GadgetTalkChangeNotify`, which batch 17 skipped as logged, is in: the fresh log no longer
  shows it.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and no shared instance name pairs with a different v72
    field, so no override, proto line or golden test changes.
  - Already client-pinned, the parser agrees (11, plus the duel snapshot's nested types):
    `GCGDSChangeCurDeckRsp`, `GCGDSChangeCardBackRsp`, `GCGDSCardProficiencyNotify`,
    `GCGDSCardNumChangeNotify`, `GCGDSCardFaceUnlockNotify`, `GCGDSCardBackUnlockNotify`,
    `GCGCancelArenaChallengeRsp` (with `GCGArenaScheduleDetailInfo` and `GCGArenaDeckInfo`),
    `GCGBackToDuelRsp`, `GCGAskDuelRsp` (`GCGDuel` and its fields, phases, show infos, cost
    revises, cards, op timers and challenges as the 11-24 duel snapshot pass mapped them),
    `FurnitureMakeSlotUnlockRsp`, `ForceDragAvatarNotify` (`delta_time_ms` 8 and
    `last_move_time_ms` 13 pinned; `entity_id` 4 and `scene_time` 5 by name).
  - Oneofs read by their case enums: `GalleryStartNotify`'s detail takes `FlowerStartParam` at
    15 and `ElectroherculesStartParam` at 11, so `flower_start_param` 15 is right; `Item`'s
    detail takes material 5, equip 6 and furniture 7 (7.2 adds beyond material 8, facility 9
    and tps weapon 10), and `Equip`'s reliquary 1 and weapon 2, with `is_locked` 3 the field
    table's bool.
  - Settled by name and elimination, no change (7, plus 6 nested types):
    `GCGDSChangeCardFaceRsp` (`card_id` 12 as the pinned proficiency and count notifies' card,
    `face_type` 13 as `GCGCard`'s 6), `GalleryStartNotify` (all five uint32s by name),
    `GalleryPreStartNotify` (`gallery_id` 3 by name, `pre_start_end_time` 5 the other),
    `GadgetTalkChangeNotify` (`gadget_entity_id` 15 by name, `cur_gadget_talk_state` 6 the
    other), `ForgeQueueManipulateRsp` (return and output lists pinned,
    `extra_output_item_list` 3 by name), `FishPoolDataNotify` (`today_fish_num` 11 by
    `FishPoolInfo`'s name, `entity_id` 15), `FishBattleEndRsp` (talent and drop lists pinned,
    `reward_item_list` 15 by name); `GadgetGeneralRewardInfo` (all four by name),
    `FurnitureMakeData` (`make_id` 2, `avatar_id` 3 and `index` 15 by name, `dur_time` 7 the
    last uint32; `begin_time` 8 by name, `accelerate_time` 5 the other fixed32),
    `FurnitureMakeBeHelpedData` (`icon` 2 and `uid` 7 by name), `FurnitureMakeMakeInfo`
    (`furniture_id` 2 by name, `make_count` 5), `ForgeQueueData` (`queue_id` 7, both finish
    timestamps and `unfinished_count` 15 pinned, `forge_id` 2 and `avatar_id` 9 by name,
    `finish_count` 3 the last) and `GalleryFlowerStartParam`.
  - Checked by their parsers, single fields or one field per type (22, plus 2 nested types):
    `GCGBossChallengeUpdateNotify` and `GCGBossChallengeData`, `GCGApplyInviteBattleRsp`,
    `GCGApplyInviteBattleNotify`, `GalleryStopNotify`, `GadgetGeneralRewardInfoNotify`,
    `GadgetChainLevelChangeNotify`, `GadgetAutoPickDropInfoNotify`, `FurnitureMakeStartRsp`
    and `FurnitureMakeSlot`, `FurnitureMakeCancelRsp`, `FurnitureMakeBeHelpedNotify` (the
    parser stores 2 in the slot and 10 in the helped data, as mapped),
    `FunitureMakeMakeInfoChangeNotify`, `ForgeStartRsp`, `ForgeQueueDataNotify`,
    `ForgeGetQueueDataRsp`, `ForgeFormulaDataNotify`, `FishEscapeNotify`, `FishChosenNotify`,
    `FishCastRodRsp`, `FishBiteRsp`, `FishBattleBeginRsp`, `FishBaitGoneNotify`, and the empty
    `FurnitureMakeFinishNotify` (neither side has a field).
  - Shared types at base's numbering, as earlier passes read them: `ItemParam`, `ItemHint`,
    `Material`, `MaterialDeleteInfo`, `Reliquary`, `Weapon`, `Furniture`, `MotionInfo`,
    `Vector` and `ProfilePicture`.
  - Left unmapped, none filled by the server: `GalleryStartNotify`'s electrohercules case 11
    (base's `electrohercules_start_param` 7), `GCGDSChangeCardBackRsp`'s bool at 13,
    `GadgetAutoPickDropInfoNotify`'s list at 8, and `ForceDragAvatarNotify`'s bool 1, double 3,
    int32 7, float 9, string 14 and Vector 15 (base's six placeholders at 5000 to 5005).
  - Next pass, from `FishAttractNotify` down: `ExitFishingRsp`, `ExecuteGroupTriggerRsp`,
    `ExecuteGadgetLuaRsp`, the `Evt*` notifies the log does not show, `EntityMoveRoomNotify`,
    the trial avatar, fishing and arena challenge entries, the dungeon way point, revive point,
    restart, candidate team and die replies and notifies, the drafts and on through the rest of
    the alphabet.
- [11-27-2026] (23:10:58) `fix/proto-v72-generator-drift`, PLT-310: a fresh run of the tool
  changed eleven `v72/proto` files that nobody's overrides touched, so every mapping branch had
  been keeping only its own hunks. Causes, each checked against the committed tree message by
  message:
  - Hand edits with no override behind them: `DungeonRestartResultNotify.is_add_accept` 4 and
    `GetBeyondPlayerInfoRsp.player_info_list` 12, whose `names.toml` entries name obfuscated
    fields while the dump spells them `is_add_accpet` and `beyond_player_info`, so a run dropped
    both; and `MistTrialSelectAvatarAndEnterDungeonReq.SelectAvatarIndex` (trial avatar 6,
    formal guid 1), which a run left unwritten. All three now come from `overrides.json` (the
    nested pair on the evidence its golden test already pins); none was wrong.
  - A hand deletion: `BartenderGetFormulaRsp` on 3364 (11-27, third pass), which the dump names
    and so a run paired again. The new `unpaired` override keeps a base message off the dump
    message of its name, and off any AstaPS opcode.
  - Hand placement: fields appended at the end of a message, messages appended at the end of a
    file, and two hand-written `oneof` blocks (`GCGPhaseDetail`, the mist trial slot). The tool
    writes base order and flat fields, as in every other message with a base oneof; the wire is
    the same.
  - Drift, not a dump change: the dump has named `MirrorAvatarDataUpdateNotify` on 922
    (`avatar_list` 15) since at least the 11-24 regeneration, and each mapping branch dropped it
    with the rest of the hunks it did not own; mapped, golden test
    `v72_mirror_avatar_data_update_notify_carries_the_avatars_at_15`.
  - Not the tool: two runs give identical output, and no tool change since 11-16 moves fields.
  - Check: `--check` lists each file a fresh run would change and exits 1; the regenerated tree
    passes it, also after rebasing onto the mapping commits pushed meanwhile. The dump is not
    versioned with this repository, so a dump change shows up there too. Bun tests
    `an_unpaired_override_keeps_the_same_named_dump_message_off` and
    `a_generated_tree_differing_from_the_committed_one_is_listed`, seen failing first.
  - The protocol repository's root is now a bun workspace over `scripts/` (one `bun.lock` at
    the root), so `bun install && bun test` work from a fresh checkout; CI's install in
    `scripts/` still uses the root lock.
- [11-27-2026] (23:35:48) `fix/proto-v72-generator-drift`, review fixes: overrides that would
  silently do nothing now fail the run: a `number` on an entry that sets no field, `unpaired`
  beside a `dump` rename of the same message (in either order), and an `unpaired` entry whose
  same-named dump message is gone. `--check` needs `--astaps` (without it a correct tree reads as
  24 stale files) and reads a missing `--out` folder as empty. The prettier config moved to the
  protocol root so the root `package.json` is checked too. Bun tests in
  `an_unpaired_override_keeps_the_same_named_dump_message_off` and
  `check_compares_against_the_committed_tree_only_with_astaps`, seen failing first.
- [11-28-2026] (01:55:30) `fix/proto-v72-field-audit-batch-19`, PRO-148's batch 19, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log
  never shows, in reverse name order from `FishAttractNotify`, where batch 18 stopped, to
  `DungeonPlayerDieRsp`, plus the nested types they carry, all from static analysis of the 7.2
  client by batch 8's method. Skipped as read by earlier passes: `FinishMainCoopRsp`,
  `EvtBulletHitNotify`, `EntityAuthorityChangeNotify`, `EntityAiSyncNotify` and
  `DungeonEntryInfoRsp`; skipped as client-sent (their classes have a writer and no reader):
  `EvtDoSkillSuccNotify`, `EvtDestroyServerGadgetNotify`, `EvtDestroyGadgetNotify`,
  `EvtCreateGadgetNotify` and `EntityMoveRoomNotify`.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and no shared instance name pairs with a different v72
    field, so no override, proto line or golden test changes for the batch.
  - Checked by their readers (1, plus its oneof): `DungeonSettleNotify` (the parser, 0x149B14C30,
    stores 2 as the bool at 0x48, 5, 9, 10 and 11 as the uint32s at 0x50, 0x54, 0x58 and 0x5C, 7
    at 0x60, and the lists and maps at 4, 6, 8, 12 and 15; the settle page, 0x149E4DD20, picks its
    title by the bool at 2 and counts down 11 minus now, so `is_success` 2 and `close_time` 11; a
    second page, 0x1482FF390, picks its text by whether 9 is 2, so `result` 9; another,
    0x1500D3490, keeps 7 beside the dungeon id 10, as `use_time`; `create_player_uid` 5 by name).
    Its oneof's case enum names every member v72 maps at the number mapped (effigy challenge 71,
    tower level end 140, wind field 237, summer time 266, parkour 398, team chain 549, crystal
    link 708, roguelike 723, trial avatar first pass 963, instable spray 1194, fungus fighter
    1307, effigy challenge v2 1409, triathlon 1632, diversity battle 1684, pacman 1802), as do
    `AnimatorParameterValueInfo`'s (`int_val` 2, `float_val` 3, `bool_val` 4) and `PropValue`'s
    (`ival` 2, `fval` 3).
  - Already client-pinned, the parser agrees (4, plus 5 nested types):
    `EnterArenaChallengeLevelRsp` (virtualized parser), `EvtAnimatorParameterListNotify`,
    `ExecuteGroupTriggerRsp`, `EvtAvatarEnterFocusNotify` (its seven bools; `unknown_01` 1 from the
    dump); `EvtRushMoveInfo` (`pos` 13 the last Vector), `EvtAnimatorStateChangedInfo`
    (`entity_id` 14 the last uint32), `TowerLevelEndNotify`, `HitCollision` (`hit_dir` 10 the
    other Vector) and `AttackResult`'s 13 pinned members.
  - Settled by name and elimination, no change (12, plus 13 nested types): `FishAttractNotify`,
    `EvtSetAttackTargetNotify` (`select_point_index` 1 the last uint32), `EvtFaceToEntityNotify`
    (`entity_id` 15 by name, `face_entity_id` 12), `EvtEntityStartDieEndNotify` (`entity_id` 4,
    `die_state_flag` 9), `EvtAvatarStandUpNotify` (`direction` 9 by name, `performID` 3),
    `EnterTrialAvatarActivityDungeonRsp`, `DungeonRestartRsp`, `DungeonRestartInviteNotify`,
    `DungeonRestartInviteReplyRsp` (virtualized parser; `is_trans_point` 3 and `is_accept` 8 by
    name), `EvtBeingHitsCombineNotify` and `EvtBeingHitNotify` (`EvtBeingHitInfo`'s `peer_id` 1 by
    name, `frame_num` 9), `EvtAnimatorParameterNotify`; `EvtSetAttackTargetInfo`,
    `EffigyChallengeDungeonResultInfo`, `TeamChainSettleInfo`, `CrystalLinkDungeonSettleInfo`
    (`kill_elite_monster_num` 6 the last uint32), `RoguelikeDungeonSettleInfo`,
    `InstableSprayDungeonSettleInfo`, `FungusFighterV2SettleInfo`, `DiversityBattleSettleInfo`,
    `SummerTimeV2DungeonSettleInfo` (virtualized parser), `DungeonSettleExhibitionInfo` and
    `ExhibitionDisplayInfo` (`detail_param` 3 the last), `EvtAnimatorParameterInfo` and
    `AnimatorParameterValueInfoPair`.
  - Checked by their parsers, single fields or one field per type (19, plus 7 nested types):
    `ExitFishingRsp`, `ExecuteGadgetLuaRsp`, `EvtRushMoveNotify`,
    `EvtLocalGadgetOwnerLeaveSceneNotify` (the owner lifes at 2 read packed or not),
    `EvtFaceToDirNotify`, `EvtEntityRenderersChangedNotify`, `EvtBulletMoveNotify`,
    `EvtBulletDeactiveNotify`, `EvtAvatarUpdateFocusNotify`, `EvtAvatarSitDownNotify`,
    `EvtAvatarLockChairRsp`, `EvtAvatarExitFocusNotify`, `EvtAnimatorStateChangedNotify`,
    `EntityPropNotify`, `EnterFishingRsp`, `DungeonWayPointNotify`, `DungeonWayPointActivateRsp`,
    `DungeonSlipRevivePointActivateRsp`, `DungeonShowReminderNotify`, `DungeonRestartResultNotify`,
    `DungeonRestartInviteReplyNotify`, `DungeonReviseLevelNotify`'s `dungeon_id` 8,
    `DungeonPlayerDieRsp`; `EvtFaceToDirInfo`, `ParamList`, `TrialAvatarFirstPassDungeonNotify`,
    `WindFieldDungeonSettleInfo`, `ThemeParkParkourSettleInfo`, `ThemeParkTriathlonSettleInfo`
    and `EntityRendererChangedInfo`.
  - Shared types at base's numbering, as earlier passes read them: `Vector`, `ItemParam`,
    `ProfilePicture`, `OnlinePlayerInfo`, `PropValue` and `AbilityIdentifier`.
  - Rest on the dump's labels: `AttackResult`'s unpinned uint32s `defense_id` 4, `attack_count`
    905, `attack_timestamp_ms` 1075 and `critical_rand` 1564 and its bool `is_crit` 7 (the hit
    reader was not followed), and `PacmanSettleInfo`'s `coin_num` 1 and `killed_monster_num` 2,
    which the server never fills.
  - Left unmapped, the server fills them, no reader settles which is which:
    `DungeonReviseLevelNotify`'s uint32s at 3 and 12, base's `revise_level` and `scene_level`.
    The handler (0x153A266A0) stores 8 in the map module at 0x2F4, 12 at 0x2A0 and 3 at 0x2B4;
    the two getters (0x153A537A0, 0x153A29C80) have no direct caller, so their readers are
    inlined and were not found. The 7.0 class numbers them `scene_level` 12 and `revise_level` 4
    (its handler stores 4 at 0x2B4 and 12 at 0x298), which points at `revise_level` 3 and
    `scene_level` 12 but does not pin them. So a 7.2 client gets the revise notify with only the
    dungeon id (client recovery).
  - Left unmapped, none filled by the server: `DungeonSettleNotify`'s list at 8 and the oneof
    members base lacks or leaves unmapped (channeller slab loop 663, saurus 24, mvm2 257 and the
    other 7.x settle infos), `StrengthenPointData` 1 and 4, `EffigyChallengeV2SettleInfo` 1 to 6,
    `RoguelikeDungeonSettleInfo` 4 to 7 and `RoguelikeSettleCoinInfo` 1 to 3,
    `CrystalLinkDungeonSettleInfo` 5 and 7, `FungusFighterV2SettleInfo` 2, 3 and 5,
    `WindFieldDungeonSettleInfo` 1 and 2, `ExecuteGroupTriggerRsp`'s int list 4 and string 14,
    `EnterFishingRsp` 6 and 12 in the class table only, `EvtBulletMoveNotify` 14,
    `EvtAvatarLockChairRsp` 11, `EvtAvatarEnterFocusNotify` 6, 8, 9 and 15,
    `EvtAnimatorStateChangedInfo`'s ten 7.2 members, `AttackResult`'s 14 and `HitCollision` 2.
  - `ForceDragBackTransferNotify` (29057), outside the batch: v72 mapped none of the twelve
    members the 7.2 writer (0x14C8BBAA0) emits, so the server read the client's drag-back request
    empty. The `ForceDragAvatarNotify` handler (0x14AA4CF30) builds it from the notify, eleven
    members copied (the Vector is not) and every member under the notify member's obfuscated
    name: `motion_info` 12 (MotionInfo at 0x18), `delta_time_ms` 10 (u64 at 0x58),
    `is_first_valid` 13 (bool at 0x50), `last_move_time_ms` 7 (u64 at 0x30), `scene_time` 4 and
    `entity_id` 5 (uint32s at 0x4C and 0x48), and the notify's six unmapped members as base
    placeholders: string 2, Vector 8, bool 9, double 6, int32 3, float 15. Base gains the twelve
    fields, laid out as `ForceDragAvatarNotify`'s (the 11-26 (09:33:49) entry kept it empty); the
    server's handler still reads none of them. Overrides, the v72 lines (matching a fresh
    generator run) and golden test
    `v72_force_drag_back_transfer_notify_carries_the_drag_notify_fields_at_the_writer_tags`, seen
    failing first (PRO-309).
  - Next pass, from `DungeonPlayerDieNotify` down: `DungeonInterruptChallengeRsp`,
    `DungeonEntryToBeExploreNotify`, `DungeonDieOptionRsp`, `DungeonDataNotify`, the challenge
    begin and finish notifies, the candidate team replies and notifies, `DropItemRsp`, the draft
    replies and on through the rest of the alphabet.
- [11-28-2026] (02:25:50) `fix/proto-v72-field-audit-batch-20`, PRO-148's batch 20, the long tail:
  the next 40 server-sent messages the server can send that a 7.2 client session's server log
  never shows, in reverse name order from `DungeonPlayerDieNotify`, where batch 19 stopped, to
  `BlossomChestCreateNotify`, plus the nested types they carry, all from static analysis of the
  7.2 client by batch 8's method. Skipped as read by earlier passes (54): `DungeonEntryInfoRsp`,
  `DropHintNotify`, the seven draft notifies and replies, `DoSetPlayerBornDataNotify`,
  `DoGachaRsp`, the team, mail and friend deletes, `DealAddFriendRsp`, the three daily task
  notifies and replies, the three cutscene notifies, the coop, cook and combine notifies and
  replies, `CombatInvocationsNotify`, `CloseCommonTipsNotify`, the client script, reconnect,
  collector and ability notifies, `CityReputationLevelupNotify`, `ChooseCurAvatarTeamRsp`,
  `CheckAddItemExceedLimitNotify`, `ChapterStateNotify`, the six `Change*` replies and notifies,
  `CardProductRewardNotify`, `CanUseSkillNotify`, the three `Cancel*` replies and notifies,
  `CalcWeaponUpgradeReturnItemsRsp`, `BuyResinRsp`, `BuyGoodsRsp` and `BonusActivityInfoRsp`;
  skipped as client-sent (their classes have a writer and no reader):
  `ClientRemoveCombatEndModifierNotify` and `ClientLockGameTimeNotify`.
  - No wrong number or type: every mapped field sits at the tag, wire type and field type the
    parser and the field table give, and no shared instance name pairs with a different v72
    field, so no override, proto line or golden test changes for the batch.
  - Checked by their readers (1): `DungeonPlayerDieNotify`. The handler (0x148A4BE20) takes the
    die type at 10 and the dungeon id at 7; the death info copy (0x14BF748A0) stores the die type,
    the monster case of the oneof, the ability string at 15 and the uint32s at 2 and 12; the
    three revive dialogs (0x152FF6FB0, 0x1477626A0, 0x152CB9CD0) keep 1 beside the dungeon id and
    count down from the dungeon config, not from the notify. 2 and 12 carry the names of
    `WorldPlayerDieNotify`'s unmapped 15 and 10, the killer details both notifies share, so
    `wait_time` 11 is the dungeon notify's own uint32 by elimination (AstaPS labels it so too);
    `revive_count` 1 by `DungeonDieOptionRsp`'s name, `murderer_entity_id` 4 pinned.
  - Already client-pinned, the parser agrees (2): `DestroyMaterialRsp`,
    `CheckArenaChallengeLevelRsp`.
  - Settled by name and elimination, no change (10, plus 6 nested types):
    `DungeonInterruptChallengeRsp` (all three uint32s by name), `DungeonEntryToBeExploreNotify`
    (`scene_id` 4 and `dungeon_entry_config_id` 15 by name, `dungeon_entry_scene_point_id` 6),
    `DungeonChallengeFinishNotify` (`challenge_index` 4 and `time_cost` 13 by name; bools 8 and
    10 by name), `DungeonChallengeBeginNotify` (`father_index` 14 the last uint32; both lists by
    name), `DungeonCandidateTeamInviteNotify` (14 pinned), `DungeonCandidateTeamInfoNotify`,
    `CreateVehicleRsp` (`vehicle_id` 1 by `CreateVehicleReq`'s name), `ClientSetGameTimeRsp`
    (`game_time` 4 by `PlayerGameTimeNotify`'s name, `client_game_time` 15),
    `ChallengeDataNotify`, `BlossomChestCreateNotify`; `PotionDungeonResultInfo`,
    `EffigyChallengeDungeonResultInfo`, `ChallengeBrief`, `BlossomChestInfo`
    (`blossom_refresh_type` 5 the last uint32), `CustomDungeonResultInfo`'s uint32s and
    `ChallengeRecord` (`challenge_id` 9 and `challenge_index` 11 by name).
  - Checked by their parsers, single fields or one field per type (27, plus 4 nested types):
    `DungeonDieOptionRsp` (virtualized parser; the field table holds one field per type),
    `DungeonDataNotify`, the candidate team set ready, set changing avatar, reply invite, refuse,
    player leave, leave, kick, invite, dismiss, create and change avatar replies and notifies,
    `DropItemRsp`, `DraftGuestReplyTwiceConfirmRsp`, `DraftGuestReplyInviteRsp`,
    `DailyAttendanceTakeRewardRsp`, `CoopPointUpdateNotify`, `CompoundUnlockNotify`,
    `CommonPlayerTipsNotify`, `ClientAbilitiesInitFinishCombineNotify`,
    `ChangeWorldToSingleModeRsp`, `ChallengeRecordNotify`, `CataLogNewFinishedGlobalWatcherNotify`,
    `BuyBattlePassLevelRsp`, `BossChestActivateNotify`, `BlossomChestInfoNotify`;
    `DungeonCandidateTeamAvatar`, `UgcDungeonCandidateTeamAvatarInfo`, `EntityAbilityInvokeEntry`
    and `CataLogGlobalWatcherFinishedData`.
  - Shared types at base's numbering, as earlier passes read them: `AvatarInfo` and its nested
    types, `ItemParam`, `CoopPoint`, `AbilityInvokeEntry` and `AbilityInvokeEntryHead`.
  - Rest on AstaPS's labels, the server fills them: `DungeonChallengeFinishNotify`'s
    `challenge_record_type` 5 against `current_value` 14 (the dump leaves both obfuscated; the
    finish handler, 0x148B628B0, keys 14 by the challenge index at 4 in a uint32 map beside the
    finish type at 7 and never reads 5), and `ChallengeRecord`'s 7 and 12, which follow them by
    the shared name.
  - Rest on the dump's labels, none filled by the server: `CustomDungeonResultInfo`'s bools
    `is_stored` 2, `is_liked` 3 and `is_arrive_finish` 7.
  - Left unmapped, none filled by the server: `DungeonPlayerDieNotify` 2, 12 and 15 (base's
    `unknown_1` and `unknown_2` placeholders), `StrengthenPointData` 1 and 4,
    `DungeonChallengeFinishNotify`'s channeller slab loop case 990, `DungeonDataNotify`'s 7.x
    oneof members, `DungeonCandidateTeamInfoNotify`'s ugc team case 1595,
    `UgcDungeonCandidateTeamAvatarInfo` 4, `DailyAttendanceTakeRewardRsp` 9 and
    `ClientSetGameTimeRsp`'s map at 5.
  - Seen in a nested shared type, outside the batch: the 7.2 client types
    `AbilityInvokeEntryHead`'s 15 as the modifier source enum (`NORMAL` 0, `SERVER_BUFF` 1,
    `SERVER` 2) that `AbilityAppliedModifier` 16 and `AbilityIdentifier` 1 carry, while base keeps
    the head's `is_serverbuff_modifier` a bool. The number is right and 0 and 1 survive, but a
    forwarded head the client sends with 2 decodes as true and is re-encoded as 1.
  - Next pass, from `BattlePassSetRewardPlanRsp` down: `BatchGetGameplayRecommendationRsp`,
    `BartenderCompleteOrderRsp`, the flycloak, skill info, rename, extra level, Escoffier cook and
    trace effect avatar replies and notifies, `AnchorPointOpRsp`, `AddRandTaskInfoNotify` and the
    activity watcher batch, score reward, sale and coin replies and notifies, which end the
    alphabet; `AnimatorForceSetAirMoveNotify` and `ActivityPlayOpenAnimNotify` are client-sent.
- [11-28-2026] (03:00:08) `fix/proto-v72-field-audit-batch-21`, PRO-148's batch 21, the long
  tail's end: the last 17 server-sent messages the server can send that a 7.2 client session's
  server log never shows, in reverse name order from `BattlePassSetRewardPlanRsp`, where batch 20
  stopped, to `ActivityCoinInfoNotify`, plus the nested types they carry, all from static
  analysis of the 7.2 client by batch 8's method. Skipped as read by earlier passes (62): the
  battle pass mission, schedule and buy notifies, `BatchBuyGoodsRsp`, the three bargain replies
  and notifies, `BackMyWorldRsp`, 32 avatar replies and notifies (upgrade, talent, team, skill,
  satiation, prop, promote, life state, gain, follow route, fight prop, fetter, expedition, equip,
  die animation, delete, weapon skin, trace effect, costume and add),
  `AssociateInferenceWordRsp`, the ask add friend reply and notify, `AnchorPointDataNotify`,
  `AllWidgetBackgroundActiveStateNotify`, `AdjustWorldLevelRsp`, the no gacha avatar card,
  friend, blacklist, backup team and Aranara collection replies and notifies,
  `ActivityTakeWatcherRewardRsp`, `ActivitySelectAvatarCardRsp`, `ActivityInfoNotify`,
  `ActivityCondStateChangeNotify`, `ActivityBannerClearRsp`, `AcceptCityReputationRequestRsp` and
  the four ability notifies; skipped as client-sent (their classes have a writer and no reader):
  `AnimatorForceSetAirMoveNotify` and `ActivityPlayOpenAnimNotify`. This ends the never-logged
  list.
  - No wrong number or type in the batch: every mapped field sits at the tag, wire type and field
    type the parser and the field table give, and no shared instance name pairs with a different
    v72 field.
  - Fixed, golden test seen failing first (q277, the head 15 batch 20 found):
    `AbilityInvokeEntryHead.is_serverbuff_modifier` becomes base's `ModifierSource` enum
    (`NORMAL` 0, `SERVER_BUFF` 1, `SERVER` 2) at base number 8, with 5 reserved since the lock
    refuses a type change in place; v72 keeps it at 15 and `names.toml` pairs the enum with the
    7.2 enum `NALBPNMLHMD`. A forwarded head the client sends with `SERVER` went out as 1 and now
    goes out as 2. Official 3.4 has only the bool, and world-ability's `modifier_key` takes every
    source but `NORMAL` as the server buff space, as the bool read did (044's 11-28 entry).
    Golden test `v72_invoke_head_forwards_the_server_modifier_source_at_15_unchanged`.
  - Already client-pinned, the parser agrees (5): `BattlePassSetRewardPlanRsp`,
    `AvatarExtraLevelUpgradeRsp`, `AvatarChangeTraceEffectNotify`, `AnchorPointOpRsp`,
    `ActivityTakeWatcherRewardBatchRsp`.
  - Checked by its parser's jump table (1): `ActivityTakeScoreRewardRsp`. The parser
    (0x148A7F1D0) dispatches on the tag rotated right by 4 through the table at 0x148A7F30C: 4
    into the uint32 at 0x18, 8 into the uint32 at 0x1C and 10 into the int32 at 0x20;
    `activity_id` 4 by name (as `ActivityBannerClearRsp`'s 7 and 15 more), `reward_config_id` 8 as
    the request's 4.
  - Settled by name and elimination, no change (2, plus 3 nested types):
    `BatchGetGameplayRecommendationRsp` (`reason` 8 and `avatar_id` 12 by name, `source_page` 7 the
    last uint32, as `overrides.json` has them from the dump), `ActivityCoinInfoNotify`
    (`schedule_id` 6 and `activity_id` 9 by name); `GetGameplayRecommendationRsp` (`type` 3 as the
    request's 6, `avatar_id` 9 by name; its seven member oneof sits at the case enum's numbers,
    `SkillResponse` 128 to `WeaponResponse` 1872), `GameplayRecommendationElementReliquaryResponse`
    (`equip_type` 3 and `element_type` 7 by name) and `AvatarSkillInfo` (`max_charge_count` 3 as
    `AvatarSkillMaxChargeCountNotify`'s 12, `pass_cd_time` 1, as the 11-24 entry's golden test
    pins).
  - Checked by their parsers, single fields or one field per type (9, plus 7 nested types):
    `BartenderCompleteOrderRsp`, `AvatarWearFlycloakRsp` (`avatar_guid_list` 9 by name, the other
    uint64 list at 14 unmapped), `AvatarSkillInfoNotify`, `AvatarRenameInfoNotify`,
    `AvatarGainFlycloakNotify`, `AvatarFlycloakChangeNotify`, `AvatarEscoffierSkillCookRsp`,
    `AddRandTaskInfoNotify`, `ActivitySaleChangeNotify`; `AvatarRenameInfo` and the gameplay
    recommendation skill, reliquary, reliquary set, element reliquary set, element weapon and
    weapon responses and main prop data.
  - Shared types at base's numbering, as earlier passes read them: `SceneEntityInfo` (the trace
    effect notify's) and `ItemParam`.
  - Base fields with no 7.2 counterpart, filled by the server: `AvatarWearFlycloakRsp.avatar_guid`
    and `AvatarFlycloakChangeNotify.avatar_guid`; the server fills `avatar_guid_list` beside each,
    which v72 maps at 9 and 13, so the 7.2 client still gets the guid.
  - Left unmapped, none filled by the server: `BattlePassSetRewardPlanRsp`'s bools 12 and 15,
    `BartenderCompleteOrderRsp` 2, 3, 8, 10 and 13 (the reply is a stub with only its retcode),
    `AvatarWearFlycloakRsp` 14, `AvatarEscoffierSkillCookRsp` 8 and 11 (base's
    `finished_weekly_cook_num` and `last_refresh_time`, which the server leaves 0),
    `GameplayRecommendationReliquaryResponse` 7 and 12,
    `GameplayRecommendationElementReliquaryResponse` 9 and 13,
    `GameplayRecommendationReliquaryMainPropData` 4, 5, 6 and 14 and
    `GameplayRecommendationWeaponData` 11, 13 and 15.
  - Seen outside the batch, then fixed on `fix/proto-v72-modifier-source-rest`:
    `AbilityAppliedModifier` 16, `AbilityAttachedModifier` 6, `AbilityMixinRecoverInfo` 10 and
    `AbilityIdentifier` 1 carry the same enum; their 7.2 parsers (0x1503F77B0, 0x1473DE940,
    0x150152930 and 0x1506782F0) read each through the enum reader into a full int, where their
    bools are cut to a byte. Base types each as `ModifierSource` at a new number (14, 6, 8 and 7)
    with the bool's (13, 4, 5 and 3) reserved, and the enum moves to `define_base.proto`, which
    `cmd_ability.proto` imports. v65, v66 and v70 type their three `define_base` fields as the enum
    at their own numbers, since the version build refuses a field whose type differs from base.
    A `SERVER` there went out as 1 and now goes out as 2. World-ability reads every source but
    `NORMAL` as the server buff space and writes `SERVER_BUFF` for a server buff modifier (044's
    11-28 entry). Golden tests
    `v72_applied_modifier_forwards_the_server_modifier_source_at_16_unchanged`,
    `v72_attached_modifier_forwards_the_server_modifier_source_at_6_unchanged`,
    `v72_mixin_recover_info_forwards_the_server_modifier_source_at_10_unchanged` and
    `v72_ability_identifier_forwards_the_server_modifier_source_at_1_unchanged`; with the base
    types changed and v72 not yet regenerated, the v72 build refused the four bools.
  - Next pass: none of the never-logged list is left; the less-sent messages and the groups
    PRO-148's partial line names stay paired by name only.
- [11-28-2026] (02:35:37) `feat/feature-role-combat-round-2` (plan 082): the generator's
  `--check` was stale on protocol main, since `RoleCombatAvatarPick` was committed as a oneof the
  generator writes as three plain fields. The v72 file now holds the plain fields (same wire; base
  keeps the oneof), and `RoleCombatActResult` maps `difficulty_id` at 7 from its 7.2 parser, as
  the generator leaves out a message with no mapped field. `--check` passes again.
- [11-28-2026] (04:08:24) `fix/proto-v72-dump-update-drift`, the generator against the 11-28
  update of the maintainer-supplied 7.2 version dump:
  - The update drops nine names from the dump's name list (`GCGSkillPreviewNotify`,
    `MirrorAvatarDataUpdateNotify`, `AvatarEscoffierSkillCookReq`, `BattlePassSetRewardPlanReq`,
    `HomeAvatarSummonEventReq`, both `GetParentQuestVideoKey` messages and both
    `TribalChapter` notifies), and its sorted tree loses 14 messages and 17 nested types: those
    nine, plus the Escoffier cook reply and data notify, the battle pass reward plan reply and
    both daily attendance messages, which it still names but no longer sorts. Nothing else
    changed: the sorted tree only lost lines, and `cmdids.json` is the same.
  - The run stopped at the 12 `overrides.json` entries that renamed `GCGSkillPreviewInfo` and the
    other preview types onto dump classes the tree no longer holds. They are removed: every field
    of those types already has its own client override, so the preview types come out the same.
  - `MirrorAvatarDataUpdateNotify` was paired by its dump name only and would have lost 922 and
    `avatar_list` 15. Both are client overrides now: the only cmd id getter returning 922
    (0x14F8D8710) belongs to a class whose static constructor (0x14F8D8650) builds a tag 122 codec
    on the parser `AvatarDataNotify`'s `avatar_list` codec (tag 50) also uses. The golden test
    `v72_mirror_avatar_data_update_notify_carries_the_avatars_at_15` failed on a tree regenerated
    without them.
  - Every other lost message was already pinned by overrides, so the regenerated `v72/proto` is
    byte for byte the committed tree: no v72 message changes number or type. `--check` passes on
    the updated dump and on the copy before the update.
  - Not paired: `MCKIIABGCGA`, the 7.2 class with the `ModifierSource` enum at 2,
    `ModifierAction` 1, the parent ability name 3 and override 4, `modifier_local_id` 5,
    `instanced_ability_id` 6, `instanced_modifier_id` 7, a uint32 at 8 and a motion message at
    9. It is held only by 7.2 command 4788 (slot info, an add, delete, modify and shield
    durability change action), which base and official 3.4 lack, and no base message has that
    shape (`AbilityMetaModifierChange` is already paired with its own 7.2 class). The dump's
    sorted tree leaves it out, so pairing it would also take overrides for each field.
- [11-28-2026] (04:26:19) `fix/proto-v72-drag-back-and-revise-level`, static analysis of the 7.2
  client.
  - `DungeonReviseLevelNotify` (7864): `revise_level` 3 and `scene_level` 12, which the 11-28
    (01:55:30) entry left unmapped. The handler (0x153A266A0) stores 8 in the map module (0x2F4),
    12 at 0x2A0 and 3 at 0x2B4. Two level readers take 0x2B4 inline, reaching the module through
    its global slot (`qword_14586B480` + 0xA400): 0x14D646260 returns it as the level, run through
    one more step for one entity kind, and 0x15201A5E0 turns it into a float level on an entity,
    each only while the module's current dungeon (0x2B8) equals the notify's (0x2F4). 0x2B4 is
    where the 7.0 handler stores `revise_level` 4, so 3 is `revise_level`; 12 is `scene_level`
    by elimination, 7.0's number for it at the module slot before it (0x298 there), with no
    reader found. The server already fills both, so a 7.2 client now gets the revise. Overrides,
    the v72 lines and golden test
    `v72_dungeon_revise_level_notify_carries_the_revise_level_at_3_and_the_scene_level_at_12`,
    seen failing first (PRO-310; DUN-90's check unticked, the bytes changed).
  - `ForceDragBackTransferNotify` (29057): already mapped (PRO-309). Official 3.4's message is
    empty and `onForceDragBackTransferNotify` reads none of it: it needs the current scene, one of
    the two drag config flags, a set drag-back position, then begins `ENTER_GOTO`, `VISION_MEET`,
    `ENTER_REASON_FORCE_DRAG_BACK` to that position with the current avatar's rotation.
    `on_force_drag_back_transfer` does the same and reads none of the now filled fields, so no
    change.
  - The v72 lines match a fresh run: `--check` passes on the protocol's main once its updated
    dump fix is in.
- [11-28-2026] (06:26:28) `fix/proto-v72-field-audit-batch-22`, PRO-148's batch 22: the fields the
  server fills but whose 7.2 number was unmapped, so they never reached the client, from static
  analysis of the 7.2 client. Targets: the ones PRO-148's partial line named, plus a grep of these
  notes for every other "unmapped, the server fills" field.
  - Fixed, golden test seen failing first: `CityReputationInfo.total_accept_request_num` at 11
    (`GetCityReputationInfoRsp` 21262 carries the info at 12). The accept gate (0x14EBA6810), which
    the check before the 2948 send (0x14EBA6D70) and 0x14E3CC730 call, sums the stored info's
    uint32s at 0x54 (11) and 0x4C (2) and refuses with the limit hint once the sum reaches the daily
    limit (config 5011, default 3), the check official 3.4 makes on `total_accept_request_num`, the
    player's accepted requests over every city. 11 carries the obfuscated name of
    `TribalReputationInfo`'s top-level uint32 at 15 and of the city reply 20272's 1, 2 the name of a
    uint32 beside `is_open` inside the tribe's member at 213, so 11 is the count both infos share
    and 2 the newer tribe-side count. The server fills only the one, so the gate's sum is the same
    at either number. Golden test
    `v72_city_reputation_info_carries_the_accepted_request_count_at_11`; FEA-306's check.
  - Already mapped, no change: `CoopChapter`'s `lock_reason_list` 11 and its end counts
    (`finished_end_count` 15, `total_end_count` 8), settled by their page readers on 11-27
    (`fix/proto-v72-field-recovery-batch-445`); the partial line was stale.
  - Narrowed, left unmapped: `BargainSnapshot`'s `price_low_limit` and `expected_price` against
    7.2's 7 and 9. Two of the three bargain record builders (0x1485225B0, 0x148522C70; the third,
    0x148522FA0, copies all four at once) store, in order, the bargain id at 0x20, the mood at 0x1C,
    9 at 0x18, 7 at 0x24 and the config, then the config's second expected value at 0x28. That is
    the 2.8 client's record constructor order (`bargainId`, `curMood`, `expectPrice`,
    `priceLowLimit`, `config`), which points at 9 `expected_price` and 7 `price_low_limit`, but a
    store order is not a reader. The only reader found is the client quest conditions 35 to 37
    (`QUEST_COND_BARGAIN_ITEM_GT`, `EQ`, `LT`, 0x1485F5340), which compare the player's count of the
    bargain item with 7; official 3.4's server-side counterpart,
    `QUEST_CONTENT_ITEM_LESS_THAN_BARGAIN`, uses the config's second expected value instead, so it
    does not tell which field 7 is. Nothing reads 9.
  - Left unmapped, no reader settles which is which: `SceneGalleryCoinCollectInfo`'s 1 and 2. The
    module's struct (0x2DC, filled by the apply 0x151F3E380 and the start 0x151F60CB0) has one
    getter (0x151F61290), reached only through the method table, so the coin HUD reads it from
    script. 7.2's coin collect settle class (`level_id` 1, `is_new_record` 5) carries both names,
    the info's 1 at its 4 and the info's 2 at its 2, so a reader of the settle would settle both.
  - Left unmapped, as batch 4 of the client recovery left them: `SceneGalleryEffigyChallengeV2Info`
    3 and 4. The apply (0x151F44DB0) copies 1 to 5 into the module in field order and raises UI
    event 1486; 3 and 4 fill the kills text as {0} and {1}, but its template,
    `UI_ACTIVITY_EFFIGY_CHALLENGE_KILL_MONSTER`, is in no text map at hand.
    `SceneGalleryTeamChainInfo` carries the same two names at 3 and 4 (apply 0x151F4A660, UI event
    1552), so its reader would settle both.
  - Seen in the grep, left as their own items: `InvestigationMonsterInfo.is_area_locked` (the 11-27
    narrowing), `GCGGameBriefData`'s `game_uid` and `verify_code` and the skill result fields
    (PRO-143); the others the notes list as filled and unmapped were mapped since
    (`TowerMonthlyCombatRecord`'s pairs, `MainCoop`'s var maps, `DungeonReviseLevelNotify`).
  - `--check` passes; bun tests pass.

- [11-28-2026] (04:40:25) `fix/proto-v72-investigation-monster-fields` (069, FEA-153):
  `InvestigationMonsterInfo`'s uint32s at 2, 13 and 14 mapped from the client, which settles
  three of the unmapped five above. The Enemies page fill (0x14B931880) copies 13 (0x30), 2
  (0x40), 11 (0x44) and 14 (0x4C) into its 96-byte record and not 8 (0x50); the list builder
  (0x14B9324A0) wraps each record whole. The detail fill (0x14B94E630) shows the boss chest line
  only while 14 is 1 to 99, formatted from `14 - 2` and 14, so 14 is `max_boss_chest_num` and 2
  `boss_chest_num` (official's weekly takes). The list cell (0x14B96BA30) and the detail fill
  hand 13 to the respawn countdown with `next_refresh_time` as its end; the countdown tick
  (0x14FFB5030) runs only while that value is nonzero, which official's `refresh_interval` is for
  every group with a policy, so 13 is `refresh_interval` (agent reading: AstaPS names 13
  `next_boss_chest_refresh_time` and 11 `refresh_interval`). 11 and 8 stay unmapped (no reader
  of 11 located), as do the bools 3 and 4. Golden tests
  `v72_investigation_monster_info_carries_the_boss_chest_takes_at_2`,
  `v72_investigation_monster_info_carries_the_refresh_interval_at_13` and
  `v72_investigation_monster_info_carries_the_boss_chest_max_at_14`, seen failing first. The
  generator's `--check` passes on the current dump with the three overrides.
- [11-28-2026] (06:54:57) `fix/proto-v72-field-audit-batch-23`, PRO-148's batch 23: the fields
  batch 22 left unmapped, read through the sibling messages that share their names, by static
  analysis of the 7.2 client. Nothing was settled, so no override, v72 line or golden test changes;
  the server's fills stay off the wire as before.
  - `SceneGalleryCoinCollectInfo` 1 and 2, left unmapped. The settle class that shares both names
    (`level_id` 1, `is_new_record` 5, the info's 1 at its 4 and 2 at its 2) has no cmd id in the
    maintainer-supplied 7.2 version dump, and no command there carries 7.1's settle cmd id 27228
    (AstaPS lists the 7.2 one as unknown), so the 7.2 client receives no coin collect settle
    and no reader of it exists. The info's apply (0x151F3E380) stores 2 then 1 at 0x2DC and 0x2E0
    and raises UI event 1528 (7.1's `CoinCollectGalleryInfoUpdate` shifted by the six events 7.2
    adds before it); the start (0x151F60CB0) puts two start values beside them, and the one getter
    (0x151F61290) hands all 16 bytes to script, so the HUD that reads them is not native code.
  - `SceneGalleryEffigyChallengeV2Info` 3 and 4, left unmapped. `SceneGalleryTeamChainInfo`'s
    apply (0x151F4A660) stores the team chain info's 2, 3, 4, 1 and 5 at 0x2EC to 0x2FC and raises
    UI event 1552 (7.1's `UpdateTeamChainGalleryNotify`); the 7.1 client has no native in-level team
    chain page (its team chain `Mono*` types are the entry, level, detail, exchange and selection
    pages). The effigy apply (0x151F44DB0) stores 1 to 5 in field order, which is not base's order
    (2 is `t_remain_use_time`), so the team chain module's order says nothing about 3 and 4. The
    kills text both pages fill as {0} and {1} keeps its template key out of every text map at hand.
    Server-only data of one effigy or team chain run would settle both.
  - `BargainSnapshot` 7 and 9, left unmapped. Every caller of the bargain module's record lookup
    (0x1485242D0) was read: the dialog setup (0x14834C3B0) reads the mood at 0x1C and the config's
    derived value at 0x28 for the slider, the offer reply (0x148522870), the result step
    (0x1485249F0) and the page opener (0x148524560, reached from 0x150F0C1D0, 0x153E52A00 and
    0x153EA7CE0) read only the mood and the config, and 0x153EA76E0 only tests the record exists.
    None reads 9 (0x18) and only the quest conditions 35 to 37 read 7 (0x24), as batch 22 found.
    7.1's `MonoBargainDialog` has `_minPrice`, `_maxPrice` and `_expectedPrice` texts; the 7.2
    setup fills the dialog from the config and the 0x28 value. Starlight-Protocol's 6.5 names them
    (`price_low_limit` 12, `expected_price` 8), but neither 7.2 name (7 `HBKADCBMOCK`, 9
    `AMCMGAAIJJE`) appears in the 6.5, 6.6 or 7.0 name tables, whose names change every version,
    and AstaPS sets its two 7.0 names with no reader behind the choice. Official 3.4 sets
    `price_low_limit` to `expected_price` minus the config's space, so server-only data where the
    two differ would settle both.
  - PRO-148's partial line no longer says `AbilityAppliedModifier` 16, `AbilityAttachedModifier`
    6, `AbilityMixinRecoverInfo` 10 and `AbilityIdentifier` 1 stay bools: protocol main types all
    four as `ModifierSource` (`fix/proto-v72-modifier-source-rest`, in the batch 21 entry).
- [11-28-2026] (09:00:27) Coverage sweep of the 16 open items against main
  (`docs/plan-sweep-077-070-009-072-066-050`). No GAP, so no code changed.
  - DONE in part, the "Base gap lists" item: `PlayerLoginRsp.is_new_player` (15) and
    `PlayerEyePointStateNotify.region_entity_id` (15) were mapped on 11-27, with golden tests
    `v72_player_login_rsp_carries_the_new_player_at_15_and_the_ability_hash_switch_at_2` and
    `v72_eye_point_state_notify_keys_the_region_by_its_entity_at_15`; the item now names only the
    eye point's config and group ids.
  - BLOCKED, kept open, client recovery: the M1 gap task (the eye point pair, unread by the 7.2
    client, and `GetPlayerTokenRsp`'s white list and watchdog bools among 74, 646 and 1352; PRO-13,
    PLT-92).
  - STALE, the 13 `**In-game:**` items of the Tests list: copies of the checks
    `docs/CATALOGUE.md` holds under PRO-15 to PRO-56, where their state lives (most are ticked
    there; PRO-37's is blocked on whether the 7.2 client still sends `MonsterAlertChangeNotify`).
    None was run in this task. The run task stays open and points at PRO-15.
- [11-28-2026] (09:05:32) `feat/proto-v72-map-layer-and-time-lock` (059): `MapLayerInfo` and the
  game time locked quest pair, by static analysis of the 7.2 client.
  - Base: `MapLayerInfo` (`unlock_map_layer_group_list` 1, `unlock_map_layer_list` 2), carried as
    `SceneDataNotify.map_layer_info` 3 and `PlayerWorldSceneInfo.map_layer_info` 4;
    `GetGameTimeLockedQuestListReq` gets the stable command 1893. Lock blessed.
  - `MapLayerInfo` is `ABJMLEPLFJG`. Its parser (0x14BCFF4D0) reads tag 8/10 into the list at
    0x18 and tag 56/58 into the one at 0x28; the group apply (0x152914190) checks group ids
    against 0x28 and layer ids against 0x18, so layers are 1 and groups 7, the reverse of AstaPS.
    Field 6 (0x20) is never read and stays unmapped. `SceneDataNotify` (3377) carries it at 6
    (`KFIJNBDGBAH`, parser 0x14B2AB640, tag 50), applied by 0x14AA4F680 to the current scene;
    `PlayerWorldSceneInfo` at 9 (same name), applied by 0x153A4ED90 to each info's scene. Both go
    through the map layer manager's apply (0x14FCE3DE0), which skips a missing info.
    `PlayerEnterSceneNotify` also carries one (1964), left unmapped: no server fill.
  - `GetGameTimeLockedQuestListReq` is 23169 (`ALEIHCNCHNL`, cmd id getter 0x148CC2100, no
    fields), sent by 0x1507FCC70 from the Paimon menu clock entry (0x148F49210) when a client
    switch is on. `GetGameTimeLockedQuestListRsp` is 24836 (`FGEMCOAKAHJ`, getter 0x14B0A4720):
    its parser (0x14B0A4550) reads tag 32 into the retcode (4) and tag 56/58 into the list (7).
    The player module's handler (0x1507EE550) raises the event the menu listener (0x148F3DFF0)
    reads: an empty list opens the clock page.
  - `names.toml` names the message and fields, `overrides.json` holds the two cmd ids and the
    response's two fields (`source` client). Golden tests, each seen failing first:
    `v72_player_world_scene_info_carries_the_map_layer_info_at_9`,
    `v72_scene_data_notify_carries_the_map_layer_info_at_6`,
    `v72_get_game_time_locked_quest_list_req_takes_23169`,
    `v72_get_game_time_locked_quest_list_rsp_takes_24836_with_the_list_at_7`. Generator `--check`
    clean. In-game: PRO-311 and QST-217, not run.
- [11-28-2026] (10:39:35) `feat/proto-v72-map-layer-and-time-lock` (059), review fixes: the map
  layer group unlock, and `MapLayerInfo` in 6.5 and 6.6, by static analysis of the 7.2 client.
  - Base: `UnlockMapLayerGroupReq` (command 1894, `map_layer_group_id` 1) and
    `UnlockMapLayerGroupRsp` (1895, `retcode` 1); `MapLayerInfo.unlock_map_layer_group_list` takes
    the alt `unlocked_layer_group_list`. Lock blessed.
  - `UnlockMapLayerGroupReq` is 27899 (`NIJGOFKKMFC`, cmd id getter 0x151AC87B0); its writer
    (0x151AC8680) emits tag 16 (2) from the uint32 at 0x18. The map layer module's sender
    (0x150414A00) fills it with a group id, called from 0x14FCE6370 when the layer the avatar has
    walked into (the 2 s check at 0x14FCE5810) belongs to a group the client shows locked, just
    before it sends `EnterMapLayerReq` (7526). The same module's only packet handler (0x150414C30)
    takes 5200 and shows the int32 at 0x18 as a retcode when not 0: the dump's 5200 is
    `GENAMBFJDCI`, one int32 at 1 under retcode's obfuscated name, so `UnlockMapLayerGroupRsp` is
    5200 with the retcode at 1. Both in `overrides.json` (`source` client).
  - 6.5 and 6.6 paired `MapLayerInfo` and its carriers by name but none of its fields, so they
    sent an empty info. Their group list is named (`unlocked_layer_group_list`, 6.6 at 9, 6.5's
    `_unlocked_layer_group_list` at 2) and now pairs through the alt; their two other lists are
    obfuscated with nothing to tell the layers apart, so the layers stay unpaired there and are
    not written. 7.0 pairs both by name (layers 10, groups 15) and has no golden.
  - Golden tests, each seen failing first:
    `v72_unlock_map_layer_group_req_takes_27899_with_the_group_at_2`,
    `v72_unlock_map_layer_group_rsp_takes_5200_with_the_retcode_at_1`,
    `v66_map_layer_info_carries_the_groups_at_9_and_drops_the_layers`. Generator `--check`
    clean; the `all-versions` and `runtime-schema` build and the proto tests pass. In-game:
    PRO-312, not run.
- [11-28-2026] (12:12:50) `feat/proto-v72-enter-map-layer` (059): the map layer enter request,
  by static analysis of the 7.2 client.
  - Base: `EnterMapLayerReq` (command 1896, `map_layer_id` 1) and `EnterMapLayerRsp` (1897,
    `retcode` 1). Lock blessed.
  - `EnterMapLayerReq` is 7526 (`FDLCEOAAPBL`, cmd id getter 0x15047D510, `mov ax,1D66h`); its
    writer (0x15047D630) emits tag 24 (3) from the uint32 at 0x18, the class's only field. The
    map layer module's sender (0x150414B10) fills it with the uint32 at 0x3C of the layer the 2 s
    check (0x14FCE5810) found the avatar in, or 0 when it stands in none. The check sends it on
    a layer change (behind a client flag not identified: at 0x14FCE5A97 a call behind a static
    flag can skip both the send and the group unlock check), right after the group unlock check
    (0x14FCE6370), so not only for a locked group. AstaPS names 3 `_map_layer_id`; 6.6 and 7.0
    name their one uint32 `map_layer_id`.
  - `EnterMapLayerRsp` is 8723 (`HMINJEDEIDL`, cmd id getter 0x152D57EB0, `mov ax,2213h`); its
    parser (0x152D58070) takes tag 96 (12, varint) alone into the int32 at 0x18, retcode's
    obfuscated name. The map layer module registers 8723 beside 5200 (0x150414D9C); its packet
    handler (0x150414C30) acts on 5200 alone, so the client accepts the reply and drops it.
  - Official 3.4 has no map layer messages.
  - `overrides.json` holds the two cmd ids and fields, all four with `source` client. Golden
    tests, each seen failing first:
    `v72_enter_map_layer_req_takes_7526_with_the_layer_at_3`,
    `v72_enter_map_layer_rsp_takes_8723_with_the_retcode_at_12`. Generator `--check` clean.
    In-game: PRO-313, not run.
- [11-28-2026] (15:51:18) `feat/feature-home-coop-client-recovery`, section 4 client recovery for
  home and co-op items, from static analysis of the 7.2 client and the 7.0 and 7.1 clients' dumps:
  - Base: `PlayerApplyCreateBlueprintResultNotify` gains command 1901. Lock blessed.
  - Placed: `PlayerApplyCreateBlueprintResultNotify` 1537 (`target_uid` 1, `is_agreed` 3,
    `reason` 7, `target_nickname` 10; HOM-77). The dump's `EFNFFDPJNEP` is the only unmapped
    command of the apply result shape, and its `Reason` has `PLAYER_OFFLINE` (9), which the enter
    home result's lacks. The home module dispatcher (0x151B7F310) routes 1537 to 0x151B74D90,
    which ends the wait the create sender (0x151B72100) starts in another player's realm and,
    when the bool at 0x24 is clear, toasts every refusal: reasons 0, 9, 11 and 12 have their own
    text, any other a generic one (075 "Client recovery"). The v72 `Reason` stops at 9, base's
    values; 7.2 adds 10 to 12.
  - Placed: `HomeBlueprintSlotInfo.is_save_from_other` at 4 (HOM-76), the slot's only unmapped
    field against base's only unmapped field; the slot reader (0x14EBE37B0) turns it into share
    state 2, which the slot row (0x1511220D0) shows without a share code or copy button. The 7.0
    tree of Starlight-Protocol names it `is_copy_need_approval`, unbacked by any client string.
  - Still open, `HideAndSeekSelectAvatarRsp` and `HideAndSeekSetReadyRsp` (WLD-347): the 7.0 and
    7.1 clients name both replies, and both only toast there too (7.0 0x1521CAF70 and
    0x1521C5970), as all eight 7.2 candidates do. Neither the handler order nor the patch slots
    of the 7.0 and 7.1 multistage class carry to 7.2's dispatcher (0x153A07420), which handles a
    smaller set, so nothing in the client tells the candidates apart: server data
    (079 "Hide and seek reply command ids", 051).
  - Still open, `FurnitureMakeHelpReq` (HOM-42, PRO-158): a live trace is written into 075.
  - Golden tests, each seen failing first:
    `v72_player_apply_create_blueprint_result_notify_takes_1537_with_the_uid_at_1`,
    `v72_home_blueprint_slot_info_takes_is_save_from_other_at_4`. Generator `--check` clean.
    In-game: PRO-315, PRO-316, not run (both wait on a prerequisite).
- [11-28-2026] (16:55:09) `feat/feature-home-coop-client-recovery`, review fixes: the 1537
  override's reason says every refusal toasts (0, 9, 11 and 12 with their own text). The create
  page's wait (0x14CB32DB0) ends only on 1537 or its own 10 s run-out; the create reply's 1490
  leaves it running, so every create in another player's realm needs a 1537 (075). The catalogue
  items are renumbered PRO-315 and PRO-316, as PRO-314 is taken. Generator `--check` clean, bun
  tests pass.
- [11-28-2026] (15:50:44) `feat/protocol-field-meaning-recovery`, CHECKLIST section 4's client
  recovery items, by static analysis of the 7.2 client. Where the 7.2 code loads a text whose key
  is only filled in at run time, the 7.1 client's code for the same branch (found by its bytes)
  names the key.
  - Mapped: `InvestigationMonsterInfo.is_area_locked` 3 (FEA-152). The Enemies page fill
    (0x14B931880) copies the bool at 0x4A (3) into its record at 0x45 and 0x49 (4) at 0x44. The
    track button (0x14B96F530) reads 0x45 when the place's scene is not unlocked (0x153A506D0, the
    scene dictionary at the manager's 0x1F8) and shows the "rest of the map locked" hint on true,
    "not discovered" on false (`INVESTIGATION_REST_MAP_LOCKED` and `INVESTIGATION_NOT_DISCOVER`
    in the 7.1 code). Official 3.4 sets the flag to `!isAreaUnlocked` of the group's area, which
    the server already fills. 4 stays unmapped (no reader; Starlight-Protocol's 7.0 names the
    7.0 class's other new bool `is_respawning`). Golden test
    `v72_investigation_monster_info_carries_the_area_lock_at_3`.
  - Mapped: `ChapterStateNotify.need_begin_time` 8 (nested `is_limit` 14, `config_need_begin_time`
    12) and `need_player_level` 11 (nested `config_need_player_level` 7, `is_limit` 11) (PRO-164).
    The 21105 handler (0x153490C80) calls the chapter dialog opener (0x150A91400) for every state
    (state 1: `ChapterNoticeDialog`, state 2 `ChapterBeginDialog`, state 3
    `ChapterCompleteDialog` in the 7.1 code) with the chapter id and the negation of 8's bool.
    The notice dialog (0x14B4750F0, flag stored at 0x234 by 0x14B4756A0) shows the chapter row's
    begin time string only while the flag is clear (`QUEST_DIALOG_DETAIL_TIME_NEED` in the 7.1
    code), and compares the player's level with the row's itself
    (`QUEST_DIALOG_DETAIL_PLAYERLEVEL_NEED`). So 8 is the begin time, 11 the level by
    elimination; 11's bool, when set, opens a second dialog (0x150A942C0). The two nested types
    are paired by field overrides. Golden tests
    `v72_chapter_state_notify_carries_the_begin_time_at_8` and
    `v72_chapter_state_notify_carries_the_player_level_at_11`.
  - Not settled, live trace wanted: `GetCityReputationMapInfoRsp`'s bools 2, 10 and 3 (PRO-97).
    Their getters on the map model (0x14AF96E50 for 0x18, 0x14AF96E70 for 0x19, 0x14AF96E90 for
    0x1A) and the any-of-three check (0x14AF96EB0) are reached only from the method table
    (0x142CB0D60 to 0x142CB0D90), and the 7.1 client's counterparts have no code caller either,
    so the map page reads them from script. Trace: hook the four getters, open the map with the
    server sending only 2 set, then only 10, then only 3, and note which mark each one lights on
    the reputation entry (new request, new bounty, or the third).
  - Not settled, live trace wanted: `ExpeditionActivityDetailInfo` 2 and 6 (PRO-182). The detail
    getter (0x14ED53F10) has no code caller. Trace: with the expedition event open, hook the
    detail getter and read which uint32 the page shows as the current challenge and which as
    the count. The commands stay blocked on the client lacking `ExpeditionStartReq`, so nothing
    is built either way.
  - Not settled: `PlayerEyePointStateNotify` 13 and 14 (PRO-34, WLD-360). The client never reads
    them, so no trace can order them; server-only data of the notify for a region with known config
    and group ids would.
  - Not settled: `GetPlayerTokenRsp`'s white list and watchdog bools among 74, 646 and 1352
    (PLT-92). The reply's handler is virtualized; a trace of it shows nothing a static read could
    not. A live try that sets each bool in turn through the gate's live remap and compares the
    login would only show an effect the 7.2 client may not have.
  - Not settled: the real stop reminder notify (PRO-45, WLD-160) and `SetLimitOptimizationNotify`
    (WLD-365): no new reader beyond the 11-20 entries. `TrialAvatarActivityRewardDetailInfo`'s
    five bools (PRO-308) and the `TribalReputation` fields (FEA-315) were not reached this pass.
- [11-28-2026] (16:45:27) `feat/protocol-field-meaning-recovery` review fixes (PRO-164): the
  second dialog 11's bool opens (0x150A942C0) is not named by a static read. It posts a UI
  request keyed by a text filled in at run time (0x145B3B070; no 7.1 counterpart found), with
  the static id at 0x1458759F4 of the page class that 0x150C42260 builds under the same key.
  The PRO-164 in-game check records what it shows.
- [11-28-2026] (15:45:00) `feat/protocol-minigame-command-ids` (062, FEA-228): the activity
  take-all, by static analysis of the 7.2 client.
  - Base: `ActivityTakeAllScoreRewardReq` gains command 1899. Lock blessed.
  - Of the six unmapped commands holding only `activity_id` (`KIOOMJFADGJ`, as
    `ActivityScheduleInfo` shows), 35729 and 34534 are above 30000, 29681's sender (0x151230970)
    is a network manager method with no code caller, and 5010's sender (0x14ED61DA0) runs from
    confirm callbacks (Summoners' Summit 3400, Lantern Rite type 4402) and from an event page
    that sends it while its activity is not yet open, the shape of official `quickOpen`.
  - `ActivityTakeAllScoreRewardReq` is 7388 (`DDLHOJDAIMK`, cmd id getter 0x14BB81AC0, `mov
    ax,1CDCh`); its writer (0x14BB819A0) emits tag 120 (15) from the uint32 at 0x18. Its one
    sender (0x14ED6B210), an activity module method, is called only by the Film Festival page's
    button (0x14B4778C0, type 4300), and that page class (0x14B477F80) lights the button while a
    score reward row of the activity is reached and not taken, read from the score reward table
    (static 136656) the reply's popup uses.
  - `ActivityTakeAllScoreRewardRsp` is 5544, as AstaPS's opcode table gives: the activity
    dispatcher (0x14ED85190) hands it to 0x14ED75210, which toasts a non-zero int32 at 0x20 or
    passes the repeated uint32 at 0x18 to the reward popup (0x14ED194D0) over the score reward
    table. The dump's `IHAKDFEMPMO` gives `reward_config_list` 10, `retcode` 5 and `activity_id` 3.
  - `GetActivityScheduleReq` and `GetOpActivityInfoReq` stay unmapped: the activity dispatcher's
    3417 case (0x14ED6AE70) does nothing beyond its hotfix hook, and the op activity module
    (dispatcher 0x14A757280 over 1348, 4670 and 8609, methods 0x14A755510 to 0x14A757C20) calls
    no send. No 7.2 sender of either was found.
  - `overrides.json` holds both cmd ids and the four fields. Golden tests, each seen failing
    first: `v72_activity_take_all_score_reward_req_takes_7388_with_the_activity_at_15`,
    `v72_activity_take_all_score_reward_rsp_takes_5544_with_the_list_at_10`. Generator
    `--check` clean. In-game: FEA-228, not run.
- [11-28-2026] (15:55:00) `feat/protocol-minigame-command-ids` (066, FEA-92): no 7.2 sender of
  `GetFriendShowNameCardInfoReq`. The unmapped commands holding one uint32 under `uid`'s
  obfuscated name (`PJAJDHBBMGB`) are 3017, 5584 and 22624 (2312 and 6140 hold it as int32). The
  type each one's clone builds (`qword_1458DDFE8`, `qword_145911AE8`, `qword_1458C9058`) is read
  only by that clone and the client's message type table (0x151A91170), so no code builds any of
  them. With 211 unhandled (11-19 entry), the 7.2 client has no name card request; FEA-92 goes to
  066's open question 1.
- [11-28-2026] (16:10:00) `feat/protocol-minigame-command-ids` (069, FEA-151): the daily
  investigation notify ack, by static analysis of the 7.2 client.
  - Base: `InvestigationReadQuestDailyNotify` gains command 1900. Lock blessed.
  - `InvestigationReadQuestDailyNotify` is 22957 (`MHPIBPFLLAA`, empty, cmd id getter
    0x14AADC170, `mov ax,59ADh`). The 20737 handler (0x151F04130) sends it at once when its daily
    page (UI 1020) is not available, else opens the page, which (0x148A30190) sends it once shown.
  - `overrides.json` holds the cmd id. Golden test, seen failing first:
    `v72_investigation_read_quest_daily_notify_takes_22957_and_is_empty`. Generator `--check`
    clean. In-game: FEA-151, not run.

- [11-28-2026] (15:52:53) `feat/proto-v72-sent-field-audit`, PRO-148's field audit: the generator
  now compares every emitted v72 field with the 7.2 client class that reads it (algorithm step
  13, `audit.ts`), by number and shape. Only what the export reaches is checked past the name
  pairing; the dump seed re-checks override and AstaPS numbers alone.
  - Tool: `--export <file>` seeds each v72 command with the single-file export's class of its cmd
    id; every base message paired with a dump message seeds the dump's class, unless an override
    moved its cmd id to another class; message-typed fields are followed into the client's type
    at their number, and shared messages are read at their base numbers. The 7 bun tests were
    seen failing on the stub first.
  - A trial run with two overrides moved (`AddBackupAvatarTeamRsp.retcode` to 8,
    `AvatarExpeditionGetRewardReq.avatar_guid` to 4) listed both, then the file was restored.
- [11-28-2026] (16:49:50) `feat/proto-v72-sent-field-audit`, review fixes to PRO-148's field
  audit (protocol `eab4b18`).
  - Coverage: the report now keeps the export's reach apart from the dump pair's, counts the
    commands the export seeded and the emitted messages it reached, and lists the shared
    messages no seed reaches. Enum-typed fields are compared by value numbers: the client enum
    must hold every number base emits. Oneof membership is not compared (step 13). New tests:
    `each_reader_kind_the_client_disagrees_on_is_reported` (map key, map against repeated entry,
    enum against int32, message against scalar),
    `an_enum_value_the_client_enum_lacks_is_reported`,
    `a_nested_type_two_fields_hold_is_compared_with_both_client_classes`,
    `a_message_reached_only_through_its_own_dump_pair_is_listed_apart`; the two new behaviours
    were seen failing first, and each older branch the new tests pin was seen failing with that
    branch broken (map key dropped, nested types keyed by base message alone, repeated dropped,
    enum values skipped).
  - Run over the tree: 1512 commands seeded from the export, 2161 emitted messages reached
    through it, 128 compared only against their own dump pair, 3 reached by nothing, 34 shared
    messages reached by nothing. Of the 128, 29 are `(open_shen.payload)` types the ability and
    combat invokes carry in bytes, 49 are commands without a 7.2 cmd id, and the other 50 are
    `EnterSceneDoneReq` (1017, a cmd id the export gives to two classes) and types no seeded
    command reaches through a field; for all of them nothing is checked past the name pairing.
    The 3 reached by nothing are `AbilityMetaAddAbility`, `AbilityMetaAddSpecialEnergyValue` and
    `AbilityMetaSetModifierApplyEntityId`, ability payloads the sorted dump leaves out. 4 fields
    differ, all by enum value: base's `SvrMsgId` 6 (`SVR_MSG_ID_MECHANICUS_COIN_LIMIT`, absent
    from the 7.2 enum, sent by nothing) and `ProtEntityType` 10 (open question 2), each against
    the export's and the dump's enum.
  - Input 1: `AbilityMetaSetModifierApplyEntityId.apply_entity_id` 14 had come from the
    single-file export alone under a "dump" label. Now read from the 7.2 client: its invoke
    argument switch gives argument 15 a one-uint32 class whose reader takes it under tag 0x70
    (field 14), so 14 stays, labelled client. `AbilityMetaAddAbility.ability` 15 is relabelled
    client the same way (the argument 13 sender's class reads it under tag 0x7A; AstaPS agrees).
    `AbilityMetaAddSpecialEnergyValue.special_energy_delta` 5 rests on the runtime trace its
    override cites, not on the export.
  - Not settled by the audit: two same-typed fields at swapped numbers pass it, so the same-typed
    groups PRO-148's partial line names stay open, as do the 128 messages above.
- [11-28-2026] (17:10:00) `AbilityMetaModifierDurabilityChange` (argument 16) on
  `feat/world-ability-client-recovery`: `reduce_durability` at 5 and `remain_durability` at 9,
  read from logged 7.2 invokes in a gate trace (9 falls tick by tick beside a fixed 5; 045's entry
  of the same date). The dump's bool at 4 has no base field and stays unmapped.
  `overrides.json` holds both fields with `source` client. Golden test, seen failing first:
  `v72_modifier_durability_change_reads_the_reduce_ratio_at_5_and_the_remainder_at_9`.
  Generator `--check` clean. In-game: PRO-314, not run.
- [11-28-2026] (18:20:00) Live trace result, PRO-97 (a runtime trace of the 7.2 client on
  MAIN101-OPT): hooked `DNLMFKCMIND/EPFCEMGDKAP`'s getters `DJPFJMGPGAA` (0x14AF96E50),
  `FBIFFLBNKGK` (0x14AF96E70), `FPCEBOJCKKH` (0x14AF96E90) and the any-of-three `PMGHLFICIDH`
  (0x14AF96EB0) on uid 12, then opened the map; `GetCityReputationMapInfoRsp` (27248) arrived with
  `is_new_request` and `is_new_hunting` set. Opening the map, the Mondstadt city mark's list and the
  region panel called none of the four. Not settled: the page that reads them was not reached, so no
  bool was set alone. Log (session scratch `agents/trace632/`): pro97-traces.json.
- [11-28-2026] (15:58:49) `fix/proto-v72-gcg-skill-result-limits`, card game fields from
  static analysis of the 7.2 client (PRO-143, GCG-30, GCG-103, GCG-104):
  - `GCGMsgSkillResult`: `before_hp` 5, `last_hp` 10, `flag` 9. The duel history entry of a skill
    result (0x15443CF40) copies 5 and 10; its text (0x15443C350) shows one value when they agree
    and 5 then 10 when they differ, and its kind (0x15443CE90) sets a flag when 10 is zero, so 5
    is the hp before the hit and 10 the hp after. 9 is the flag by elimination among the three
    uint32s no other skill result shares, and read directly: the history entry builder
    (0x15443CF40) sets a byte from 9 == 1, which makes the text (0x15443C350) skip the element
    lookup for a fixed text, so 9 is a flag, not a guid or seq. Still unplaced: `src_card_guid`, `result_seq` and
    `from_result_seq` (7, 2 and 12 in some order); the skill result action (`MOKMNPJPNLL`,
    0x14AB1B0B0) keeps 7 behind a getter only inlined readers use.
  - `GCGLimitsInfo`: `limit_type` 4, `limit_value` 13. The client builds each entry (0x149B6B980)
    from a uint32 to uint32 dictionary, key into 4 and value into 13, as official fills type and
    value from its map of token type to value.
  - `Discover.is_can_refresh` 2. The discover phase model's reader (0x1498DB360) copies 6 into
    the model bool the discover queue check (0x14C49D050) returns and 2 into the other; the 7.0
    client's twin of the check returns the model bool its writer fills from 7.0's unnamed 12, so
    7.2's 2 is 7.0's `is_can_refresh` (11). The detail's 5 and 10 are client enums of the offer's
    kind and its effect, 1 is 7.0's `extra_info`; none is in base (037).
  - Golden tests, each seen failing first:
    `v72_gcg_skill_result_puts_the_hp_before_at_5_the_hp_after_at_10_and_the_flag_at_9`,
    `v72_gcg_limits_info_puts_the_limit_type_at_4_and_its_value_at_13`,
    `v72_gcg_discover_offer_says_whether_it_can_refresh_at_2`. Generator `--check` clean.
  - Not mapped (GCG-103): `GCGPVEStartGameRsp`. 330's sender (0x14ED4DF20) sets no waiting state,
    and every unmapped retcode-only reply of the card game module (8536, 27561, 29455, 29971)
    only toasts; the activity module holds about 60 more. Live trace in 074. A success reply
    does nothing on the 7.2 client, so the server starts the duel without one; only a refusal's
    toast waits on the id.
  - Not mapped (GCG-104): the select and confirm replies 24510 and 6993, and the detail and give
    up replies 25599 and 21488, stay unpaired (074 has the handlers and a live trace).
    `JourneyInvitePickGameReq` is absent: of the three unmapped commands holding only `id`, 87
    is sent by the card game replay page, 8851 by a danmaku upgrade dialog and 23771 by the
    in-level clue shop page.
- [11-28-2026] (16:55:00) q133 re-check, from static analysis of the 7.2 client; changes nothing:
  - The co-op menu's leave button handler (0x14B8D81E0) has one call to the mp module's 6686
    sender (0x148DD0D00), behind four checks (0x151F5D4B0, 0x151F378B0, 0x153A09BC0,
    0x14B8D1F80). A player not in another player's world may get a dialog (0x14A1FC7D0) instead,
    and the sender itself holds the host back until the stored quit time. No path from the
    handler reaches the 28289 sender.
  - 6686's sender returns while the mp module's quit time at 0x394 is in the future. Only the
    20525 reply handler (0x148DE2A10) writes 0x394, from the reply's uint32, and it special-cases
    retcode 1230: official 3.4 `onChangeWorldToSingleModeReq` answers 1230 and sets
    `quit_mp_valid_time`, which official `BackMyWorldRsp` (retcode only, as the dump's 606) lacks.
  - The 28289 sender (0x148DD0AB0, skipped in the Beyond edit dungeon scenes 47504 and 47507) is
    called by the `PlayerGetForceQuitBanInfoRsp` handler (0x148DE1730), a reply handler's leave
    retcodes (0x1507D96A0), a dialog callback choosing it over another mp request (0x151739D50),
    0x1507EEF40 and the home module; never by the co-op menu.
  - AstaPS's 6686 `BackMyWorldReq` came from matching the 7.1 sender; it gives
    `ChangeWorldToSingleModeRsp` no 7.2 id, so it never saw the 20525 pairing.
  - So 6686 keeps `ChangeWorldToSingleModeReq` and 033 keeps answering a guest's 6686 as its
    leave (MP-27). The human's expectation is contradicted; nothing was built for q133.

- [11-28-2026] (17:10:00) Human answers to open questions 1, 2 and 5 (11-28-2026):
  - Question 1: v65, v66 and v70 regain the masked `PlayerEnterSceneNotify` fields as the mask
    tables give them ("Base additions decided for M1"); the port's fix table renames field 46 and
    masks v66's 344 and 1292 instead of dropping the six lines. Golden tests in v65, v66 and v70,
    each seen failing first.
  - Question 2: the shared check reports a shared enum number 7.2 lacks in its own report section
    as additive (435 on the current dump) and no longer as a mismatch (11 left); nothing moves to
    `define_base.proto`. Bun test seen failing first.
  - Question 5, static analysis of the 7.2 client and the dump; `PSPlayerApplyEnterMpReq` and
    `PlayerSetOnlyMPWithPSPlayerReq` stay unrecovered. `PSPlayerApplyEnterMpRsp` is 24896
    (string at 5 under `target_psn_id`'s obfuscated name, retcode at 3, `param` at 2, AstaPS's
    id). Two requests carry only a string under that same key, 25607 and 26588; official 3.4 has
    one, so 7.2 added a second user, and no sender tied either to the PS apply. For the switch,
    23 response classes with one bool and a retcode share the bool's key with one or more
    bool-only requests, 19 of them unmapped; none was tied to a PS sender. No 6.5, 6.6 or 7.0 dump
    has either request's id. Official answers both with 1218 to every non-PlayStation player, so
    033 gives them that handler once an id is recovered.
- [11-28-2026] (17:59:01) Review fixes to the 17:10 answers:
  - `MpPlayOwnerCheckReq` and `MpPlayOwnerStartInviteReq` already had feature-match's handlers
    (FEA-215), so the second pair this branch put in 033's co-op plugin failed the default build
    with a duplicate handler; it is removed. Checked against official 3.4
    `onMpPlayOwnerCheckReq`, `onMpPlayOwnerStartInviteReq` and `checkInviteFlowCond`:
    feature-match echoes `mp_play_id` and `is_skip_match`, answers -1 with no world and 1219
    with the requester's uid while the requester holds no open mp play, and the start answer
    has no `wrong_uid`. Nothing changed there. The feature switch's 142 is not modelled.
  - v70's 904 joins the port's fix table (question 1). PRO-26's in-game check now reads the
    decoded values on a 7.0 client, since the server never fills the four fields and always
    writes the masked zeros.
  - PRO-81's in-game check waits on an activity that opens an mp play. 25607 and 26588 are
    recorded under question 5 as live traces wanted.
- [11-28-2026] (19:27:24) Correction on `feat/feature-home-answered-decisions` (PRO-316, HOM-76,
  review): `HomeBlueprintSlotInfo` field 4 is `is_copy_need_approval`, not base's
  `is_save_from_other`. The 7.0 tree of Starlight-Protocol names field 4 so in its schema and its
  name translation, the 3.8 message has the same eight fields with that bool beside
  `is_allow_copy`, and a 6.7 name translation carries `_is_copy_need_approval`; 6.5 and 6.6 hold
  `is_save_from_other` at 13 and 9 beside a field 7.x lacks. The server no longer sets field 4
  on a saved slot. Still to do in the protocol repository: rename the v72 field and its
  override, and the golden test `v72_home_blueprint_slot_info_takes_is_save_from_other_at_4`.
- [11-28-2026] (19:36:25) `feat/feature-home-craft-state-for-visitors`, `FurnitureMakeHelpReq`
  (HOM-42, PRO-158), static, 7.2 client: still open. Official 3.4 sends a visitor no owner craft
  state, and 2044's handler only toasts, so no reply opens or fills a help page (075). Talk
  6890112's dialog runs `actionAfter` `UI/open_homeworld_build_page_visitor`, whose handler is
  resolved by name and is not reachable statically. The next live trace hooks that UI action and
  records every unmapped command the visitor sends after `NpcTalkReq` 6890112.
- [11-28-2026] (20:07:25) `fix/proto-v72-blueprint-copy-approval-flag` (PRO-316): base's
  `HomeBlueprintSlotInfo` field 7 is renamed `is_copy_need_approval` (lock blessed), with v65's 13,
  v66's 9 and the port's fix table, so v70's field 4 now correlates and v72's override, generated
  field 4, name translation (`MLDFAKBNNEJ`) and golden test
  `v72_home_blueprint_slot_info_takes_is_copy_need_approval_at_4` follow; the test was seen
  failing before the regeneration. Protocol `0420f7b`. The 6.5 and 6.6 messages carry the same
  eight fields as 7.0 and 7.2; their `name_translation.toml` files keep Starlight-Protocol's old
  value. The earlier notes calling `is_save_from_other` official 3.4 were wrong: 3.4's message has
  only seven fields. Generator `--check` clean, bun tests, prettier, tsc and `compare check` pass.
- [11-28-2026] (23:34:27) `feat/feature-home-craft-help` (HOM-42, PRO-158): `FurnitureMakeHelpReq` is
  7.2 2237, empty, from the 11-28 20:02 live trace (075): the visitor's Tubby speed up option
  sends it about 0.1 s after the `NpcTalkReq` 6890112 reply, and its class's cmd id getter
  (0x1490510B0) returns 2237. Base gets command 1902 (lock blessed), the 7.2 override maps it at
  2237, and the golden test `v72_furniture_make_help_req_is_the_empty_class_at_2237` was seen
  failing (`UnknownCmdId`) before the regeneration. Neither 5161 nor 7994 was ever mapped to it.
  The 7.2 dump lists no class at 2237, so `name_translation.toml` gains no name. Protocol
  `93522bf`. Generator `--check` clean, bun tests and prettier pass.
- [11-28-2026] (23:44:40) `feat/feature-gcg-pve-activity-settle`, `GCGPVEActivitySettle`
  (GCG-103), static, 7.2 client: no protocol change, the three fields (3, 13, 9) were already
  mapped. The settle page's PvE layout (0x14B5EC7C0) settles what they mean: `level_id` is the
  `ActivityGCGPVEExcelConfigData` row id (looked up by 0x1517A30E0), `score_list` holds one row
  per entry and its sum is the total shown, row 0 being the level's base score and row i the i-th
  nonzero affix of the challenge's `GCGPVEDetailInfo` entry (row callback 0x14B5EF5A0), and
  `is_new_record` switches the new record badge. Recorded in 074 "Activity duels from the 7.2
  client".
- [11-29-2026] (00:55:47) PRO-148 sweep: the field audit (`--export`, both the obfuscated and the
  named single-file export) run against the protocol on main (`004fde8`); generator `--check`
  clean. 1513 commands seeded from the export, 2164 emitted messages reached through it, 126
  compared only against their own dump pair, 3 reached by nothing. No plain mapping error is
  left, so nothing changed in the protocol repository. What the audit still lists, and why it
  stays:
  - `SceneEntityInfo.entity_type` 1: `ProtEntityType` 10 (`PROT_ENTITY_TYPE_MASSIVE_ENTITY`) is
    absent from the 7.2 enum. Additive, not a mismatch (open question 2, PRO-149), and nothing
    on main spawns a massive entity.
  - `ShowMessageNotify.msg_id` 7: `SvrMsgId` 6 (`SVR_MSG_ID_MECHANICUS_COIN_LIMIT`) is absent
    from the 7.2 enum (base's `cmd_misc.proto`, so not a shared enum). Kept: the 3.4 value has
    no wire effect while nothing on main sends it, and dropping it is a generator change for no
    reader.
  - The named export lists each of the two once, the obfuscated one twice (the export's own copy
    of the enum and the dump's).
  - The 126 dump-pair-only messages: 49 are commands with no 7.2 cmd id (the gate never sends them
    to a 7.2 client), 29 are `(open_shen.payload)` types the ability and combat invokes carry in
    bytes, and 48 are types no seeded command reaches through a field (ten ability action and mixin
    shapes, `ModifierProperty` and limited-event types among them), the HTTP
    `QueryCurrRegionHttpRsp` and `RegionInfo`, and `EnterSceneDoneReq` (1017, two export classes).
    Of those the server sends a 7.2 client, the region messages pass every 7.2 login (FUT-1); the
    payloads the server builds or re-encodes (modifier changes, override maps, added abilities,
    shield and stamina mixins) rest on the dump's numbers and the client reads of their overrides,
    not on an audit of their readers. Client recovery: their readers sit behind the invoke argument
    switch, one class per argument, which the export does not seed.
  - The 3 reached by nothing (`AbilityMetaAddAbility`, `AbilityMetaAddSpecialEnergyValue`,
    `AbilityMetaSetModifierApplyEntityId`) keep the client and runtime readings of their
    11-28 15:52 and 16:49 entries.
  - Same-typed fields at swapped numbers pass the audit by design (step 13), so the same-typed
    groups PRO-148's partial line names stay open until each is read in the client.
  PRO-148 stays open on those last three lists.
- [11-29-2026] (01:20:00) `docs/proto-v72-recovery-batch-11-29`, static client recovery batch from
  the 7.2 client and its metadata dump:
  - Mapped, `TakeCityReputationTotalRewardReq` and `Rsp` and `GetCityTribalReputationInfoReq` and
    `Rsp` (FEA-315, 069). Base gains commands 1903 to 1906 (lock blessed); `names.toml` names all
    four (guessed). A total reward row's claim button on the tribal reputation page (0x14AEC3FA0)
    has the reputation module (0x14EBB0710) send the class `EEGJFDBPFLJ` on 26462 (`mov
    ax,675Eh` at 0x1498E62C0) with the city at 13 and the row id at 11, the obfuscated names of
    `city_id` and `config_id`. The class `LGDNPJOFKBG` on 4144 (`mov ax,1030h` at 0x149DD0EF0)
    answers it with the city at 14, the id at 11 and a retcode at 7; its handler (0x14EBAE600)
    adds the id to the module's taken total reward list and refreshes the city's tribe red points.
    The page's set-up (0x14AEC2C40) sends the class `EKLCMLJMEBN` on 5191 (`mov ax,1447h` at
    0x14F9798C0) with the city at 4 (sender 0x14EBA50C0). The class `JDMCBJMDBLH` on 28423 (`mov
    ax,6F07h` at 0x151604B70) carries the city's tribe simple infos at 3, a uint32 list at 13, the
    city at 15 and a retcode at 1; its handler (0x14EBAE870) is the only one besides 4144's that
    writes the taken list, which it replaces with 13, so it is taken as 5191's answer by role, not
    by a pending check. Golden test
    `v72_city_tribal_info_and_total_reward_claim_take_5191_28423_26462_and_4144`, seen failing
    before the regeneration. Protocol `cca453b`; generator `--check` clean, bun tests and
    prettier pass.
  - The total reward rows' state (0x14EBABA50): taken when the row id is in that list; otherwise
    claimable when the city's tribes whose level has reached their max level number at least the
    row's `LLJPGFLHBBJ`, else locked. The row class `EKFEONCLPDO` holds `id` 0x10 (the loader
    0x14CC84470 keys its table by it), the function id 0x14, `LLJPGFLHBBJ` 0x18 (the page sorts by
    it, 0x14AEC3440, and prints it in the row's text), `KODFINONKBK` 0x1C (when set the row shows an
    entry of another table instead of its reward preview, row 6's 33507), `rewardId` 0x20 and
    `cityId` 0x24 (0x14CC84640 filters by it).
  - Not settled: the unused `TribalReputation` fields (row class `PPHIMEDIIEJ`: `CADGKKNAGKF` at
    0x30, `LBDENHFGIFO` 0x70, `LMDHIMJPCMJ` 0x7C, `HLJNNCJBMMA` 0x98, `OAOIJDKDCHM` 0x9C). No reader
    was located; 069 holds the live trace wanted.
  - `StopReminderNotify` and `SetLimitOptimizationNotify` have no 7.2 command (WLD-160, WLD-365,
    open question 6). The lone reminder id class `AMGJGHCPABF` and the lone bool class
    `DNIBNIKBMEK` override no cmd id getter, and the level module's handlers for them
    (0x14ED18B80, 0x14ED368B0) are reached by no code: the module's cmd id switch (0x14ED85190)
    has no case for them; 288 of the module's 695 message handlers take such cmd-less classes.
    The reminder one fires the same show reminder event (class at 0x14598CB48, built by
    0x14FC23C80) as the 4838 and 5471 handlers, so no 7.2 handler stops a reminder; the bool one
    shows text 1554 when set.
  - `PlayerEyePointStateNotify` 13 and 14 (WLD-360): the class `KKKPCCDLACC` keeps them at 0x2C
    and 0x3C with no accessor, and its field layout does not follow 3.4's field order (3.4 lists
    `region_config_id` before `region_shape`; 7.2 puts `fix_lod_level` before the shape), so no
    static read orders them. Moved to 079 "Eye point region ids".
  - Not recovered, `PlayerGetForceQuitBanInfoReq` (FEA-331): official 3.4
    `onPlayerGetForceQuitBanInfoReq` answers from the match of the scene owner's current hide and
    seek multistage play, so the request belongs to that play's leave flow, which the 7.2 client
    reaches only while such a play runs (071).
  - Not recovered, `GetActivityScheduleReq` and `GetOpActivityInfoReq` (FEA-228): the op activity
    module (`HCACMJMNJHG`, 0x14A753BE0 to 0x14A757730) has one network send (0x14A7568A0, a request
    with one uint32), and the 3417 handler is the level module's (0x14ED6AE70), not the activity
    module's (062).
  - Not recovered, the widget `$type` registry (FEA-182, FEA-201's check): no class in the 7.2
    metadata dump and no native string carries any `$type` name, so the registry is filled at run
    time (072).
- [11-29-2026] (01:30:36) `docs/theater-stygian-client-recovery` (plans 082 and 083), static, 7.2
  client: two Imaginarium Theater mappings, each seen failing as a golden test before the
  regeneration. `RoleCombatBackToRestReq` (base command 1907) is 29278 (`IAPLLHEHEDD`, cmd id
  getter 0x15219EB90), empty, the client's way out of an act: its sender (0x149D828D0) has 18
  call sites, among them the act end page's back to rest and its countdown, the dungeon exit
  dialog inside an act and the season end, which sends it from the lounge too (082).
  `RoleCombatSettleInfo.target_list` is 5 (parser 0x14B6AB530, tag 42) of the new
  `RoleCombatLevelTarget` (`MJKCKLKJGOD`; writer 0x15252E0E0: `coin` 4, `target_id` 10,
  `is_finish` 15; the bool at 7 is left unmapped). Golden tests
  `v72_role_combat_back_to_rest_is_the_empty_class_at_29278` and
  `v72_role_combat_settle_info_carries_the_act_targets_at_5`. Read for the first time this round:
  the 7.2 client's notify enum carries its member names (`RoleCombatAllFinish` 1817,
  `LevelLoadFinish` 474, `LeyLineChallengeDungeonContextUpdate` 2504 and the rest), and the
  client's metadata usages name a button's callback from the method info its binding loads. Not
  mapped:
  the act end page's other requests (20463, 4559, 4666, 25643, 614, 666, 27539) and the Stygian
  Onslaught exit dialog's 158 and 6042, whose replies are not paired (082, 083).
- [11-29-2026] (02:07:47) `feat/feature-exploration-city-total-reward` (FEA-315): the 4144 handler
  (0x14EBAE600) reads the retcode first; on any non-zero one it shows that retcode's text
  (0x14CD33EA0) and returns, so only a retcode 0 answer adds the id to the taken list and
  refreshes the red points. Echoing the id on a refusal is harmless.
- [11-29-2026] (02:19:59) `docs/theater-stygian-client-recovery` review: `RoleCombatBackToRestReq`'s
  `names.toml` evidence and its 29278 override's `how` now cite every sender, not only the act end
  page (082 "Act end page buttons"). Text only, nothing generated changes. Protocol `f7874b1`;
  generator `--check` clean, bun tests and prettier pass.
- [11-29-2026] (02:30:21) `fix/feature-mail-global-online-list` (FEA-74): `ClientNewMailNotify`'s
  bool at 7 (base `AABECKMMEAC`) re-read. The 1412 handler (0x15008C2E0) stores it and, when it
  changes, redraws red dot node 1023 (0x152106AD0); it never relists the mailbox, so a new mail
  reaches the open list only through `MailChangeNotify` (065).
- [11-29-2026] (03:20:47) `feat/feature-role-combat-entry-path` (plan 082, FUT-11), recovered and
  not mapped (the round was not cleared to change the protocol repository): 26752
  `APIGMAFAIEL` (bool at 1, writer 0x148CDE720) is answered by 28867 `MKGEEABCKKJ` (retcode 12,
  `RoleCombatData` 15, the season detail `JAPEBHGGEMD` 11; parser 0x14795C400), paired by the
  continuation the sender keeps and only the 28867 handler runs; 163 `GDCFHAKONGE` carries the
  same detail at 8 (parser 0x14A6B0660). The detail's field numbers are in 082 "Reaching the enter
  page"; their meanings are not recovered.
- [11-29-2026] (03:43:40) `feat/feature-role-combat-entry-path` enter page round (plan 082,
  FUT-11): mapped `RoleCombatOpenPageReq` (base command 1910, 26752, `flag` 1) and
  `RoleCombatOpenPageRsp` (1911, 28867, `retcode` 12, `data` 15), re-read from the writer
  (0x148CDE720, tag 8) and the parser (0x14795C400, tags 96 and 122, the run class 312 carries);
  28867's cmd id getter is 0x14795C630. The season detail at 11 and its notify 163 stay unmapped
  (082 open question 30). Goldens in `v72/tests/golden.rs`.
- [11-29-2026] (03:27:56) `feat/feature-activity-gcg-pve-detail` (GCG-103), static, 7.2 client:
  the settle row callback (0x14B5EF5A0) bounds-checks the `GCGPVEDetailInfo` entry's
  `affix_list`. Its scan for row i's affix stops at the list's count, so a row past the entry's
  nonzero affixes looks up affix 0, which 0x1517A08D0 answers null, and the callback returns
  with that row unlabelled; the `score_list[i]` read is checked against the settle's list. No
  protocol change. Recorded in 074 "Activity duels from the 7.2 client".
- [11-29-2026] (02:40:20) `feat/feature-activity-ley-line-domain-pick` (plan 083, FUT-12), static,
  7.2 client: the Stygian Onslaught artifact domain pick, each mapping seen failing as a golden
  test before the v72 numbers went in. `LeyLineChallengeSetReliquaryReq` (base command 1908) is
  7624 (`BDCCJKEDKCD`, cmd id getter 0x148368B30), `reliquary_id` at 9 (writer 0x148368C20, tag 72
  from 0x18), sent by the module's sender 0x152916B80 from the domain page (0x147534DF0) and the
  5027 handler (0x15291C9A0). `LeyLineChallengeSetReliquaryRsp` (1909) is 2624 (`PIGNPEMAMLB`,
  getter 0x152886280), `retcode` at 13 (parser 0x152886120, tag 104); its handler (0x15291BF10)
  raises `SetReliquary`. `LeyLineChallengeDetailInfo.resident_info` is 13 (writer 0x14C659250, tag
  106) of the new `LeyLineChallengeResidentInfo` (`CFFHABAFOEO`), whose `reliquary_id` is 9 (writer
  0x15293DB60, tag 72 from 0x44). Golden tests
  `v72_ley_line_challenge_set_reliquary_takes_7624_with_the_domain_at_9`,
  `v72_ley_line_challenge_set_reliquary_reply_takes_2624_with_the_retcode_at_13` and
  `v72_ley_line_challenge_detail_carries_the_picked_domain_at_13_then_9`. Not mapped: 5027 (its
  request is unpaired) and the resident info's other fields, the popular list at 4 among them.
- [11-29-2026] (03:55:38) `feat/feature-activity-ley-line-domain-pick` claim round (plan 083,
  FUT-12), static, 7.2 client: `LeyLineChallengeAvailableReliquaryNotify` (base command 1912) is
  5027 (`KCGMPOCIJEA`, cmd id getter 0x14A910E00), `retcode` at 4 and `reliquary_id_list` at 9
  (parser 0x14A910D10, tag 32, and tags 72 or 74, packed or not); its handler (0x15291C9A0) keeps
  no request state. `LeyLineChallengeTakeReliquaryRewardReq` (1913) is 22026 (`OJIHGNOBEJC`,
  getter 0x14AD96620), `resin_cost_type` at 1 (writer 0x14AD96730, tag 8 from 0x1C; the sender
  0x1529206B0 stores its first argument there). `LeyLineChallengeTakeReliquaryRewardRsp` (1914)
  is 9785 (`IOOBGELKNKL`, getter 0x15093B190), `retcode` at 10 and `item_list` (`ItemParam`) at 13
  (parser 0x15093AFF0, tags 80 and 106); its handler is 0x15291BA70. Base
  `ACTION_REASON_TYPE_LEY_LINE_CHALLENGE` is 1202, as the maintainer-supplied 7.2 version dump
  numbers it. Golden tests
  `v72_ley_line_challenge_available_reliquaries_take_5027_with_the_ids_at_9`,
  `v72_ley_line_challenge_available_reliquaries_carry_the_retcode_at_4`,
  `v72_ley_line_challenge_take_reliquary_reward_takes_22026_with_the_cost_type_at_1`,
  `v72_ley_line_challenge_take_reliquary_reward_reply_takes_9785_with_the_items_at_13` and
  `v72_ley_line_challenge_take_reliquary_reward_reply_carries_the_retcode_at_10`. Not mapped:
  22026's uint32 at 4 and 9785's uint32s at 1 and 12 (the reward view's inputs).
- [11-29-2026] (04:19:20) `docs/proto-v72-field-audit-24`, PRO-148's batch 24: the same-typed
  field groups the server fills that the sixth and seventh batches left on the dump's labels, read
  by static analysis of the 7.2 client by the sixth batch's method. A repeated field's instance
  offset comes from the parser case that loads its codec, whose static slot the single-file export
  prints beside the field. Nothing was wrong, so no override, v72 line or golden test changes.
  - `ActivityInfo`, uint32s. `activity_type` 8 (0xB8): the
    module's lookup by activity type (0x14ED90B60) returns the first info whose 0xB8 equals the
    type asked for, and the info notify handler (0x14ED5ED30) branches on it against activity type
    numbers. `first_day_start_time` 249 (0x8C): the day start getter (0x14ED15480) returns
    `86400 * day + [0x8C] - 86400`, official `getActivityDayStartTime`. `cur_score` 684 (0x84),
    `score_limit` 1349 (0xB0) and `taken_reward_list` 341 (0x20, tag 0xAAA): the score reward
    claim check (0x14ED431C0) refuses a taken reward (0x14ED64880 finds the id in the list at
    0x20), a locked one (0x14ED19080: 0xB0 below the row's score) and otherwise allows it once
    0x84 reaches the row's score, official `cur_score` against `score_limit`.
    `selected_avatar_reward_id` 1031 (0xA4): the `ActivitySelectAvatarCardRsp` handler
    (0x14ED14BD0) writes the reply's `reward_id` 10 (0x20) there on success. `schedule_id` 2,
    `begin_time` 6 and `end_time` 15 (0xA8, 0x9C, 0xB4) are copied by 0x14ED5FFF0 into the
    module's schedule record at the slots `ActivityScheduleInfo`'s `schedule_id` 10, `begin_time` 4
    and `end_time` 11 fill (0x20, 0x28, 0x1C); no native reader of the record's two times was
    reached, so begin against end still rests on the dump's names in both classes. 1324 (0x98) is
    never read by the module and stays unmapped.
  - `ActivityInfo`, the rest: `activity_coin_map` 1208 (0x50, tag 0x25C2) is the map the
    `ActivityCoinInfoNotify` 2175 handler (0x14ED517C0) refreshes from the notify's only map for
    the info its `activity_id` 9 finds; `wish_gift_num_map` 1060 is not filled by the server. The
    bools the server fills (`is_finished` 4, `is_play_open_anim` 10) were already client-pinned;
    2035 (0xA3) is the type 5004 flag (0x14ED18AC0) and `is_quick_open` 1771 and `is_hidden` 1033
    are not filled. `meet_cond_list` 3 and `expire_cond_list` 12 were already client-pinned and
    `quick_open_pre_quest_list` 805 is not filled.
  - `GCGDSCardData` lists: `unlock_face_type_list` 14 is at 0x18 (the parser 0x14AA9F1E0 reads
    tag 0x72 there with the export's codec for 14) and `proficiency_reward_taken_idx_list` 10 at
    0x20. The card record builder (0x14F923900) copies 0x18 into the record's first list, which
    the `GCGDSCardFaceUnlockNotify` 25533 handler (0x1505C8740) appends the notify's face type to
    for the card its `card_id` finds, then raises UI event 1448; 10 is the other list.
  - `GCGDSDeckData` 3 and 12: 3 carries the obfuscated name of `GCGDSChangeCardBackRsp`'s 11 and
    12 that of `GCGDSChangeFieldRsp`'s 10. The 22760 handler (0x1505C8BD0) finds the deck by the
    reply's `deck_id` 9 and writes 11 into the deck record on success (UI event 1437), so 3 is
    `card_back_id` and 12 `field_id`.
  - `PropValue` `val` 4 against `ival` 2 (both int64): every server fill writes the same value to
    both (`prop_value`, `avatar_prop`), so a swap would not change what the client reads. Not read.
  - `Item`: no same-typed pair besides the oneof, which batch 18 read by its case enum.
  - Not settled, a copy and no reader reached: `ContentAuditInfo` (the 7718 handler 0x1507EB150
    copies `is_open` 0x28, the content 0x18, `submit_count` 0x2C, `audit_state` 0x24 and
    `submit_limit` 0x20 into the player module, so the two uint32s rest on the dump's names) and
    `ForgeQueueData` 3, 11, 14 and 15 (the `ForgeDataNotify` apply 0x153CC8450 stores a field for
    field clone, 0x14A6E02E0, keyed by `queue_id` 7).
  - Not reached (batch 25 resumes here, in this order): `OnlinePlayerInfo`'s uint32 group (`uid` 1,
    `player_level` 3, `avatar_id` 4, `cur_player_num_in_world` 6, `world_level` 7, `name_card_id`
    9) and strings, `MapMarkPoint`'s uint32s (`scene_id` 1, `monster_id` 5, `quest_id` 7), the
    readers of `ContentAuditInfo`'s module copy and of `ForgeQueueData`'s clone, then the seventh
    batch's inference word bools, compound queue, home mark positions, limited shop times and the
    social detail and friend brief groups.
- [11-29-2026] (04:59:44) `docs/proto-v72-field-audit-25`, PRO-148's batch 25: the groups batch 24
  left, in its order, read by static analysis of the 7.2 client. Nothing was wrong, so no override,
  v72 line or golden test changes.
  - Already client-pinned, the partial line was stale: `ForgeQueueData` 7, 11, 14 and 15 (3 by the
    15 entry, whose page shows 3 out of 3 plus 15), `CompoundQueueData` 6, 9 and 10,
    `InferenceWordInfo` 4, 7 and 14, and `HomeMarkPointSceneData` 9 and 13 all have `client` entries
    in `overrides.json` from passes after the seventh batch.
  - `MapMarkPoint`, settled: `scene_id` 1 (0x3C). The `AllMarkPointNotify` 9998 case of the map
    module's dispatcher (0x153A4C580) hands the list at 0x18 to 0x14D627830, which walks the map
    scenes and calls 0x14D622BA0 per scene; that draws a mark only when its 0x3C equals the scene it
    is drawing, then places it at the position's x and z. `monster_id` 5 and `quest_id` 7 are only
    compared field for field there (with 8 at 0x28, from type 0x30 and point type 0x34), and the
    server only stores and echoes the client's marks, so a swap of the two would round-trip
    unchanged. Not settled by reader.
  - `SocialDetail`, settled: `uid` 1 (0xA0). The `GetPlayerSocialDetailRsp` 9233 handler
    (0x1507E3A30) applies the detail's profile picture, 5, 6, 14, 21, 26, 33, 42 and two lists to
    the player's own data only when 0xA0 equals the uid the player data holds at 0x180. The rest is
    a copy: the profile converter (0x14B748400) puts 3 (0xAC), 7 (0xD4), 14, 18 (0xA4), 19 (0x84),
    20 (0xE0), 27, 28, 32, 34 and 35 into a 208-byte record, which the page opener (0x150AB8FD0)
    stores at 0x230 of the profile page context; no reader of the record's uint32s was reached in
    the page code beside it, so which of those is which rests on the dump's names. 4 (0xDC) is not
    read; the head comes from the profile picture.
  - `FriendBrief`, read, not settled: the `GetPlayerFriendListRsp` 29281 handler (0x1507DBF50) keeps
    only the briefs of its list at 0x20 whose bool at 0x5D (25, `is_game_source`) is set, then hands
    them to the social module (0x14B74D6C0). That fits `is_game_source`, but a platform list keeping
    `is_psn_source` would read the same, so 25 against 26 stays on the dump's names. FEA-78's ticked
    check (nickname, head icon and name card shown in the list) is the only evidence for 2, 4 and
    13.
  - `OnlinePlayerInfo`, read only as copied: the 8102 reply v72 does not map (an `OnlinePlayerInfo`
    list at 7; case of the MP dispatcher 0x148DD4A90, handler 0x148DE68C0, list at 0x18 on retcode
    0x30 of 0) reaches 0x1513F6110, which appends 1 (0x90) to the module's uid list and builds a
    112-byte record per player with 0x150694560, the converter 20 callers share (among them
    `PlayerApplyCreateBlueprintNotify` 9827's, 0x148DE2D00): 1, 2 (0x40), 3 (0x6C), 9 (0x88), 11
    (0x60), 12, 7 (0x7C), 16 (0x70), 22, 23 and the list at 0x30. 4 (0x74) and 6 (0x68) are not read
    there. Which uint32 is which rests on the dump's names.
  - Not settled, no reader reached within the budget: `ContentAuditInfo` (the 7718 copy at
    0x1507EB150 puts `submit_count` at 0xA8 and `submit_limit` at 0xB0 of the player module, then
    raises red dot 1066; no reader of the two found beside the module) and `HomeLimitedShopInfo` 1,
    3 and 5 (no native dispatcher case for `HomeLimitedShopInfoRsp` 22429 or the change notify
    1122). `ActivityInfo` begin 6 and end 15: no reader turned up.
  - Batch 26 resumes at the profile page's reader of the record at 0x230 (the page class whose type
    info is at 0x1458B4FC8), the social module's use of the kept friend briefs (0x14B74D6C0), the
    readers of `OnlinePlayerInfo`'s 112-byte record (the MP module's list at 0x1B0), then the
    `ContentAuditInfo` module fields at 0xA8 and 0xB0.
- [11-29-2026] (05:53:49) `docs/proto-v72-field-audit-26`, PRO-148's batch 26: the groups batch 25
  left, in its order, then the server-filled groups earlier batches left on the dump's labels, read
  by static analysis of the 7.2 client with about eight reads per group. Instance offsets come from
  the single-file export. Nothing was wrong, so no override, v72 line or golden test changes.
  - `SocialDetail`, settled: `ley_line_challenge_last_schedule_id` 39 (0x94). The profile converter
    (0x14B748400) compares it with the schedule id of the type 5701 activity's info (0x147E279C0
    returns that info's 0xA8, `ActivityInfo.schedule_id`) and copies 37 (0xC0), 38 (0xD0) and the
    bool 40 into the 208-byte record only when they match, so 39 is the schedule. 37 against 38
    (record 0xB8 and 0xBC) is not settled. The record lands at 0x230 of the profile page
    (0x150AB8FD0, and 0x150AA9170 for the same page), but the page type info 0x1458B4FC8 has no
    other reference and no load of the record's slots (0x248 level, 0x278 world level, 0x280
    `param`, 0x288 name card, 0x2E8 and 0x2EC the ley line pair) was found near either opener,
    so 3, 7, 10 and 14 rest on the dump's names. The record's map, for the next pass: 0 uid, 0x18
    level 3, 0x1C to 0x30 the profile picture, 0x48 world level 7, 0x4C online state 9, 0x50
    `param` 10, 0x54 `is_friend` 11, 0x55 `is_mp_mode_available` 12, 0x56 `is_in_blacklist` 15,
    0x58 name card 14, 0x5C 18, 0x60 19, 0x64 20, 0x68 27, 0x6C 28, 0x70 32, 0x74 41, 0x78
    `is_show_avatar` 21, 0x79 33, 0x7C 34, 0x80 35, 0x84 36. 4 (`avatar_id`) is not copied.
  - `FriendBrief`, settled: `uid` 1 (0x88). The social module's list apply (0x14B74D6C0) keys its
    friend dictionary and its uid list by 0x88 for each kept brief. The 128-byte record builder
    (0x14B749340) copies 3 (0x78), 5 (0x8C), 8 (0x7C), 13 (0x64), 10 (0x62), 2, 7, 6, 17 and the
    picture, and copies `is_duel_observable` 29 (0x5F) only when `is_in_duel` 28 (0x63) is set,
    which fits those two names; the server fills neither. 4 (0x74), 12 (0x80), 14 (0x68) and 16
    (0x70) are not copied there, and 25 against 26 stays as batch 25 left it.
  - `TowerBriefDataNotify`, settled: `total_star_num` 6 (0x1C). The 8853 handler (0x149BA4F00, case
    of 0x149BA9300) stores 6 at 0x108 of the tower module and hands the unmapped 10 (0x34) to
    0x149BA5020, which tests its bit 0 and resets a list on it, so 10 is a flag mask and 6 the
    only count left. `schedule_start_time` 4 (0x2C) and `next_schedule_change_time` 7 (0x30) are
    both widened into 64-bit slots (0xF0, 0x128), which fits two times, but which is which rests
    on the dump's names. `tower_schedule_id` 13 goes to 0x100.
  - `DungeonChallengeFinishNotify`, read, not settled: the 5786 handler (0x148B628B0, case of the
    dungeon dispatcher 0x148B63440) compares `challenge_index` 4 (0x3C) with the module's current
    challenge, which the begin notify handler (0x148B61D20) sets from its index 3 (0x30), and on
    both paths stores 14 (0x40) in the module's dictionary at 0x18 keyed by the index. 5 (0x30)
    and `time_cost` 13 (0x34) are not read there; the notify goes on whole to UI events 149 and
    151. A value kept per challenge fits `current_value`, but a record type would read the same,
    so 5 against 14 stays on AstaPS's labels.
  - `TeamMoonPhaseChangeNotify`, read, not settled: the 29960 handler (0x151AAB190) stores 5 (0x20)
    and 7 (0x1C) into the team record and raises events 2623 and 2624 for a changed 5 and 2625 for
    a changed 7, each with the old and new value. The unmapped 11 (0x18) is kept apart at 0xF0 of
    the module and only tested for zero, beside the bool 6, to open the free moon phase popup
    (0x14B533B10). Nothing tells the type at 7 from the value at 11.
  - Read only as copied, as batch 25 left them: `OnlinePlayerInfo` (the scene player list apply,
    0x148DD7630, builds the 112-byte record with 0x150694560 and keys two dictionaries, at 0xE0
    and 0x2D0 of the MP module, by the list entry's own uid, not the record's; the record holds 1
    at 0, 3 (0x6C) at 0x10, 9 (0x88) at 0x28, 7 (0x7C) at 0x24, 22 (0x78) at 0x48, 23 (0x84) at
    0x4C and `platform_type` 16 at 0x68; 4 and 6 are not copied), `ContentAuditInfo` (the 7718
    apply copies the info as one struct, `is_open` at 0x98, the content at 0xA0, `submit_count`
    at 0xA8, `audit_state` at 0xAC and `submit_limit` at 0xB0; no load of one followed by a
    compare with the other was found anywhere in the binary, and the module's own methods, from
    its method table at 0x14298F7C0, were not read past one) and `HomeExchangeWoodInfo`
    (0x151B84280 keeps each info as 0x20, 0x24, 0x18, 0x1C in a list at 0x58, sorted, then raises
    UI event 1404).
  - Not settled, the handler not reached within the budget: `ChatInfo.sequence` 15 (0x48) against
    the uint32 at 4 (0x58). The chat dispatcher (0x14E65B8D0) routes 29757 to a retcode toast and
    its success branch was not followed, nor was 28274's case (compared at 0x14E65BB5A).
  - Batch 27 resumes at `ChatInfo`'s 15 against 4 (the 29757 success branch at 0x14E65C3AE and the
    28274 case), then the profile page's methods (find them through the page's method table, as
    the player module's table at 0x14298F7C0 was found from a handler's data reference), then
    `SceneTeamAvatar` 549 against 15, `CoopChapter` 8 against 15, `ChallengeRecord` 7 against 12,
    `ActivityInfo` 6 against 15 and `TowerBriefDataNotify` 4 against 7.
- [11-29-2026] (05:17:55) `fix/player-map-mark-field-8`, static, 7.2 client: `MapMarkPoint` 8,
  left unmapped by the 11-27 batch 13 pass, is `map_layer_id` (uint32). The writer (0x1536F68F0)
  emits the uint32 at 0x28 under tag 64 after `quest_id` 7 (0x2C); the map page's add sender
  (0x14D60D6E0) fills it from its last argument, and the client's mark compare (0x14D60DB00)
  matches it with the other fields. The version dump gives it the obfuscated name of
  `GroupLinkBundle.map_layer_id`; Starlight-Protocol's 6.6 and 7.0 schemas and AstaPS number it 8
  too, so base adds it to the shared `define.proto` for every version. Official 3.4 stops at 7.
  Golden test `v72_map_mark_point_carries_the_map_layer_at_8`; the server keeps it (057, PRO-318).
- [11-29-2026] (06:33:00) `docs/proto-v72-field-audit-27`, PRO-148's batch 27: the groups batch 26
  left, in its order, then `AttackResult` and `EvtBeingHitInfo` from the fifth batch's list, read
  by static analysis of the 7.2 client with about eight reads per group. Instance offsets come from
  the single-file export. Nothing was wrong, so no override, v72 line or golden test changes.
  - `ChatInfo`, settled: `sequence` 15 (0x48). The `PrivateChatNotify` 28274 handler (0x14E65C520)
    drops a line whose `uid` 1 (0x38) is blacklisted (0x14B74D580), clones the info field for field
    (0x14D797F60) and hands it to the chat module's add (0x14EDC0CB0). That finds the partner by 1
    against the own uid, else `to_uid` 6 (0x30), and passes 4 (0x58) with the uint64 at 10 (0x50)
    to 0x14EDC2960, which keeps 4 in a dictionary keyed by 10 and raises events 880 and 863 when it
    changes; 0x14EDCAC20 tests that stored value (against 2 and 0) for the gacha gift (91) and room
    recruitment (2030) contents. So 4 is a per-entry state beside 10, not a line counter, and 15,
    the only uint32 left (`platform_type` 11 by name), is `sequence`. The `PullPrivateChatRsp`
    29757 success branch (0x14E666050) only clones each line through the same copy; 15 itself is
    not read natively.
  - `AttackResult`, settled: `attacker_id` 1 (0xAC) and `defense_id` 4 (0xA4). The hit's to-proto
    copy (0x14D13F880) writes its second argument at 0xAC and its third at 0xA4; its caller, the
    being hit event's send (0x14772C630), passes the event's 0x38 and its target id at 0x10, the
    entity the event is delivered to. The hit from proto (0x14D141200) looks both up
    (0x1531F9C40), takes the hit's owner from the 0xA4 entity and its direction as that entity's
    position minus the 0xAC entity's. The server's hit validation keys the defender on 4, so it
    reads the target where the client writes it. `is_crit` 7 (0x6C) is the only bool the copy
    writes that no client pin holds (626 at 0xB8 is not written). `attack_count` 905 (0x88),
    `critical_rand` 1564 (0xC8) and `attack_timestamp_ms` 1075 (0xD0) come from the hit's 0x238,
    0x2C0 and 0x2C4; the from-proto copies 0x88 back, hands 0xC8 only to an empty hotfix hook
    (0x14D1453C0) with the two entities and never reads 0xD0, so the three rest on the dump's
    labels.
  - `EvtBeingHitInfo`, read, fits the names: the send fills `peer_id` 1 (0x20) from a global and
    `frame_num` 9 (0x24) from the event's 0x3C. Not settled by a reader.
  - `SceneTeamAvatar`, one more read, not settled: the local avatar apply (0x1507E5F60, which the
    team builder calls for an avatar in the current scene) reads 15 (0x69) alone and sets the
    avatar entity's flag at 0x28C when it is clear; every other read in the builder tests 549
    (0x68) and 15 together. What the flag at 0x28C means was not followed.
  - Not settled, a clone and no reader reached: `CoopChapter` 8 against 15 (the
    `CoopChapterUpdateNotify` 21311 case of the coop dispatcher, 0x14EA51DA0, reaches 0x1514CACA0,
    which stores each chapter by `id` 6 through a field for field clone, 0x147F9A8A0), and
    `ChallengeRecord` 7 against 12 (the 28097 case of the dungeon dispatcher, compared at
    0x148B6347F, stores the notify whole as a clone, 0x151EE1150, at 0x10 of the dungeon module).
  - Not settled, no reader reached within the budget: `TowerBriefDataNotify` 4 against 7 (the 8853
    handler widens 4 into 0xF0 and 7 into 0x128 of the tower module, then sends a request through
    0x149BA4DE0; no `[rcx+0xF0]` or `[rcx+0x128]` getter lies in the module's code range,
    0x149B98000 to 0x149BB8000), `ActivityInfo` 6 against 15 (the day start getter's callers,
    0x14A077800 among them, read only 0x8C) and the profile page (the opener 0x150AA9170 has one
    data reference, 0x142CD8848, in a method pointer table whose neighbours, 0x150AB7830 and
    0x150AB4C30, are static helpers of another class, not the page's methods).
  - Batch 28 resumes at the avatar entity's flag at 0x28C (its other writers and readers, to tell
    549 from 15), where a client-built hit sets its 0x238, 0x2C0 and 0x2C4 (for 905, 1564 and
    1075), the tower page's reads of the tower module's 0xF0 and 0x128, then the groups no batch
    has settled: `HomeExchangeWoodInfo` 2 against 14 (the list at 0x58 that 0x151B84280 fills),
    `TeamMoonPhaseChangeNotify` 7 against the unmapped 11 (the listeners of UI event 2625),
    `DungeonChallengeFinishNotify` 5 against 14 (UI events 149 and 151), `DungeonReviseLevelNotify`
    3 against 12, `OnlinePlayerInfo`'s record readers, `SocialDetail` 3, 7, 10, 14, 37 and 38,
    `FriendBrief` 4, 12, 14 and 16, `ContentAuditInfo`, `HomeLimitedShopInfo` and
    `GetPlayerTokenRsp`'s strings.
- [11-29-2026] (06:54:53) `docs/proto-v72-field-audit-28`, PRO-148's batch 28: the groups batch 27
  left, in its order, read by static analysis of the 7.2 client with about eight reads per group,
  then settled where no reader was reached by the dump's obfuscated field names. The dump gives
  every field of one real name the same obfuscated name in every message (the method the `dump`
  overrides already use), so a field that shares its obfuscated name with fields of other
  messages carries a name all of them have in official 3.4. Instance offsets come from the
  single-file export. Nothing was wrong, so no override, v72 line or golden test changes.
  - Already pinned, the partial line was stale: `TowerBriefDataNotify` 4 and 7 (`client`, the 6.7
    handler's store order; `TowerAllDataRsp`'s 257 (0x54) and 5 (0x68) fill the same module
    slots, 0xF0 and 0x128, in its handler 0x149BA83D0), `CoopChapter` 8 and 15 (`client`, the
    co-op page row's endings template, 11-27), `DungeonReviseLevelNotify` 3 and 12 (`client`, the
    level readers of 0x2B4), `SocialDetail` 37 and 38 (`client`, the profile converter's medal and
    clear time), `TeamMoonPhaseChangeNotify` 7 (`client`, beside the unmapped 11) and
    `InvestigationMonsterInfo.is_area_locked` 3, which is mapped.
  - `AttackResult`, settled: `attack_timestamp_ms` 1075 (0xD0). The hit to-proto copy
    (0x14D13F880) writes the hit's 0x2C4 at 0xD0 and its 0x2C0 at 0xC8. The client hit builder
    (0x14D145FF0) sets 0x2C4 to the difference of two 64-bit tick counters times 0.0001, 100 ns
    ticks in milliseconds. `attack_count` 905 against `critical_rand` 1564 is not settled: no
    writer of the hit's 0x238 or 0x2C0 lies in the hit code (0x14D0C0000 to 0x14D160000) besides
    the from-proto copy, and neither field shares its obfuscated name.
  - `DungeonChallengeFinishNotify`, settled: `challenge_record_type` 5 and `current_value` 14.
    5 shares its obfuscated name with `ChallengeRecord`'s 7, and 4 (settled by its reader in
    batch 26) shares `challenge_index`'s with `ChallengeRecord`'s 11; in official 3.4 the two
    messages share only `challenge_index` and `challenge_record_type`. 13 shares `time_cost`'s
    with `FallPlayerInfo` 5 and `CustomDungeonResultInfo` 10, so 14 is the one uint32 left.
    `ChallengeRecord` follows: 7 is `challenge_record_type`, 9 `challenge_id` (shared with 26
    messages), so 12 is `best_value`, as its two `dump` overrides say.
  - `HomeExchangeWoodInfo`, settled: `wood_id` 13, `exchanged_count` 2, `exchange_limit` 14. 13
    shares its obfuscated name with `HomeExchangeWoodReq`'s 2, the request's only uint32, and 2
    with `HomeExchangeWoodRsp`'s 7, the other name the reply shares with the info in 3.4; 14 is
    the uint32 left. The 5942 reply handler (0x151B845F0) only hands 0x1C to 0x27 to UI event
    1405 and asks for the info again.
  - `ContentAuditInfo`, settled: `submit_limit` 5 and `submit_count` 3. 5 shares its obfuscated
    name with `NicknameAuditConfigNotify` 13 and `SignatureAuditConfigNotify` 9, whose only
    uint32 is `submit_limit`.
  - `OnlinePlayerInfo`, settled: `player_level` 3 (shared with `HomeGroupPlayerInfo` 8, whose other
    uint32 is the uid at 1), `avatar_id` 4 (shared with 42 messages), `world_level` 7 and
    `name_card_id` 9 (with `SetNameCardReq`'s only uint32); the strings `nickname` 2,
    `signature` 11 and `psn_id` 13 and `profile_picture` 12 the same way. 6 shares no name; the
    type is shared and 7.2 numbers it as 3.4 does. 8 against 15 is not settled (both share
    `online_id`'s messages only).
  - `SocialDetail`, settled: `level` 3, `world_level` 7, `param` 10 (16 of the 19 named messages
    sharing it have a `param`) and `name_card_id` 14. `FriendBrief`, settled: `level` 3,
    `avatar_id` 4, `world_level` 5, `param` 8 and `name_card_id` 13. `FriendBrief`'s 12, 14 and
    16 and its source bools 25, 26 and 30 share no named message, so they stay on the dump's
    labels.
  - `ActivityInfo`, settled: `begin_time` 6 (19 named messages, `ActivityScheduleInfo` 4 among
    them) and `end_time` 15 (27). `MapMarkPoint`, settled: `monster_id` 5 and `quest_id` 7.
  - `SceneEntityMoveNotify`, settled: `entity_id` 15 (99 of 100 named messages), `scene_time` 1
    (13 of 13, `SceneTimeNotify` among them) and `reliable_seq` 2, the uint32 left.
  - `HomeLimitedShopInfo`, settled: `djinn_pos` 14 (shared with `HomeSceneArrangementInfo` 14) and
    `djinn_rot` 7. Its three fixed32 times at 1, 3 and 5 share no name and have no native
    handler, not settled.
  - `GetPlayerTokenRsp`'s strings, settled: `account_uid` 5 (shared with the request's 9, which
    the gate decodes as the SDK's numeric account id), `token` 6 (shared with `PlayerLoginReq` 1,
    which the gate matches against the issued token), `client_ip_str` 1508 (shared with the
    request's 6; the other names both have in 3.4 are taken), `country_code` 1847 (shared with
    the request's 8 and `PlayerLoginReq` 1719; `birthday` is 1417's) and `msg` 13 (shared with
    `GmTalkRsp` 2). `server_rand_key` 477 and `sign` 208 rest on the ticked login checks, which
    fail if either moves. `client_version_random_key` 658 and `secret_key` 8 are not settled.
    The 27808 handler (0x1507E6370) is a thunk into the packed section, so no reader was read.
  - Not settled within the budget: `SceneTeamAvatar` 549 against 15. The flag at 0x28C of the
    avatar entity has no load in the entity code (0x151800000 to 0x151900000; the two hits
    there, 0x15189D140 and 0x15189EE00, are another class), and neither bool shares a name.
    `TeamMoonPhaseChangeNotify` 11: UI event 2625 is raised only by the handler and the queue
    drain 0x151AA9B70; no native listener.
  - `MassiveEntityElementOpBatchNotify`, a gap: the server decodes the client's notify and sends
    it again, so the four fields v72 leaves unmapped (the int32s 1 and 8, the uint32s 6 and 10)
    never reach the scene. In 3.4 they are `source_element_type`, `reaction_source_type`,
    `user_id` and `op_idx`, and the fifth batch's live bodies carried the sender's uid at 6. The
    class's methods sit at 0x14E3F2350 to 0x14E3F32C0 (cmd id getter 0x14E3F3D30, method table
    0x142C04A98); its handler was not reached.
  - Batch 29 resumes at the `MassiveEntityElementOpBatchNotify` handler (through the method table
    at 0x142C04A98 and the scene dispatcher's 3101 case), then `AttackResult` 905 against 1564,
    `SceneTeamAvatar` 549 against 15, `FriendBrief` 12, 14 and 16, `OnlinePlayerInfo` 8 against
    15, `GetPlayerTokenRsp` 658, `HomeLimitedShopInfo`'s three times and
    `TeamMoonPhaseChangeNotify` 11.
- [11-29-2026] (07:12:50) `fix/proto-v72-massive-element-op-fields`, PRO-148's batch 28 gap:
  `MassiveEntityElementOpBatchNotify`'s four unmapped fields, read by static analysis of the 7.2
  client and mapped by `client` overrides with the golden test
  `v72_massive_element_op_keeps_the_reaction_source_user_element_and_op_index`.
  - The 3101 class's parser (0x14E3F2670) is plain: tag 8 (field 1) to the int32 at 0x24, 16 (2)
    to 0x38, 48 (6) to the uint32 at 0x34, 64 (8) to the int32 at 0x28, 80 (10) to the uint32 at
    0x30, 104 (13) to 0x2C and 125 (15) to the float at 0x20, all unmasked.
  - `source_element_type` 8: the massive hit builder (0x14D144700) copies 0x28 into the hit's
    0x324, a field of the client's element type enum (None, Fire, Water...), and the handler
    (0x14BDB2E30) hands it to the shape query. `reaction_source_type` 1 is the other int32 left;
    neither the handler nor the builder reads 0x24.
  - `op_idx` 10: the handler passes 0x30, with the attacker id at 0x2C, into the `MASSIVE_SYNC`
    event (0x150040B20) of every massive entity the shape hits. `user_id` 6: 0x34 is not read by
    the handler; the fifth batch's live bodies carried the sender's uid there.
  - Before this, the four rode through to 7.2 peers as unknown fields of the same numbering and
    were lost to other versions. Official 3.4 `onMassiveEntityElementOpBatchNotify` sets `op_idx`
    from `Scene::getNextMassiveEntityOpIndex` (a per-scene count from 0) and neither fills nor
    checks `user_id`; world-combat now stamps the same count (043, 11-29).
  - Batch 29 resumes at `AttackResult` 905 against 1564, then `SceneTeamAvatar` 549 against 15,
    `FriendBrief` 12, 14 and 16, `OnlinePlayerInfo` 8 against 15, `GetPlayerTokenRsp` 658,
    `HomeLimitedShopInfo`'s three times and `TeamMoonPhaseChangeNotify` 11.
- [11-29-2026] (07:35:43) `feat/world-gadget-client-gadget-fields`, static, 7.2 client:
  `EvtCreateGadgetNotify` gains `target_lock_point_index_list` 763 (048). The 3100 class's static
  constructor (0x1507751B0) builds its two packed uint32 list codecs with tags 0x17DA (763) and
  0x1802 (768, `target_entity_id_list`); `ClientGadgetInfo`'s (0x147561730) are 0x42 (8) and 0x4A
  (9). The version dump gives 763 the obfuscated name of `ClientGadgetInfo` 9 and no other field,
  and AstaPS names 763 the same. The class's writer (0x1507751F0) emits every field at the number
  the dump gives it: the messages 1496 and 2006 and the scalars 6, 11, 762, 1255, 1480, 1945 and
  2028 among them. No reader of either list was reached. Golden tests
  `v72_evt_create_gadget_notify_carries_the_lock_points_at_763` (seen failing first) and
  `v72_client_gadget_info_carries_the_lock_points_at_9` (already mapped, now pinned).
  - Not mapped, no base name: the create's 2006 and 2028 share their obfuscated names only with
    `ClientGadgetInfo` 10 and 11 and with Beyond messages that have no base name (10's type is a
    pair of the official, custom or sub-blueprint source enum and a uint32), so neither message
    gains them; an Open Shen name needs a client reader first.
  - Not mapped, no reader: 762, 1255, 1480 and 1496 share their obfuscated names with
    `ServantInfo.born_slot_index`, `SceneMonsterInfo.init_pose_id`, `AbilityIdentifier.local_id`
    and `AbilityAppliedAbility.ability_name`, but base's create has none of them (official 3.4's
    neither) and the server reads none; a forwarded create keeps them as 7.2 unknown fields.
  - Not mapped, no name: 6 and 1945 are uint32s the dump leaves obfuscated (6's name occurs only
    here, 1945's only on other unnamed fields; AstaPS has 1945 unnamed and no 6), and 11 is the
    bool the 11-26 entries took for async load, which nothing here reads. All three stay 7.2
    unknown fields.
- [11-29-2026] (09:30:00) `feat/world-scene-combat-raw-payloads`, the combat payloads v72 left
  `Raw`, numbered by static analysis of the 7.2 client (039's forwarding needs their entity ids;
  logged 7.2 bodies of 9, 10, 12, 13 and 19 had matched the single-file export, which alone is not
  enough under input 1).
  - The received combat invoke switch (0x14BDADDE0) maps each argument to its class (asserting the
    type each class's clone allocates) and reads the entity id at a fixed offset; each class's
    writer gives the field number of that offset and of the Vectors. All 7.2 arguments go out
    through one sender (0x14772AF50): `TO_ALL` for a hit, `TO_ALL_EXCEPT_CUR` for the rest.
  - Typed in v72 (`overrides.json`, source client): `EvtSyncEntityPositionInfo` (8: pos 1,
    face_angle_compact 13, entity_id 10, normalized_time_compact 8, state_hash 9),
    `EvtCombatSteerMotionInfo` (9: pos 3, velocity 5, face_dir 8, entity_id 14),
    `EvtCombatForceSetPosInfo` (10: target_pos 9, entity_id 3), `EvtCompensatePosDiffInfo` (11:
    cur_pos 12, cur_hash 4, entity_id 3, face_angle_compact 8, normalized_time_compact 15),
    `EvtMonsterDoBlink` (12: target_pos 2, target_rot 14, entity_id 8), `EvtFixedRushMove` (13:
    animator_state_id_list 15, target_pos 14, override_collider 11, entity_id 2),
    `EvtSyncTransform` (14: entity_pos 2, entity_rot 14, the Vector its handler turns from degrees
    into a quaternion, entity_id 6), `EvtGrapplingHookMove` (18: override_collider 15, target_pos
    4, animator_state_id_list 6, entity_id 12). The two normalized times share an obfuscated name.
  - Left unmapped (unknown fields, forwarded as received): `EvtCombatForceSetPosInfo` 1 and 7 (two
    uint32s, `collider_entity_id` and `ice_id` in an unread order), the speeds and flags of 13 and
    18, and `EvtSyncTransform` 13 (a message base lacks).
  - Base (the "Base gaps" rule, for 039's forwarding): `CombatTypeArgument` 19 to 22 and 24 to 27
    under the client's enum names, and the payloads the switch reads, each with only `entity_id`:
    `EvtSpecialMotionInfo` (19, at 14), `EvtFixedAvatarFlashMove` (20, at 11),
    `EvtMultiOverrideAnim` (21, at 5), `InterpolateMoveInfo` (24, already at 1),
    `EvtDieAnimatorChange` (25, at 14), `EvtAvatarTransferByServer` (26, at 3) and
    `EvtMonsterDisturberSyncInfo` (27, at 12); names in `names.toml`.
  - Not forwarded: 22 (`DEBUG_SYNC_MOTION`), no case in the received switch; 17 (skill anchor)
    has none either and stays server-side as in 3.4; 23 is not in the 7.2 enum.
  - Golden tests, seen failing (`Raw`) before the overrides:
    `v72_movement_combat_payloads_take_the_client_numbering`,
    `v72_post_3_4_combat_payloads_read_their_entity_ids`,
    `v72_logged_steer_blink_force_set_pos_rush_and_special_motion_bodies_decode_typed`. Generator
    `--check` clean. In-game: WLD-72's two co-op checks, not run.
- [11-29-2026] (14:30:00) L28-5: `GCGGetArenaScheduleInfoReq` is 28600, not 26854. The arena
  page is created, filled with a null reply, then sends the empty 28600 (sender 0x1505C7D30, called
  from the open-page switch 0x150F2A730), and the 27786 handler fills that same page class;
  26854 is `GCGGetReplayListReq` (empty in the dump, sent by the replay page), left unmapped.
  The 11-26 entry's 26854 was the wrong empty request. Override and golden test changed.
- [11-29-2026] (15:10:00) Correction to the 11-28 1537 entries: the stock 7.2 client registers
  `PlayerApplyCreateBlueprintResultNotify` 1537 but its listener (`GEJJFABBMBL`) has no case for
  it, so the notify is dropped (in-game L28-2); 0x151B74D90 is not reached for it. The override's
  evidence text says so now. The field numbers stand.
- [11-29-2026] (12:40:00) PRO-118: `CombineRsp.total_return_item_list` at 3 and
  `total_extra_item_list` at 11. The parser (0x14A6FE4B0) reads six `ItemParam` lists: 6, 9 and 12
  as mapped, and 3, 11 and 5. The handler (0x153CBBCE0) multiplies 6 by `combine_count`, then
  adds 3, 11 and 5 in that order as identical bonus lines, then 12 plainly. The 7.2 client
  cannot tell the three apart, so return and extra take the first two in the order base and 3.4
  both list them, and 5, the list 3.4 lacks, stays unmapped; the assignment is a pick, not a
  reading. The server already fills both lists as official `onCombineReq` does. Golden test
  `v72_cook_and_combine_read_their_recovered_fields` seen failing on the old tree (3 and 11 left
  unknown), green on the regenerated one. In-game: PRO-118's Mona and Sucrose check, not run.
- [11-29-2026] (13:00:12) `docs/proto-v72-field-audit-29`, PRO-148's batch 29: the groups batch 28
  left, in its order, read by static analysis of the 7.2 client, a few server-filled replies read
  by their handlers, then the obfuscated name test run over every same-typed group at once.
  Instance offsets come from the single-file export. Nothing was wrong, so no override, v72 line
  or golden test changes.
  - `AttackResult` 905 against 1564, not settled: the client hit builder (0x14D145FF0) sets neither
    the hit's 0x238 nor its 0x2C0, and the one store at 0x2C0 in the hit code (0x14D14ED20) is a
    setter of another class (0x14D14E4D0, keyed by a config id). World-combat's damage attenuation
    reads `attack_count`, so a swap would change hit damage.
  - `SceneTeamAvatar` 549 against 15, not settled, no new reader. The server fills both from one
    state (the current avatar is the only one not hidden), so a swap would show only mid-switch.
  - `OnlinePlayerInfo`, settled: `online_id` 8. Its obfuscated name is shared with
    `CrucibleBattleUidInfo` 4, `GadgetPlayUidInfo` 10 and `ExpeditionAssistInfo` 4, whose only
    string in 3.4 beside the nickname is `online_id`; 15's name occurs in none of them, only in
    slots 3.4 lacks (`FriendBrief` 31, `SocialDetail` 29, `PlayerLoginReq` 1492).
  - `GetPlayerTokenRsp`, settled: `secret_key` 8 shares its obfuscated name with `RegionInfo` 23,
    `secret_key` in 3.4. 658, 477 and 208 are the only strings sharing no name, and the ticked
    login checks pin `server_rand_key` 477 and `sign` 208, so 658 is
    `client_version_random_key`. The unmapped 1745 shares its name with the request's 1300, and
    3.4's request has no `client_version_random_key`. `account_type` 2 shares its name with
    `PlayerLoginReq` 12 and the request's 15; the dump's `account_type` on the request's 793
    carries a name 58 other fields share, mostly strings, so that label is the dump's error.
  - Not settled, no shared name and no reader reached: `FriendBrief` 12, 14 and 16 (the server
    fills only 12; FEA-81's unticked "Last online" check would show a swap),
    `HomeLimitedShopInfo` 1, 3 and 5, and `TeamMoonPhaseChangeNotify` 11, which the dump lacks.
  - `ChangeGameTimeRsp`, settled by its reader: the 4965 handler (0x1507EC580, case of
    0x150809C20) takes `cur_game_time` 6 (0x18) modulo the day's length in seconds, turns it into
    hours and adds `extra_days` 5 (0x1C) times 24; a nonzero `retcode` 11 (0x20) takes the toast.
  - `CodexDataFullNotify` and `SetCodexPushtipsReadRsp`, read, consistent: the 26852 handler
    (0x152CA98C0) stores 8 (0x2C) at 0x78 and 15 (0x28) at 0x7C of the codex module, and the 3881
    case of 0x152CA9700 stores the reply's 3 (0x18) at 0x78 and 1 (0x1C) at 0x7C on success, so
    the two type ids and the two codex ids pair as v72 maps them. Which slot is the type rests on
    the reply's 3 sharing its name with `QueryFilter` 8.
  - `PersonalLineAllDataRsp`, settled by name: `legendary_key_count` 2 shares its obfuscated name
    with `RedeemLegendaryKeyRsp` 12 and 7 is the uint32 left. The 24543 handler (0x153484180)
    reads only the three lists and the retcode.
  - Read, not settled: the `PingRsp` 25763 handler (0x15122CCE0) reads no field, and the
    `PlayerCookRsp` 8867 handler (0x1507E5480) hands the whole reply to UI event 574. The reply's 1
    and 14 share their names with the request's 4 and 12 pairwise, which 3.4 cannot tell apart.
  - Level-up replies, settled by names a reader pinned: `ReliquaryUpgradeRsp`'s `old_level` 7 and
    `cur_level` 15 (the result screen's level difference) carry the obfuscated names that
    `AvatarUpgradeRsp` 5 and 12, `WeaponUpgradeRsp` 4 and 5, `AvatarSkillUpgradeRsp` 3 and 5 and
    `AvatarSkillChangeNotify` 3 and 1 carry.
  - Deaths, settled: `WorldPlayerDieNotify`'s `monster_id` 8 and `gadget_id` 4 are the oneof the
    death info builder reads by case (8 the monster), and `DungeonPlayerDieNotify`'s 13 and 6 carry
    the same names. Its `wait_time` 11 shares a name with `RoutePointChangeInfo` 10 (`wait_time`,
    a float there) and `revive_count` 1 with `DungeonDieOptionRsp` 10.
  - `DungeonSettleNotify`, settled: `use_time` 7 by name (37 fields, `RoleCombatSettleInfo` 12
    among them), `close_time` 11 by `ShowCommonTipsNotify` 14 and, with `result` 9, by batch 19's
    settle pages, so `create_player_uid` 5, which shares only `PlayerEnterSceneNotify`'s 957 (a
    slot 3.4 lacks), is the uint32 left.
  - `SceneMonsterInfo` `title_id` 15 and `special_name_id` 16 rest on WLD-299's ticked check (the
    named monster's overhead name); 9, 11, 19 and 20 share no name. The shield bars'
    `max_shield` (`AbilityMixinShieldBar` 5, `AbilityMixinElementShield` 9) shares a name with
    `AbilityMixinGlobalShield` 8, and `max_shield` is the one float all three have in 3.4, as
    their `dump` overrides say.
  - The name test over every same-typed scalar group of two or more fields in the v72 messages
    the single-file export reaches, 1913 fields of 556 messages: 290 are client-pinned, 1037 carry
    the 3.4 name that at least four in five of the messages sharing their obfuscated name have
    (no rival half as common), and 32 more carry the obfuscated name of a client-pinned field of
    the same v72 name. No field carries the obfuscated name of a client-pinned field of another
    name. The fields where the 3.4 majority named something else were all slots 3.4 lacks
    (`xbox_id`, `BattlePassSchedule.is_viewed`, already pinned through the notifies' copier,
    `HomeBlueprintInfoNotify` 10), names shared across types (`DungeonCandidateTeamInfoNotify`
    `match_type` 9 with fourteen match type enums, `OneoffGatherPointDetectorData` 7 with
    `MapMarkPoint.map_layer_id` 8) or the request label above.
  - Open after it: 554 fields; with the reads above, 71 groups hold two or more open fields, one
    of them at least filled by the server (some read by earlier batches without a pin). Batch 30
    resumes, combat and play first, at `AttackResult` 905 against 1564 (a reader of the hit's
    0x238 outside the hit code), `SceneMonsterInfo` (9, 11, 14, 17, 19, 20, 21; bools 7 and 22),
    `SceneGadgetInfo` (7, 11, 21, 22, 26), `SceneEntityInfo` 17 against 18, `AbilityIdentifier` 14
    against 3, `AbilityMixinRecoverInfo` 1 against 2, `ClientGadgetInfo`, `VehicleLocationInfo`'s
    hp pair, `TowerLevelStarCondData`'s bools, `SceneAvatarInfo` 22 to 26, `SceneFishInfo`,
    `DailyDungeonEntryInfo` and `DungeonEntryToBeExploreNotify`, `Quest` 7 against 8, then the
    activity settles and details (`CrystalLinkDungeonSettleInfo`, `PacmanSettleInfo`,
    `SalvageChallengeInfo`, `LuminanceStoneChallengeActivityDetailInfo`, the find hilichurl,
    flight, treasure map, fungus and char amusement groups), the gacha groups (`DoGachaRsp`,
    `GachaInfo`, `GachaWishRsp`, `GachaItem`; FEA-23's ticked checks show the wish item and a
    1/1 path, which no swap of progress and max would change),
    `PlayerCookRsp`, `GetBattlePassProductRsp`, `ShopGoods`, `HomeLimitedShopGoods`, and last the
    social, login and region groups.
- [11-29-2026] (13:22:15) `docs/proto-v72-field-audit-30`, PRO-148's batch 30: the groups batch 29
  left, combat and play first, read by static analysis of the 7.2 client, by the obfuscated names
  the dump shares across messages and, for client-sent fields, by the server's logged 7.2 bodies
  (`CombatInvocationsNotify` from the 7.2 client). Instance offsets come from the single-file
  export. Nothing was wrong, so no override, v72 line or golden test changes.
  - `AttackResult`, settled by the logged hits: `attack_count` 905 and `critical_rand` 1564. Of
    4557 client-sent hits, 1373 carry 905, always 1 to 9 and rarer the higher (468 ones, 22
    nines), a per-target hit count. 1564 is in every hit, 0 to 9999, and `is_crit` follows it:
    96 of the 250 hits under 500 crit, 16 of the 4307 above, the shape of a roll against the
    attacker's crit rate in ten thousandths (5% base). Swapped, crits would follow the count.
    No native reader of the hit's 0x238 was found: no getter, setter or increment of it outside
    the from-proto copy, and the byte stores at 0x1E9 around 0x14D63D5E0 to 0x14D64C250 were not
    tied to the hit.
  - `AbilityIdentifier`, settled by the same bodies: `ability_caster_id` 14 and
    `modifier_owner_id` 3. 14 is in every client-sent identifier (4617) and equals the hit's
    `attacker_id` whenever 3 is absent; 3 appears only beside `instanced_modifier_id` (2570) and
    never without it, as an owner of a modifier would.
  - `EvtSetAttackTargetInfo`, settled by its logged bodies: `attack_target_id` 4 holds avatar
    entity ids while `entity_id` holds the monster, and `select_point_index` 1 is 9999 in 619 of
    1786. `SceneMonsterInfo.attack_target_id` 17 carries 4's obfuscated name, so it is settled too.
  - `ClientGadgetInfo`, settled by name: `camp_id` 1, `camp_type` 2 and `is_peer_id_from_player`
    7 share their obfuscated names with `EvtCreateGadgetNotify`'s 14, 5 and 914, all pinned by the
    7.2 client's logged creates (the camp id, a 2 in every packet, a true in every packet), so 6
    is `async_load`, the bool left. `SceneGadgetInfo.prop_owner_entity_id` 22 shares the create's
    3 (client-pinned), settled.
  - `SceneAvatarInfo`, settled by name: `anim_hash` 22 shares `AvatarChangeAnimHashReq` 4 and
    `AvatarChangeAnimHashRsp` 6 (each the only uint32 beside the guid and retcode; 3.4's
    `anim_hash`), `trace_effect_id` 23 shares `AvatarChangeTraceEffectRsp` 14 and
    `AvatarChangeTraceEffectReq` 6 (their only uint32s), `weapon_skin_id` 24 shares
    `AvatarChangeWeaponSkinRsp` 4 (its only uint32), and `voice_id` 26 is the uint32 left. 25 is a
    message.
  - `Quest`, settled by name: `quest_config_id` 7. `ChildQuest` has three uint32s, sharing
    `Quest`'s names at 1, 2 and 7, and 3.4's two messages share `quest_id`, `state` and
    `quest_config_id`; 8 is `start_game_time`, the uint32 left.
  - Dungeon entries, settled by name: the obfuscated name at `DailyDungeonEntryInfo` 14,
    `DungeonEntryToBeExploreNotify` 15 and `GetDungeonEntryExploreConditionReq` 4 is the only one
    3.4's three messages share, `dungeon_entry_config_id`; the notify's 6 and the request's 5
    share the other name those two have in 3.4 (`scene_id` is the name 91 fields share), so 6 is
    `dungeon_entry_scene_point_id`, and the daily info's 15 is `dungeon_entry_id`, as v72 maps
    them all.
  - Activity details, settled by name: `FindHilichurlDetailInfo` 6, `FlightActivityDetailInfo` 3
    and `TreasureMapActivityDetailInfo` 5 share the one name 3.4's three have in common,
    `min_open_player_level`; flight 2 and treasure 4 share `preview_reward_id`, the other name
    those two share. Find hilichurl 1 (`day_index`) and 5 (`content_close_time`) share their names
    with the 3.4 messages of those names, so 2 is `player_day_index`; treasure 3
    (`treasure_close_time`) is the open uint32 left. `LuminanceStoneChallengeActivityDetailInfo`
    `best_score` 4 shares 3.4's `best_score` in 28 fields, so 2 is `current_stage_id`.
    `CharAmusementInfo` 1 shares `InBattleFleurFairInfo` 3, whose only name in common with it in
    3.4 is `preview_stage_index`; with `level_id` 3 and `stage_id` 5 shared widely, 2 is
    `total_cost_time`. `FungusDetail` `fungus_id` 1 shares `FungusFighterMonsterDetail` 1 and
    `name_id` 2 `EvtAnimatorParameterInfo` 2; `FungusTrainingProgressDetail` `cur_round` 2 shares
    `RogueDiaryProgress` 5, so 6 is `total_used_time`.
  - Settles, settled by name: `CrystalLinkDungeonSettleInfo.final_score` 3. Its unmapped 5 and
    mapped 6 share the sumo gallery's 2 and 3, and 3.4's two messages share only the kill counts,
    so 3 is the score; `PacmanSettleInfo` 3 carries the same name, so its 2 is
    `killed_monster_num`. Which of 5 and 6 is the elite count is not settled (the server fills
    6 as elite).
  - `SalvageChallengeInfo`, settled by the dump's oneof: `boss_challenge_id` 12 is the oneof's only
    uint32 (beside the bundle and score messages), as in 3.4, so 1 is `challenge_type`.
  - Gacha, settled by the handlers and FEA-23: the `GachaWishRsp` 25996 handler (0x148994B60, case
    of 0x14899FCC0) passes 13, 10, 15, 1 and 6 to the banner setter (0x147BC7A10), which finds the
    banner by the first and stores 15 at 0x9C, 1 at 0x84 and 6 at 0x94 of its record. The
    `DoGachaRsp` 6373 handler (0x14899E350) checks the path only when 13 (0x44) is 302 or 500, the
    weapon and chronicled types, so 13 is `gacha_type`, finds the banner record by it, and
    compares the record's 0x9C, 0x84 and 0x94 with 8, 1 and 2. FEA-23's ticked check saw the path
    show 0/1 after the wish item came: the server sends 1 as max every time, so the dialog's
    count is the slot the server's progress lands in. So `wish_item_id` (15, 8), `wish_progress`
    (1, 1) and `wish_max_progress` (6, 2) hold in both replies, and `GachaInfo`'s 34, 1018 and 636
    carry those three obfuscated names.
  - Not settled, no reader reached within the budget: `SceneMonsterInfo` 9, 11, 19, 20, 21 and
    the bools 7 and 22 (the 11-22 pass saw the appear copy take 7, 14 and 19 into the monster
    record; 0x15116FBD0, the monster's config apply, reads none of them), `SceneGadgetInfo` 7, 11
    and 26, and 21 against `SceneMonsterInfo` 14 (each carries the other's name, nothing pins
    either), `SceneEntityInfo` 17 against 18 (no shared name; of the two code sites loading 0x8C and
    0x98 close together, 0x14F0811E0 is another class and 0x1490E82B0 was not read),
    `AbilityMixinRecoverInfo` 1 against 2 (its parser,
    0x150152930, keeps the source in one boxed slot at 0x20 with its case at 0x60, 1 or 2; the
    applier was not found, and every logged body is server-built), `VehicleLocationInfo` 5
    against 9 (the `ScenePlayerLocationNotify` 20584 handler, 0x148DD7EC0, keeps each vehicle
    entry whole and reads no float of it), `TowerLevelStarCondData` 2 against 15 (the 27584
    handler, 0x149BA9830, stores the list at 0x58 of the tower module and raises UI event 626;
    the HUD listener was not reached) and `SceneFishInfo` 2, 4 and 5 (no shared names).
  - Batch 31 resumes at the gacha groups left (`GachaItem` 14 against 15, `GachaInfo`'s strings,
    `GetGachaInfoRsp`, `DoGachaRsp`'s counts and costs, for which the record setter 0x147BC8980
    takes the reply's uint32s in one call), then `PlayerCookRsp`, `GetBattlePassProductRsp`,
    `ShopGoods`, `HomeLimitedShopGoods`, the social, login and region groups, and last the
    unsettled scene groups above (`SceneEntityInfo` 17 against 18 through the
    `SceneEntityMoveNotify` handler's sequence compare, which should read the slot the appear
    path fills from 18).
- [11-29-2026] (17:30:00) L29-3 and L29-7 (protocol 7c80135): `GCGArenaScheduleDetailInfo`'s
  `schedule_end_time` at 12 (writer 0x148446290, tag 96; the arena page counts down to it), and
  the Theater's season detail, base `RoleCombatScheduleDetail` (`schedule_id`, `end_time`) on
  `RoleCombatOpenPageRsp.combat_detail`, mapped on 28867 at 11 with the season at 1 and its end
  at 15 (parser 0x14C002D00, tags 8 and 120; the enter page counts down to 15). Overrides,
  `names.toml`, goldens and the base lock; generator `--check` clean. 163, the detail's other
  fields and its notify stay unmapped.
- [11-29-2026] (13:58:00) `docs/proto-v72-field-audit-31`, PRO-148's batch 31: the gacha groups
  batch 30 left, then the cook, battle pass product, shop, ping, authkey, region port and home
  wood groups, read by static analysis of the 7.2 client, by the obfuscated names the dump shares
  across messages, by the server's logged 7.2 request bodies and by ticked checks. Instance
  offsets come from the single-file export. Nothing was wrong, so no override, v72 line or golden
  test changes.
  - Gacha, settled by the wish path: the `DoGachaRsp` 6373 handler (0x14899E350) passes the
    reply's uint32s to the banner record setter (0x147BC8980), which finds the record by 12 and
    stores 13 at 0xA8, 9 at 0x74, 5 at 0x70, 11 at 0x6C, 6 at both 0x78 and 0xA0, 3 at 0xB0, 7 at
    0x88, 489 at 0x8C, 8 at 0x9C, 1 at 0x84 and 2 at 0x94. The `GetGachaInfoRsp` list apply
    (0x147BC6330) fills the same record from `GachaInfo`: 5 at 0xA8, 13 at 0x74, 3 at 0x70, 12 at
    0x6C, 1 at 0x78 and 0xA0, 8 at 0xB0, 15 at 0x88, 2039 at 0x8C, 34, 1018 and 636 as batch 30
    read, `schedule_id` 4 at 0x98 as the key, 2 at 0xAC, 1859 and 514 at 0x82 and 0x83. The wish
    sender (0x147BCA1E0) takes the cost item from 0x74 (0x147BCAC00) and needs 0x70 of it for one
    wish and 0xA0 for ten, so `cost_item_id` (13, 9), `cost_item_num` (3, 5) and
    `ten_cost_item_num` (1, 6) hold; it refuses a wish on type 100 past 0xB0, so
    `left_gacha_times` (8, 3) holds; and it subtracts 0x8C from the type's daily limit under the
    restrict flags (0x147BC74C0), so `cur_schedule_daily_gacha_times` (2039, 489) holds. The
    setter compares `gacha_times` 15 with the pending wish's count (1 or 10) and 12 and 13 with
    the pending schedule and type. `daily_gacha_times` 156 shares `GetGachaInfoRsp` 9's name and
    `gacha_sort_id` 2 is the one `GachaInfo` uint32 without a `DoGachaRsp` name, as in 3.4.
    `make_win_50_50` 462 rests on FEA-18's ticked Capturing Radiance check. The sender asks for
    an Epitomized Path first when type 302 has 514 set and no wish item; 514 stays unmapped.
  - `GachaInfo`'s strings, by ticked checks only: the list apply copies all seven into separate
    record slots and no reader was reached. FEA-12's Details page and FEA-27's History open the
    pages the server sends at 9 and 1518 and at 7 and 414 (each pair holds one url), and the
    banners render from 14, 11 and 366, so whichever slot the client reads holds the right kind.
  - `PlayerCookRsp`, settled by the logged requests: in the four 7.2 `PlayerCookReq` bodies (all
    manual cooks of unmastered recipes, so one dish each) 12 is always 1 and 4 takes 1 and 2, so
    12 is `cook_count` and 4 `qte_quality`; the reply's 14 and 1 carry those two names.
  - `GetBattlePassProductRsp`, settled by name: 1 shares the name of the request's only field
    (12, sent as 1 when the purchase page opens), `battle_pass_product_play_type`; 15 is
    `cur_schedule_id`.
  - `ShopGoods.bought_num` 15, settled by its reader: the bought getter (0x14B678200) returns
    0x4C, which the buy count cap (0x148992780) subtracts from `buy_limit`. `HomeLimitedShopGoods`
    4 shares its name. Not settled: `goods_id` 1 (the goods lookup, 0x148987A90, is a dictionary
    filled elsewhere), `min_level` 4 against `max_level` 12 and the discount times 478 and 984
    (no reader reached; logged `BuyGoodsReq` bodies only echo the server's goods).
  - `PingRsp` and `GetAuthkeyRsp`, settled by the logged requests: the 7.2 `PingReq` carries a
    unix time at 13 and frame rates at 2 and never sets 14, and `GetAuthkeyReq` carries
    `auth_appid` 2 (`webview_gacha`, `ugc_login`), `authkey_ver` 9 = 1 and `sign_type` 12 = 2.
    `PingRsp` 6 and 1 and `GetAuthkeyRsp` 12, 4 and 13 carry those names. `GetAuthkeyRsp`'s
    `authkey` 1 against `game_biz` 5 rests on the dump's labels.
  - `RegionInfo.gateserver_port` 2, settled by the ticked login checks: the client reaches the gate
    on the port the server sends there.
  - `HomeExchangeWoodRsp`, settled by name: `wood_id` 8 and `exchanged_count` 7 share
    `HomeExchangeWoodInfo` 13 and 2 (batch 28), so `wood_count` 15 is the uint32 left.
    `ForgeQueueData.forge_id` 2 shares `ForgeFormulaDataNotify` 5.
  - Not settled, no reader reached within the budget: `GachaItem` 14 against 15 (the setter only
    clones each item, 0x14D7279C0), `DoGachaRsp` 7 against 11 and `GachaInfo` 15 against 12 (the
    record's 0x88 and 0x6C, which the wish sender does not read; each pair shares a name),
    `HomeAvatarSummonEventInfo` 3, 4 and 14, `SocialDetail`'s bools 11, 15 and 33, and
    `SceneEntityInfo` 17 against 18 (the first 400 moves of 0x1490E82B0 load neither 0x8C nor
    0x98).
  - Batch 32 resumes at `SceneEntityInfo` 17 against 18 (0x1490E82B0 past 0x1490E9202, then the
    `SceneEntityMoveNotify` handler's sequence compare), then `SceneMonsterInfo`,
    `SceneGadgetInfo`, `AbilityMixinRecoverInfo`, `VehicleLocationInfo`,
    `TowerLevelStarCondData` and `SceneFishInfo` as batch 30 left them, then the social, login
    and region groups this batch did not reach (`AnnounceData`, `DataResVersionNotify`,
    `PlayerLoginRsp`, `QueryCurrRegionHttpRsp`, `RegionInfo`'s strings, `GmTalkRsp`,
    `QueryFilter`, `FriendBrief`, `UgcActivityDetailInfo`, `UgcMusicBriefInfo`,
    `VintageMarketStoreInfo`, `OneoffGatherPointDetectorData`, `EvtAvatarStandUpNotify`), and
    last the groups above left unsettled.
- [11-29-2026] (14:20:00) `docs/proto-v72-field-audit-32`, PRO-148's batch 32: the scene groups
  batch 30 left, then the announce, version, GM, query filter, chair, detector, ugc and friend
  groups, read by static analysis of the 7.2 client, by the obfuscated names the dump shares
  across messages, by the client's obfuscated class and parameter names (one obfuscated name per
  source identifier, so a field and a parameter of one meaning share it) against the 2.8 client's
  real ones, and by the server's logged 7.2 bodies. Nothing was wrong, so no override, v72 line
  or golden test changes.
  - `SceneEntityInfo`, settled: 0x1490E82B0 is not a reader (it syncs a dictionary of small
    records and loads no entity info). Both avatar create paths (0x1507C8D10 and 0x1507CAD30,
    oneof case 10) pass `motion_info` 4, 0x98 and 0x8C to the move sync setter 0x15185F3D0,
    which stores the first uint32 at 0xD0 and the second at 0xD4 of the entity's `MoveSyncTask`
    (held at 0x50; the struct's own names put `time` at 0xD0 and `reliableSeq` at 0xD4). So
    `last_move_scene_time_ms` 17 (0x98) and `last_move_reliable_seq` 18 (0x8C) hold.
  - `SceneMonsterInfo`, read through the monster create path (0x14F7A9B70, oneof case 11), which
    copies the info into the monster's data record and calls the monster factory 0x15154C610,
    the 2.8 client's `CreateMonster` with two arguments more:
    - `is_elite` 7, settled: 0x5C goes to the record's 0xA0 and the factory's twelfth argument,
      both under the obfuscated name of the components builder's `isElite` (0x147C449E0 takes
      entity, target type, that bool, the affix list, the AI data and a pose, the 2.8 client's
      `CreateMonsterComponents`).
    - `is_light` 22, settled: 0x5D is the factory's nineteenth argument, the second of the two
      bools after the ability sync info, which the 2.8 client names `isSummoned` and
      `lightWeight`.
    - `mark_flag` 14, settled with `SceneGadgetInfo.mark_flag` 21: the monster record and the
      gadget record (filled by 0x14B323F00 from 0xB4) share four uint32 names, as the 2.8
      client's monster and gadget data items share `configId`, `mapInstId`, `groupId` and
      `markFlag`; three are fed by the monster or gadget id, `config_id` and `group_id`, so the
      fourth, fed by 14 and 21, is `markFlag`.
    - 11 against 21, not settled: 11 (0x7C) is the factory's fifth argument and goes to 0x6C of
      the AI data; 21 (0x40) is its sixth, whose obfuscated name the components builder's pose
      (the 2.8 client's `currentPoseID`) and the gadget record's pose (from
      `SceneGadgetInfo.init_pose_id` 28) carry. The server fills both from the one script pose,
      as official 3.4 does at creation, so a swap would show only after a pose change.
    - Read, not settled: 9 (0x38) goes to the record's 0x60, whose obfuscated name the summon
      helpers take beside the owner id; 19 (0x6C) to the record's 0x70, passed with the group
      and config ids to an AI config lookup (0x154416670); 20 (0x4C) to 0x4C of the AI data,
      the class the 2.8 client calls `LCAIBetaData` and which holds its `levelRouteID`. Each fits
      the v72 name; none is pinned.
  - `SceneFishInfo`, settled for 1 and 2: the monster create path copies the fish oneof's 0x28 to
    the record slot whose obfuscated name the home fish dialog's handlers take as the fish id and
    0x2C to another, so `fish_id` 1 and `fish_pool_entity_id` 2 hold. 4 and 5 are not read.
  - `SceneGadgetInfo` 11, read, not settled: the gadget record's 0x118 takes it, and the one
    static lookup keyed by that name (0x150074810) fills a dictionary from a data file, as an
    interaction table would. 7 and 26 are not read on the create path.
  - `EvtAvatarStandUpNotify`, settled by its logged 7.2 bodies: `direction` 9 is 1 or -1 and
    `performID` 3 is 101 or -1 in all of them. The lock chair request's 11 (always 1) and the
    sit down notify's 7 share 9's name.
  - Settled by name: `GmTalkRsp.msg` 2 (shared with `QueryCurrRegionHttpRsp` 2,
    `GetPlayerTokenRsp` 13, `AntiAddictNotify` 12 and `PlayerLoginRsp` 154, all `msg`), so
    `retmsg` 12 is the other string; `QueryFilter.type_id` 8 (its name's only other holder,
    `SetCodexPushtipsReadRsp` 3, shares only `type_id` with it in 3.4), so `area_mask` 9 is the
    other int32; `OneoffGatherPointDetectorData`'s `scene_id` 4 (90 fields) and `material_id` 9
    (31), and `is_hint_valid` 3 (shared with `SkyCrystalDetectorData` 3, its only bool), so
    `is_all_collected` 15 is the other bool; `AnnounceData`'s `begin_time` 4 (32) and `end_time`
    15 (44); `UgcMusicBriefInfo`'s `max_score` 11 and `version` 12.
  - `DataResVersionNotify`, consistent by name, not pinned: `client_version_suffix` 7,
    `client_silence_version_suffix` 14, `client_silence_data_version` 11 and
    `client_data_version` 1 share their names with `RegionInfo` 26, 27, 18 and 14 and
    `PlayerLoginRsp` 1792, 744, 10 and 11, each pair as v72 maps it. ACC-10's ticked hotfix login
    entered the world without a download with these fields filled.
  - `AnnounceData`'s two texts and two frequencies are filled alike by the server (the same text,
    1 and 1), so a swap inside either pair shows nothing.
  - Not settled, no shared name and no reader reached: `VehicleLocationInfo` 5 against 9 (9's
    name is held only by unnamed or obfuscated fields), `TowerLevelStarCondData` (no function
    takes the type but its own and the list's copy; 15's name is held only by unnamed
    messages), `AbilityMixinRecoverInfo` 1 against 2 (no new reader),
    `OneoffGatherPointDetectorData` 11 against the unmapped 1 (both shared only with the
    unnamed 7387 command), `VintageMarketStoreInfo` 1 against 2 and `FriendBrief` 12, 14 and 16.
    The server sends neither the vintage market nor `GmTalkRsp`.
  - Batch 33 resumes at `PlayerLoginRsp`, `QueryCurrRegionHttpRsp`, `RegionInfo`'s strings
    (the URLs; only `gateserver_ip` 1 and `gateserver_port` 2 are pinned, by the ticked logins),
    `UgcActivityDetailInfo` and `UgcMusicBriefInfo`'s other uint32s and bools, then the groups
    batch 31 left unsettled (`GachaItem` 14 against 15, `DoGachaRsp` 7 against 11 with
    `GachaInfo` 15 against 12, `HomeAvatarSummonEventInfo`, `SocialDetail`'s bools, `ShopGoods`'
    goods id, levels and discount times), and last this batch's open ones above (the monster's
    11 against 21 through the AI data's 0x68 and 0x6C readers, the gadget's 7 and 26, the fish's
    4 and 5).
- [11-29-2026] (14:20:40) `docs/proto-v72-field-audit-33`, PRO-148's batch 33: the login and region
  groups batch 32 left, the ugc groups, then batch 31's and batch 32's unsettled groups, read by
  static analysis of the 7.2 client (its `GlobalVars` statics keep their real names), by the
  obfuscated names the dump shares across messages, by the server's logged 7.2 bodies and by the
  official 3.4 numbering. One swap found and fixed (protocol 93a55da).
  - `PlayerLoginRsp` md5 pair, swapped, now fixed: the 20835 handler (0x150803AE0) stores 437
    (0x40) into `GlobalVars.DATA_MD5` and 1255 (0x60) into `SILENCE_DATA_MD5`, the slots the region
    dispatch fills from `RegionInfo`'s `client_data_md5` 19 and `client_silence_data_md5` 20. v72
    had `client_md5` at 1255 and `client_silence_md5` at 437 (AstaPS's numbers), so a hotfix login
    handed the client its silence md5 as the data md5. Override and golden test
    `v72_player_login_rsp_carries_the_data_md5_at_437_and_the_silence_md5_at_1255`; ACC-10's login
    check is unticked until it runs again. `DataResVersionNotify` 5 and 9 carry the two names and
    stay unmapped (the server never sends the notify).
  - `PlayerLoginRsp`, the rest of the handler, consistent: 1792 and 744 go to
    `DATA_VERSION_SUFFIX` and `SILENCE_DATA_VERSION_SUFFIX`, `res_version_config` 61 to
    `RES_VERSION_SUFFIX`, `RESOURCE_MD5` and `RESOURCE_VERSION_SIZE`, `next_res_version_config`
    1337 to the `NEXT_*` three, 831 to `NEXT_RESOURCE_URL`, 1805 to `registerCPS`, and 11 and 10
    are compared with the two data versions the region dispatch stored from `RegionInfo` 14 and
    18. `game_biz` 3 shares `RegionInfo` 36's name. Not read there: `player_data_version` 7 and
    `is_new_player` 15, each the only field of its group the server fills.
  - `RegionInfo`, settled by the region dispatch (0x15123D0F0, the coroutine that opens the
    reply): it copies `resource_url` 8, `resource_url_bak` 12, `data_url` 9 (to `DATA_URL` and
    `SILENCE_DATA_URL`), `data_url_bak` 13 (to both backups), `area_type` 7, `feedback_url` 10,
    `bulletin_url` 11, `handbook_url` 16, the md5s 19 and 20, `official_community_url` 24, the
    suffixes 26 and 27, `account_bind_url` 31, `cdkey_url` 32 (`EXCHANGE_CODE_URL`),
    `privacy_policy_url` 33 and `next_resource_url` 34 into the `GlobalVars` statics of those
    names, and the two `ResVersionConfig`s' 3, 5 and 7 into the resource and next resource md5,
    suffix and script version. The unmapped 38 to 47 go to the ten `BEYOND_*` urls. The message
    keeps official 3.4's numbering for all 29 fields it shares with it.
  - `QueryCurrRegionHttpRsp`, settled: the dispatch decrypts 12 (0x18) and 13 (0x28) with 11
    (0x48) as the key, passing the client's own enum values `Region` and `RegionClient`; it
    formats `msg` 2 with the retcode when the region info is absent and keeps
    `connect_gate_ticket` 14 for the token request, which the server's logs show coming back
    (`version V72 detected by Ticket`).
  - `GetAuthkeyRsp.game_biz` 5, settled by name (shared with `RegionInfo` 36 and
    `PlayerLoginRsp` 3), so `authkey` 1 is the other string.
  - `UgcMusicBriefInfo`, settled by name: 5's obfuscated name is held by 46 fields and 8's by
    none, as `ugc_guid` sits in 21 official 3.4 messages and `import_from_ugc_guid` in 3, so
    `ugc_guid` 5 and `import_from_ugc_guid` 8 hold (the dump's labels have them the other way).
    The server fills neither this message nor `UgcActivityDetailInfo`, so their other fields are
    left.
  - `HomeAvatarSummonEventInfo`, settled: `suit_id` 3 shares the summon request's 3, which the
    7.2 client's logged requests carry as 33 (a suit id), `random_position` 4 shares
    `HomeAvatarRewardEventInfo` 5, so `event_over_time` 14 is the uint32 left.
  - Settled by the official 3.4 numbering: `SceneMonsterInfo`, `SceneGadgetInfo`,
    `SceneEntityInfo`, `SceneAvatarInfo`, `SceneFishInfo`, `SceneWeaponInfo`, `ClientGadgetInfo`,
    `SocialDetail`, `FriendBrief`, `RegionInfo` and `QueryCurrRegionHttpRsp` carry every field
    they share with official 3.4 at its 3.4 number (5 to 39 fields each), and every field of
    them a reader or log has pinned (the monster's 7, 14, 15, 16, 17 and 22, the gadget's 21, 22
    and 28, the entity's 17 and 18, the fish's 1 and 2, the profile's uid, the region's 17
    strings) sits there too; a renumbered message keeps almost none (`PlayerLoginRsp` 3 of 33). So
    the monster's 9, 11, 19, 20 and 21, the gadget's `gadget_type` 7, `interact_id` 11 and
    `gadget_talk_state` 26, the fish's 4 and 5, `SocialDetail`'s bools and uint32s and
    `FriendBrief` 12, 14 and 16 hold at their 3.4 numbers. `AbilityMixinRecoverInfo` keeps six of
    seven (the seventh, 3.4's bool 5, became the source enum at 10), so its oneof pair 1 and 2
    holds too. `HomeLimitedShopGoods` shows the numbering is per field, not per message (four of
    six kept); its two moved fields are told apart by type and name.
  - Read, not settled: `GachaItem` 14 against 15 (the wish step, 0x147BC99B0, takes the current
    item whole; no reader of 0x30 or 0x31 found), `DoGachaRsp` 7 against 11 and `GachaInfo` 15
    against 12 (no reader of the banner record's 0x88 or 0x6C among the record's methods),
    `ShopGoods` 1 (the goods cell, 0x14B6810C0, keys a uint table by it, as a goods id would) and
    4 against 12 (no reader reached; if the client gates a buy by level, a swap would lock every
    row the server sends with 1 and 99, and the 7.2 client sent buys for such rows).
  - Left as batch 30 and 32 left them: `VehicleLocationInfo` 5 against 9,
    `TowerLevelStarCondData` 2 against 15, `CrystalLinkDungeonSettleInfo` 6 against the unmapped
    5, `OneoffGatherPointDetectorData` 11, `SceneTeamAvatar` 549 against 15 and
    `TeamMoonPhaseChangeNotify` 11.
  - Overall, 17 server-filled same-typed fields stay unsettled: `PlayerLoginRsp` 7 and 15,
    `GachaItem` 14 and 15, `DoGachaRsp` 7 and 11, `GachaInfo` 15 and 12, `ShopGoods` 4 and 12,
    `VehicleLocationInfo` 5 and 9, `TowerLevelStarCondData` 2 and 15, `CrystalLinkDungeonSettleInfo`
    6, `OneoffGatherPointDetectorData` 11 and `SceneTeamAvatar` 549 (beside 15). Only two would
    show at once: `GachaItem` (a first pull would flash and lose its new mark; FEA-19's new check)
    and `ShopGoods`' levels (every row locked). The rest show only in corners (a vehicle's hp bar,
    a tower star's fail or pause, a settle count, a banner's limit) or not at all. Batch 34 is
    worth one pass over `GachaItem` (the result page's readers of 0x30 and 0x31, from the wish
    result UI rather than the module) and `ShopGoods`' levels (the goods wrapper 0x14C6AC670 and
    the buy button's level check), then the audit can close on its in-game checks.
- [11-29-2026] (14:33:30) `docs/proto-v72-field-audit-34`, PRO-148's batch 34, the closing batch:
  the two groups batch 33 said a swap would visibly break, then the gacha pairs, read by static
  analysis of the 7.2 client. Nothing was wrong, so no override, v72 line or golden test changes.
  Instance offsets come from the single-file export (`GachaItem` 15 at 0x30, 14 at 0x31;
  `ShopGoods` 4 at 0x50, 12 at 0x88).
  - `GachaItem`, settled by the wish result page: the module keeps the reply's items at 0x28 and
    the page reads them through the same list. The grid fill (0x1501E0DF0) and the single card
    (0x1501E2540) pass each item's 0x31 to the result cell (0x1519D65D0, 0x1525E2C60), which turns
    one of its objects on by it, and the reveal step (0x1501E1C00) runs the new character path
    only for an avatar card with 0x31 set. Nothing on the page or in the module reads 0x30.
    Official 3.4 sets `is_flash_card` from a roll on the banner's flash card chance, a cosmetic
    the 7.2 page ignores, so `is_gacha_item_new` 14 holds and `is_flash_card` is 15.
  - `ShopGoods`' levels, settled by the level lock: the goods wrapper keeps the message at 0x18;
    its getter 0x14B677C50 returns 0x50, the lock test 0x14B6788A0 is true when 0x50 is above
    the player level (the player module's 0x124), the buy check 0x14B680270 refuses below it, and
    the goods cell (0x153F4FB90) shows the lock text formatted with 0x50. 0x88's getter
    (0x14B67BBE0) has no native caller. So `min_level` 4 and `max_level` 12 hold, as the logged
    7.2 buys of rows sent with 1 and 99 also say. 0x14C6AC670, which batch 33 named the goods
    wrapper, is a widget's setup, not the goods.
  - Read, not settled: `DoGachaRsp` 7 against 11 and `GachaInfo` 15 against 12. The 0x88 loads in
    the gacha module read its own pending wish count, not the banner record's, nothing there or on
    the result page loads a dword at 0x6C, and the banner page's one 0x6C load (0x148E0BC60) reads
    an excel row. FEA-14's new check (batch 34) would show a swap.
  - The audit closes. 13 server-filled same-typed fields stay unsettled by reading, each resting
    on an in-game check or showing nowhere:
    - `DoGachaRsp` 7 and 11, `GachaInfo` 15 and 12: FEA-14's batch 34 check (unticked).
    - `TowerLevelStarCondData` 2 and 15: DUN-61's ticked check, where a star past its time greys
      out from 2, the only bool the server sets (a paused star's look was never seen).
    - `OneoffGatherPointDetectorData` 11: PRO-152's ticked check, whose hint circle is drawn from
      the radius at 11.
    - `SceneTeamAvatar` 549 beside 15: ACC-181's ticked switch check (a swap shows only
      mid-switch).
    - `PlayerLoginRsp` 7 and 15: none; each is the only field of its group the server fills and
      the login handler reads neither.
    - `VehicleLocationInfo` 5 and 9: none; the 20584 handler reads no float of the entry.
    - `CrystalLinkDungeonSettleInfo` 6: none; the 7.2 client lacks the crystal link entry
      (FEA-255), so the settle is never sent.
  - Still open from earlier batches, outside the 13: ACC-10's hotfix login check, unticked since
    batch 33's md5 fix, and FEA-19's batch 33 new mark check, which now only confirms 14.
- [11-29-2026] (14:41:52) `feat/feature-activity-stygian-records` (plan 083, FUT-12), static, 7.2
  client: the Stygian Onslaught records, each mapping seen failing as a golden test before the
  v72 numbers went in (protocol 6a78e8b). `LeyLineChallengeDetailInfo.best_record` is 2 and
  `.difficulty_record_list` 12 (parser 0x14C658800, tags 18 and 98, instance 0x20 and 0x40), both
  of the new `LeyLineChallengeRecord` (`AOABOCNBNBH`), whose `difficulty` is 15, `schedule_id` 11
  and `team_record_list` 10 (parser 0x14C9B1650, tags 120, 88 and 82); readers 0x147E278D0 (2)
  and 0x147E28DE0 (12). Golden test
  `v72_ley_line_challenge_detail_carries_the_best_record_at_2_and_each_difficulty_at_12`. Read and
  not mapped: the detail's full layout, the resident info's (0x15293E460) and 21710's
  (`KKMDHKONBFL`, 0x153CCDD20: `player_list` 15 at 0x20), in 083 "Record fields" and open
  question 14.
- [11-29-2026] (19:46:34) L30-1 (protocol 1f2b196): the Theater enter page's Performance Prep
  and Supporting Cast. Base `RoleCombatTrialAvatarPreviewReq`/`Rsp` (commands 1915, 1916) on
  29957 (`flag` 15; a 7.2 client sent `78 01`) and 25789 (`retcode` 12, `avatar_info_list` 3,
  parser 0x14B674CB0, tags 96 and 26), `RoleCombatGetRentCountReq`/`Rsp` (1917, 1918) on 21938
  (empty) and 3785 (`rent_count` 10, `retcode` 14, parser 0x152A69420, tags 80 and 112); each
  cmd id read from its getter (0x1495D3730, 0x14B674E00, 0x15377D7F0, 0x152A69400). Overrides,
  `names.toml`, goldens and the base lock; generator `--check` clean. 25789's map<uint32, float>
  at 6 stays unmapped (082 open question 33).
- [11-29-2026] L30-5 (protocol 138f241): `PlayerMatchInfoNotify` (29576) carried neither
  `match_begin_time` nor `estimate_match_cost_time`, so every matching page counted from 0 and
  showed the wall clock.
  The parser (0x148F76C30) reads tag 72 (9) into 0x2C and tag 56 (7) into 0x38, which the match
  module's handler (0x148DDCD30) stores at 0x3BC and 0x3CC. The matching timers 0x14C7B9EF0,
  0x14B8CF050 and 0x1535B9850 and the card game page's own timer (tick 0x151FFEEF0 calling
  0x153F2BC10) read 0x3BC as Unix seconds, so 9 is the begin time (0x153109030 only stores the
  server time minus the begin time as a float); 7 is the estimate by elimination (6.5 and 7.0
  shape, no reader of 0x3CC found). The message at 1126 (`BFLEIKJJMLD`, its uint32 at 0x18 copied
  into the module) stays unmapped. Overrides and
  golden `v72_player_match_info_notify_carries_the_begin_time_at_9_and_the_estimate_at_7`.
- [11-29-2026] (16:12:34) `feat/feature-gcg-pick-replies` (GCG-104), static, 7.2 client: base
  `GCGPickSelectRsp` and `GCGPickConfirmRsp` take commands 1919 and 1920 and map to 6993
  (`cur_pick_list` 8, `retcode` 15) and 24510 (`cur_pick_list` 13, `retcode` 2); cmd ids from
  their getters (0x14E86A170, 0x152353CB0). 6993's handler (0x1505D28E0) applies a refused
  reply's list to the round's tentative list through the same checks and event 1459 as the
  select notify 5387's handler (0x1512C39A0), so it answers select; 24510's (0x1512C4260) only
  toasts. Golden tests `v72_gcg_pick_select_rsp_is_6993_with_the_list_at_8_and_the_retcode_at_15`
  and `v72_gcg_pick_confirm_rsp_is_24510_with_the_list_at_13_and_the_retcode_at_2`, seen failing
  first. Still unmapped: `GCGPickDetailRsp` and `GCGPickGiveUpRsp`, 25599 and 21488, whose
  handlers both only toast (074 "Pick duels", live trace).
- [11-29-2026] (19:15:20) L31-2 (protocol 2a89e16): base `RoleCombatData.cur_round` (7) mapped
  on 312's run at 7; the parser (0x149825840) reads tag 56 into 0x60, the Theater module's apply
  (0x149D7F5A0) keeps it at 0x200 and the event page's game state (0x14A4835B0) shows it as the
  act it is battling in. Override, `names.toml`, the base lock and golden
  `v72_role_combat_data_carries_the_round_at_7`, seen failing first. Found unmapped, both empty:
  25643 (`IGFHAMIJEDG`, Continue Combat) and 8423 (`CNKLJJGOFJC`, End Challenge), whose replies
  are not paired (082 open question 35).
- [11-29-2026] (20:11:27) L31-2 buttons (protocol 07a0d09): base `RoleCombatSurrenderReq`,
  `RoleCombatSurrenderRsp` and `RoleCombatContinueFightReq` take commands 1921 to 1923 and map to
  8423 (`CNKLJJGOFJC`, empty, End Challenge), 20120 (`JLIFGIDPJLM`: `retcode` 13, `difficulty_id`
  10, `level_list` 7 of `RoleCombatLevel`) and 25643 (`IGFHAMIJEDG`, empty, Continue Combat); cmd
  ids from their getters (0x14EAA4240, 0x14CC42130, 0x1521EED40), 20120's fields from its parser
  (0x14CC42460: tag 104 into 0x28, 80 into 0x30, 58 into the list at 0x18) and handler
  (0x149D78030). 20120's uint32 list at 8 (0x20) and uint32 at 11 (0x2C) stay unmapped: the
  surrender page gets both, what they hold is not recovered. Pairing 20120 with 8423 is an agent
  pick (082 open question 35). Overrides, `names.toml`, the base lock and goldens
  `v72_role_combat_surrender_takes_8423_empty`,
  `v72_role_combat_surrender_rsp_is_20120_with_the_acts_at_7_and_the_difficulty_at_10` and
  `v72_role_combat_continue_fight_takes_25643_empty`, written with the mapping (not seen
  failing first).
- [11-29-2026] (20:47:26) L31-2 button review fixes (protocol 78dc2dc): base
  `RoleCombatCheckEndReq` takes command 1924 and maps to 20463 (`ECIEJJDEOJD`, empty, cmd id
  getter 0x1480A9B10), sent by the Theater module's 0x149D83C20 from the act end page's check
  end (`btnCheckEnd`, 0x14BD73CF0).
  The lock pairs 20120 with 20463, not 8423: check end sets the shared request lock (the page's
  0x270, byte 0x10) before sending, 8423's sender takes none, and 20120's handler (0x149D78030)
  frees it; 20120's `names.toml` evidence says so. Open Shen answers both with 20120 (082 open
  question 10). 20120's 11 (0x2C) is an extra count added to the cleared acts for the medal: the
  page refresh (0x14C800200) sums it with the finished count against constant 5841's comma list
  (0x152162C20, 0x152162E70) and shows its line only while 11 is not 0; it stays unmapped and
  unsent, as does 8's list. Override, `names.toml`, the base lock and golden
  `v72_role_combat_check_end_takes_20463_empty`, seen failing first. Generator output otherwise
  differs only by `RoleCombatData.cur_round`'s place in `cmd_tower.proto` (from 2a89e16), left
  as it is.
- [11-30-2026] (01:15:42) `fix/proto-tower-surrender-and-21034`, from static analysis of the 7.2
  client and the 7.0 client's symbols (protocol 87f0663 to 98e52a8):
  - `TowerSurrenderReq` gains base `is_reconfigure_party` (1), mapped at 11 by an AstaPS
    override: the generator's AstaPS supplement skips it, since the dump lacks the class.
  - Base `TowerLevelEndChoiceReq` takes command 1925 and maps to 21034 (`MNGALOLEAEJ`, cmd id
    getter 0x14B753E70). The tower module's sender (0x149BA2EF0) stores its first bool at 0x18
    (12, `KDBHFNOBIIP`, the obfuscated name of `TowerEnterLevelReq`'s `is_restart_floor`) and its
    second at 0x19 (3, `is_show_end`, a guessed name). Five of its seven callers send
    `TowerEnterLevelReq` (0x149BA3BB0) right after it; the one at 0x149BA8F7C sets the second
    bool and opens a page instead. The 7.0 client's same sender (5773) is reached from
    `InLevelTowerEndWinContext`'s `OnNextLevel`, `OnNextFloor` and `OnShowEnd` and
    `InLevelTowerEndExitContext`'s `TryAgain`.
  - No reply is built: 3.4 has no such message, the sender takes no lock, and 26738, the one
    reply the tower module registers unpaired, is not recovered (070 open question 1).
  - `TowerEnterLevelReq`'s own bool at 11 (`is_restart_floor`) stays unmapped.
  - Goldens `v72_tower_surrender_carries_the_reconfigure_party_flag_at_11` and
    `v72_tower_level_end_choice_takes_21034_with_the_restart_at_12_and_the_show_end_at_3`, each
    seen failing first. The generator's output otherwise differs only by `RoleCombatData`'s
    field order (from 2a89e16), left as it is.
- [11-30-2026] (01:52:10) `fix/tower-retry-restart-floor` (protocol 98e52a8 to b7f3c34):
  `TowerEnterLevelReq` gains base `is_restart_floor` (2), mapped at 11 by an AstaPS override
  (AstaPS and Starlight-Protocol's 7.0 dump name it; the 7.2 class holds a bool at 11 beside the
  enter point, and its sender takes (uint, bool)). Official 3.4 has no such field and the server
  reads it nowhere (070, same date). Golden
  `v72_tower_enter_level_carries_the_restart_floor_flag_at_11`, seen failing first.
- [11-30-2026] (02:54:01) `feat/proto-activity-commands`, the build-first sprint's pass over the
  activity command features (PRO-159 to PRO-161, PRO-165, PRO-173 to PRO-184), static, 7.2
  version dump only:
  - `ExpeditionActivityDetailInfo.cur_challenge_id` 2 and `expedition_count` 6 (PRO-182), an
    agent guess, not a recovery: they are the class's only unmapped uint32s, the detail getter
    has no code caller, and the dump's field order is no guide (its `is_content_closed` sits
    before `content_close_time`, the reverse of 3.4's declaration order). Both overrides say so;
    the in-game check keeps `client recovery`. Golden
    `v72_expedition_detail_takes_the_guessed_challenge_id_at_2_and_count_at_6`, seen failing
    first.
  - `QuestUpdateQuestTimeVarNotify` (PRO-165) stays absent; the time var map now also rides on
    the parent's `FinishedParentQuestUpdateNotify` (059, same date).
  - Re-checked absent, nothing to map: every class the dump names for the remaining requests
    (`CrystalLinkEnterDungeonReq`, `EnterChessDungeonReq`, `TakeEffigyFirstPassRewardReq`,
    `BartenderGetFormulaReq`, `CoinCollectChooseSkillReq`, `SumoSwitchTeamReq`,
    `UpdateSalvageBundleMarkReq` and their replies but `BartenderCompleteOrderRsp` 22650) has no
    `CmdId`, and the rest have no class in the dump at all, as the 11-26 and 11-27 passes found.
    `StartArenaChallengeLevelReq` is served by DUN-113's two 7.2-only requests. The features stay
    open on their prerequisite lines.
  - The generator's output otherwise still differs only by `RoleCombatData`'s field order, left
    as it is.
- [11-30-2026] `feat/proto-v72-gaps`, the build-first sprint's protocol gap pass (PRO-13, PRO-34,
  PRO-60, PRO-308, PLT-92, and mappings for FEA-352, FEA-353, FEA-315, FEA-53 and GCG-30), static,
  from the 7.2 version dump alone (protocol 11995e9 to f1e1e63; the bump also carries 30771ae,
  ee42155, 2510ba5 and 5ad9f77, other branches' commits already on the protocol's main). One rule
  did most of the work: the dump's obfuscated field name is a function of the real name, so a
  field shares its token with every field of that name (`retcode` is one token across 1593
  fields).
  - Agent guesses, each override marked so, golden tests seen failing first:
    `PlayerEyePointStateNotify` `region_config_id` 13 and `region_group_id` 14 (the client reads
    neither); `AddNoGachaAvatarCardNotify` `initial_level` 12 and `initial_promote_level` 2 (neither
    read); `GetPlayerTokenRsp` `is_login_white_list` 74 and `is_watchdog_uid` 646 (three bools no
    recovered reader tells apart, for two names; base's `unknown_7` is the third); `TrialAvatarActivityRewardDetailInfo`
    `passed_dungeon` 13 and `received_reward` 4 (five bools with no recovered reader), dropped
    again in review (below).
  - Found: no bool of 7.2's trial reward detail carries `is_can_take_reward`'s 7.2 name. That
    token is held by the Irodori-style replies (27629, 6699, 1353: `MJOLJPBDHJC`,
    `MAKGNHCEHEE`), and none of the detail's five bools carries either, where 7.0's detail shares
    its bool with Irodori's.
  - Mapped from the dump's tokens, the meanings of the unnamed request fields from 069's 11-25
    static read: base commands 1980 to 1986, `HuntingV2SelectDifficultyReq`/`Rsp` (26913, 8205),
    `HuntingV2StartNotify` (1078), `HuntingV2OngoingNotify` (25214), `HuntingV2SuccessNotify`
    (5171), `HuntingV2FailNotify` (20770, with `HuntingV2FailReason`, the dump's enum) and
    `HuntingV2OfferUpdateNotify` (23694, a list of `HuntingV2OfferBrief`: region, bundle, tribe);
    1987 to 1990, `GetCityReputationDonationInfoReq`/`Rsp` (5202, 20272) and
    `CityReputationDonateReq`/`Rsp` (9391, 21715) with `CityReputationDonationInfo`;
    `TribalReputationInfo.total_accept_request_num` at 15; `BattlePassSetRewardPlanRsp` gains
    `unknown_02` (12) and `unknown_03` (15), and the notifies' `unknown_02` maps at 10 (8477) and 8
    (23165), the same token; `GCGMessage` gains `change_character_index` (248),
    `discover_refresh_count` (1137) and `discover_refresh` (1539), which the dump names, with
    `refresh_count` as the Open Shen name of their count. The commands first took 1926 to 1936 and
    moved to 1980 to 1990 on a rebase over another branch's 1926 to 1979.
  - Not mapped: 20272's uint32 at 11, the tribe info's member at 213 and the hunt info's uint32 at 4
    (tokens nothing named shares); `PSPlayerApplyEnterMpReq` and `PlayerSetOnlyMPWithPSPlayerReq`
    (PRO-81): 25607 against 26588 for the first, and 19 bool-only candidates for the second, are not
    told apart by the dump, so neither is guessed.
  - The lock gained `command 1979 RoleCombatScheduleDetailNotify`, which its branch gave the proto
    without the lock line. The generator's `--check` still lists only `cmd_tower.proto`
    (`RoleCombatData`'s field order), left as it is.
  - Review fixes (same date): the trial detail's 13 and 4 are dropped, so the 7.2 client gets the
    detail's bytes as before; its five bools have no recovered reader (readers unknown), and 7.0
    counts `is_can_take_reward` among its five, so a wrong pick would flip another trial state.
    PRO-308 stays partial on its client recovery blocker. Base `HuntingV2SelectDifficultyReq`/`Rsp`
    take the dump's plain name `difficulty_level` for their difficulty.
- [11-30-2026] (16:29:49) `feat/client-recovery-protocol-readers`, static reading of the 7.2 client
  for the protocol readers (ACC-177, PRO-81, PRO-308; looked at PRO-45, FEA-223, FEA-228, FEA-315,
  PLT-287):
  - `GetReliquaryRecommendationRsp` (9326): the handler caches, per equip type, each entry of the
    reliquary response list at 5 (an avatar outside its two statics, the travelers) or of the
    element reliquary response list at 14 (the two travelers), and the bag's artifact recommendation
    filter reads that cache. The entries are `GameplayRecommendationReliquaryResponse` (its main
    props at 12) and `GameplayRecommendationElementReliquaryResponse` (at 13); a main prop share is
    `permillage` at 2 (sorted on, and kept while its value over 1000.0 passes a threshold) and
    `main_prop_id` at 9 (looked up in a prop table). The dump names that share `ACMHNELKAAA` and
    gives its own `GameplayRecommendationReliquaryMainPropData` name to the set entry, so the
    override pairs base with `ACMHNELKAAA` and the element set response loses its wrong
    `main_prop_data_list` at 10. Base `GetReliquaryRecommendationRsp` gains both lists (4 and 5).
    Not mapped: the reliquary responses' second list (7 and 9, entries of two uint32s), the set
    entry's maps and lists, and the weapon entry, whose two enums match `WeaponTier` (13) and
    `WeaponAvailabilityStatus` (11) by their value names beside a uint32 at 15; no data fills
    sets or weapons.
  - `TrialAvatarActivityRewardDetailInfo`: the trial helper that answers whether a reward is
    claimable is true when the bool at 0x30 (field 8) is set and the one at 0x32 (field 6) is
    clear; the 7.0 client's same helper reads `is_can_take_reward` and `received_reward` at the
    same two places. 6 is `received_reward` and 8 `is_can_take_reward` (base gains it at 5); the
    trial page classes read no other bool of the five, so `passed_dungeon` stays unmapped.
  - `PSPlayerApplyEnterMpReq` and `PlayerSetOnlyMPWithPSPlayerReq` (open question 5): no 7.2 code
    builds 25607 or 26588 (each class is reached only by its own clone and the message registry),
    so the 7.2 client sends neither and no sender tells them apart. Base gives the pair commands
    1991 and 1992, and `PlayerSetOnlyMPWithPSPlayerRsp` 1993; 033 answers them (PRO-81).
  - Nothing new for `StopReminderNotify` (open question 6): 4838's handler still fires the show
    reminder event. `GetOpActivityInfoRsp` (8609) has a live handler (it fills the op activity
    list and shows a refusal text), but no 7.2 code builds an empty request in the op activity
    module, so its request is not reached statically.
  - Nothing recovered for FEA-223 (the UGC and custom dungeon requests' 7.2 ids) or PLT-287
    (018's name map rows the 7.2 values cannot place).
- [11-30-2026] (21:40:17) `feat/proto-field-audit-rest`, PRO-148's reach (protocol 7274289): the
  field audit now checks the messages no cmd id reaches, through the 7.2 client's own dispatch,
  and names why each message it still cannot check stays out (algorithm step 13).
  - Tool: `readers.json` holds one row per class the client allocates for an ability or combat
    invoke argument, and per message no cmd id ties to one class, each saying how it was read.
    Each base enum value with an `(open_shen.payload)` seeds its payload with its row's class in
    the obfuscated export; a message row seeds its message. `dumpPairOnly`, `notCompared` and
    `sharedCmdIds` give way to `unchecked`, one `Message: reason` line per emitted message the
    export does not reach. Tests (bun), seen failing on the stub first: "follows the payload and
    its nested types into the class of its argument", "names a row whose class the export lacks",
    "seeds the root message with its row's class", "tells missing and shared cmd ids, unreached
    holders and orphans apart", "reads payload rows by carrier and argument, root rows by
    message", "fails a row without how, or one naming its argument twice"; "compares it with the
    class a message row names" passed as written (no code of its own).
  - Read statically from the 7.2 client and the maintainer-supplied 7.2 version dump: the ability
    invoke parse switch 0x1475BBE20 (a jump table on the argument; 0x1475BC6E0 holds the same
    classes) and the combat one 0x14D44EF30 (all 25 arguments; 0x14D44F370 agrees but lacks 27).
    The ability payloads the client only sends (16, 19, 21, 25, 53, 57, 58, 59, 63, 103, 108)
    come from their senders: each allocates the class and passes it with the argument to the
    generic ability invoke send. 3 (`AbilityMetaSpecialFloatArgument`) and 9 (`AbilityFloatValue`)
    have no case and no sender, and 115 is sent with two classes; none of the three is emitted
    (9 is shared). `QueryCurrRegionHttpRsp` is the class the region dispatch's 0x151235C90
    allocates for the reply, reading its retcode, key and region info at the offsets of 1, 11 and
    3. `EnterSceneDoneReq`, whose cmd id the export gives to two classes, is the one the scene
    entry's 0x151230A80 allocates: it stores the token through the v72 mask (xor 8244, minus
    34313) at 0x18, field 12.
  - Run with the obfuscated export over this tree: 1548 commands and 62 reader rows seeded, 2264
    emitted messages reached, 86 not. Nothing new differs; the two enum additions stay as the
    11-29 sweep left them. The 14 combat payloads the dump has no pair for and the 3 ability
    payloads nothing reached now agree with their dispatch classes. A trial with combat 14's row
    pointed at argument 27's class listed `EvtSyncTransform`'s three fields as absent; the row was
    then restored. With the named export only the combat rows whose classes keep their
    obfuscated names there (8 to 14, 18 to 21, 24 to 27) find a class; the rest say so.
  - The 86 left are recorded with their reasons: 49 commands with no 7.2 cmd id (the gate never
    sends them to a 7.2 client); the nine ability payloads base ties to no argument (official
    3.4's parse table; nothing in the server builds them); types whose holding field v72 leaves
    unmapped; and types held only by those. Nothing a 7.2 client can receive carries any of them.
  - Same-typed fields of the newly reached messages: 96, of which 20 are pinned by client
    overrides, 68 agree with the named export's field name at their number, and 8 neither.
    `AbilityMetaTriggerElementReaction.trigger_entity_id` 6 is settled by the client override of
    its sender, which writes the caster to 6; `QueryCurrRegionHttpRsp.force_update` 4 is the
    client's own `force_udpate`. The shield mixins' floats (`AbilityMixinElementShield` 9 and 13,
    `AbilityMixinGlobalShield` 8 and 10, `AbilityMixinShieldBar` 5 and 13) rest on the obfuscated
    names the three messages share, not on a read of their handlers.
  - Generator `--check` listed `cmd_tower.proto` as differing before this change: the committed
    `RoleCombatData` held `won_round_count` 1, `cur_round` 7 and `team_avatar_list` 12 in
    another order than the generator writes. Protocol ad5ed87 regenerates it; `--check` passes.
  - Protocol 3d95ef8: a payload row whose carrier and argument tie no base payload, or a row
    naming a base type that is not a message (a message row's missing path included), fails the
    run with the row named. Tests (bun), seen failing first: "fails a payload row whose carrier or
    argument ties no base payload", "fails a message row naming a message base lacks", "fails a
    row whose class exists but whose base payload is not a message". The run over this tree is
    unchanged.
- [12-01-2026] `feat/proto-v72-gcg-pve-artistry-cook` (protocol 3d95ef8 to 47fd2f5):
  the base messages and enum values the card game PvE, Automatic Artistry and cooking branches
  could not add ("Base additions decided for M1").
  - Names: the dump names `GCGPveInfiniteDetailInfo`, `GCGPvePuzzleDetailInfo`,
    `GCGAutoBattleCardDetailInfo` and `GCGMsgElementMasteryChange` with its fields; the settle
    detail is obfuscated in 7.2 and takes Starlight-Protocol's 6.6 and 7.0 name
    `GCGPveInfiniteActivitySettle`, which those versions' files already held, so v65, v66 and
    v70 now pair it, the three details, the mastery message and v65's two cook fields by name.
    The enum values take the dump's spelling after the base prefix
    (`ACTIVITY_PVE_AUTO_BATTLE_CARD` for 18).
  - Numbers the dump gives by name or through `names.toml`: `ActivityInfo` 1059, 1374 and 1700,
    the two details' fields (map 4 and `is_gcg_pve_mode_open` 13; list 12 and 9),
    `GCGMessage` 1884 (`controller_id` 8, `value` 5), and `PlayerCookReq` 13 and 2.
  - Numbers only the single-file export holds, in `overrides.json` with source `dump`:
    `GCGSettleNotify` 188 and its class's `level_id` 7, `score` 13 and `is_new_record` 12 (named
    there), and `GCGPlayerField` 623, which carries `BOIJOOLJPFE`, the obfuscated name of
    `refresh_count` in both discover refresh messages. `GCGGameBusinessType` 16 to 18 come from
    the export's enum too, as the per-topic files have none. The field audit run with the export
    passes every new field and enum value; nothing new differs. Under input 1, 188 and 623 are
    mapped but not yet checked against the client (Tasks), so 074's sender leaves 188 out
    (`SEND_INFINITE_SETTLE`) and nothing sends 623.
  - `PlayerCookReq`: Starlight-Protocol's 7.0 dump names the pot fields
    `cooking_gadget_config_id` and `cooking_gadget_group_id`; 2 is the pot's scene group id, 13
    its config id in that group.
  - Guessed (`names.toml`, `guessed = true`): `GCGPveInfiniteDetailInfo.level_best_score_map`
    (stage to best score) and `GCGPvePuzzleDetailInfo.passed_level_list` (won stages), read from
    the tables, no client reader traced.
  - Not mapped: `GCGAutoBattleCardDetailInfo`'s fields (a uint32 list at 6, a bool at 1 the
    Hide and Seek V4, Fishing Joy and cooperate challenge details share, and three obfuscated
    messages at 9, 10 and 13 holding lineups of card ids and tokens) enter base when a client
    reading names them; the message stands empty, which still selects the case.
    `GCGSettleNotify`'s `auto_battle_card_activity_settle` (7.2 1843) is left for the branch
    that sends it.
  - Tests (proto-v72 golden, each seen failing on the pre-change tree first):
    `v72_gcg_settle_notify_takes_the_pve_infinite_activity_settle_at_188`,
    `v72_activity_info_takes_the_card_game_pve_details_at_1059_1374_and_1700`,
    `v72_gcg_messages_carry_the_element_mastery_change_at_1884`,
    `v72_gcg_player_field_takes_the_refresh_count_at_623`,
    `v72_player_cook_req_takes_the_pot_group_at_2_and_its_config_at_13`. In-game checks under
    PRO-319, PRO-320 and PRO-321, not run.
- [12-01-2026] (12:53:41) `docs/roguelike-v72-message-recovery`, client recovery for the roguelike
  and rogue diary messages without a 7.2 command (FEA-283, PRO-178), read statically from the
  7.2 client: its message classes by field shape and by the 7.2 obfuscated names of known fields
  (each field name keeps one obfuscated name across 7.2 messages, e.g. `stage_id`, `difficulty`,
  `dungeon_id`, `cell_id`, `is_can_refresh`), and its packet code. No command id was found, so
  nothing enters `overrides.json`.
  - The 7.2 client has no such message:
    - `RoguelikeCardGachaNotify`: the 7.2 name of `is_can_refresh` is in one class only,
      `DoRoguelikeDungeonCardGachaRsp` 29382. That reply is the one roguelike reply the client
      reads: its dispatcher (0x1534AB7E0) has cases 29382 and 21232 only; the handler
      (0x153495D70) toasts a non-zero retcode, else posts the card list and the bool as client
      event 197, read only by 0x148550AC0, which sends nothing itself.
      `DoRoguelikeDungeonCardGachaReq` has no 7.2 class (none holds only `dungeon_id` and
      `cell_id`), so 29382 can reach the client only unrequested.
    - `RoguelikeEffectDataNotify`: nine 7.2 classes have `RogueEffectRecord`'s shape (a uint32
      list, two uint32 and a bool); none is listed twice by any class.
    - `EnterRoguelikeDungeonNotify`: no class holds two `uint64` lists and a map,
      `RoguelikeRuneRecord` is held only by `RogueStageInfo`, no class of `RogueCellInfo`'s
      shape is a map value, and the client has no `RogueCellState` enum (no enum value names a
      rogue cell state).
    - `StartRogueDiaryPlayReq` and its reply: no class holds `stage_id` and `difficulty` alone,
      and `RogueDiaryAvatar` (an `ActivityDungeonAvatar`, a status list and two uint32) has no
      7.2 class, nor its disable status enum. Every message holding that avatar
      (`RogueDiaryRepairInfoNotify` among them) is absent with it.
  - No command: `TriggerRoguelikeCurseNotify` (no 7.2 command has a uint32 list, a bool and two
    uint32; official 3.4 gives it no command id either).
  - Not placed, the shape too common and no field's 7.2 name known:
    `SelectRoguelikeDungeonCardReq` (one uint32) and its reply (a retcode and a uint32; 7.0's was
    7652), `DisableRoguelikeTrapNotify` (one uint32), `RoguelikeEffectViewReq` (two uint32 lists,
    ten commands) and its reply, and
    `RoguelikeRefreshCardCostUpdateNotify` (two uint32). The only command holding `item_id`'s 7.2
    name beside one uint32 is 27634 (`item_id` 5, a uint32 at 9); no dispatcher case for it was
    found, so it reads as a client request, not this notify.
  - Found on the way, not mapped here: `ActivityInfo` holds the roguelike detail at 7.2 field
    1468 under official's own spelling, `roguelike_dungoen_info`, which the dump names; base's
    `roguelike_dungeon_info` does not pair with it, so v72 drops the field. A `names.toml` entry
    or base rename maps it (follow-up for the protocol repository).
- [12-01-2026] `fix/proto-v72-gcg-export-checks` (protocol 42a5725 to 58a1ae0), static analysis of
  the 7.2 client for the card game numbers only the single-file export gives (input 1):
  - `GCGSettleNotify` 188: the 2722 class's reader takes tag 0x5E2 into its detail oneof as case
    188, beside 1481, 512 and 1843, and the settle handler keeps each case in a slot of its own.
    The case 188 class reads a uint32 at 7, a bool at 12 and a uint32 at 13, at the offsets the
    export gives `level_id`, `is_new_record` and `score`; its writer writes 7, 12, 13 in that
    order. Numbers and types agree with the export; the names stay the export's, as the settle
    page that shows them is not native code. The overrides now name the client as their source,
    and feature-gcg sends the detail (074, `SEND_INFINITE_SETTLE` removed).
  - `GCGPlayerField` 623: the player field reader takes a uint32 at tag 0x1378, and
    `GCGMsgDiscoverRefreshCount`'s step (case 1137) sets a side's model property from its
    `refresh_count` (11) for the side at its `controller_id` (12). Only these two halves are
    confirmed: that the duel load copies 623 into that property, which is what places 623 and not
    the uint32 at 62 or 1164 as the refresh count, is not re-checked (Tasks).
  - `GCGSettleNotify` 1843 (Automatic Artistry): the reader takes tag 0x399A as case 1843; its
    class reads a uint32 at 1 and one at 3 (not re-checked against its own reader), and the
    settle handler keeps it in its own slot. The dump gives the two the obfuscated names of the
    uint32s at 8 and 7 of the lineup message the activity detail carries (below). What the two
    hold is not read; base stays without the message (Tasks).
  - `GCGAutoBattleCardDetailInfo` (`ActivityInfo` 1700), read by the client's helpers for the
    activity of type 5201 (`NEW_ACTIVITY_GCG_AUTO_BATTLE_CARD`, activity 5230): the bool at 1 is
    the mode's open flag, read by the same check as `GCGFestivalDetailInfo`'s
    `is_gcg_festival_mode_open`; 9 wraps a list of lineups (the page checks it is not empty and
    lists each); 10 wraps one lineup and 13 is one lineup, each taken only when the lineup's
    uint32 at 7 or 8 is not 0, 10 before 13, to open the lineup page; the uint32 list at 6 fills
    the slots of a preparation list as long as the mode's first config row's count. A lineup
    holds a uint32 list, a list of cards (each a uint32 at 15 with its `token_list` at 13) and the
    uint32s at 7 and 8. Names for these are not recovered; nothing is mapped.
  - Not recovered: the request the Automatic Artistry page sends to start. No native sender sits
    with the mode's helpers or its pages, so the page's flow is not in native code.
  - Generator `--check` clean; bun tests pass. feature-gcg test
    `an_endless_swarm_settle_notify_carries_the_stage_s_score` seen failing first. In-game checks
    under PRO-319 and GCG-103, not run.
- [12-01-2026] (13:55:02) `docs/client-recovery-sweep`, client recovery for CHECKLIST section 4's
  client recovery lines, read statically from the 7.2 client: its message classes by field shape
  and by the 7.2 obfuscated names of known fields (a request and its reply share their fields'
  names, the reply adding `retcode`'s), and its packet code. Nothing enters `overrides.json`.
  - Chess (FEA-345, WLD-388): the 7.2 client has the classes and no command for any.
    `EnterChessDungeonReq` and its reply are named by the dump without a cmd id; they are the one
    pair holding `map_id`'s 7.2 name alone. `ChessPlayerInfoNotify` (one `ChessPlayerInfo`),
    `ChessSelectedCardsNotify` (a `ChessCardInfo` list), the class of `ChessPickCardNotify`'s
    shape (the one holder of a `ChessNormalCardInfo` outside the player info) and the two classes
    holding `left_monsters`' 7.2 name alone carry no cmd id either. `ChessPickCardReq`'s shape
    (`card_id`'s 7.2 name and a uint32) is held by a command-less pair; the one command pair of
    that shape, 118 and 7165, is not the pick: 7165's handler (0x14ED698C0) toasts a non-zero
    retcode, else raises client event 2774 without reading a card. `InBattleChessInfo` and
    `InBattleChessSettleInfo` still ride `MultistagePlayInfo` (555) and the settle (1470).
  - Irodori chess (WLD-389, FEA-358): no 7.2 command is `EnterIrodoriChessDungeonReq` or
    `IrodoriChessEquipCardReq`. The request and reply pairs holding `level_id`'s 7.2 name and
    one bool are 22129 and 2275 (the puzzle fighter's, 11-27) and three command-less pairs, one
    per bool name. 24485 and 24677 hold the level and a bool no reply holds, and their only
    immediates in the client code are metadata indexes and a decoder constant, not sends. No
    request of the level, a bool and a uint32 has a reply of the same names, so the equip pair
    (and the unequip pair) has no 7.2 request and reply pair.
  - Recommendations (ACC-177): `GetGameplayRecommendationReq` (3515)'s four variants base lacks
    are named by the dump: `reliquary_set_request` 802 (empty), `element_reliquary_set_request`
    1929 (`element_type` 6), `weapon_request` 1901 (empty) and `element_weapon_request` 989
    (`element_type` 6). The set responses (28383's 492 and 776, 9326's 2 and 8) list one entry
    type, which the dump calls `GameplayRecommendationReliquaryMainPropData` (the 11-30 override
    pairs base's share with `ACMHNELKAAA` instead): `permillage` at 2 (the share's 7.2 name), two
    uint32 lists at 14 and 6, a uint32 map at 4 and at 5 a map of uint32 to a message holding one
    uint32 map at 3. The weapon entry holds the `WeaponTier` values at 13, the
    `WeaponAvailabilityStatus` values at 11 (the dump names it `source`) and a uint32 at 15. The
    9326 handler (0x1507E0FA0, from dispatcher 0x150809C20) copies the set response's entries
    (the element one's for the two travelers) into the avatar's cache, then for each reliquary
    response keyed on `equip_type` appends both of its lists (the pairs at 7 or 9 and the shares)
    to that slot's two cached lists, stores the cache by avatar and raises client event 2344.
    The pages reading the cache were not traced, so the pair's two uint32s and the set entry's
    lists and maps stay unnamed.
- [12-01-2026] `fix/proto-v72-roguelike-detail-artistry-open` (protocol 58a1ae0 to 1fa2da1):
  follow-ups to the roguelike and card game recoveries above.
  - `ActivityInfo.roguelike_dungeon_info` pairs with the dump's `roguelike_dungoen_info` at 1468
    through an `overrides.json` entry with source `dump`, as `channeler_slab_info`'s spelling is
    handled, so the roguelike detail goes out on 7.2 (FEA-283). Its rune lists stay unmapped (the
    uint32 lists at 1 and 4), and so do `RogueStageInfo`'s other uint32s and its two bools at 5
    and 14, `is_in_combat` among them.
  - `RogueSwitchAvatarReq` is 7.2 1365, read statically from the 7.2 client: the class's cmd id
    getter (0x14A84E240) returns 1365, its only fields are a repeated uint64 at 6 and the uint64 at
    5 that carries `cur_avatar_guid`'s 7.2 name, its writer (0x14A84E2E0) puts 5 behind tag 40
    unmasked, and its sender (0x153D34E00), called from two team pages (0x148C0D8E0, 0x149BB3270),
    fills 6 with the page's onstage guid list after swapping one guid for the picked avatar and 5
    with the current avatar's guid; AstaPS gives it 1365 too. The 7.2 request has no `cell_id`
    or `dungeon_id`, so the spring check, which compares both with the running level, refuses
    it; `RogueSwitchAvatarRsp` has no 7.2 command id (PRO-178).
  - `GCGAutoBattleCardDetailInfo` gains base field `is_mode_open` (1), and `names.toml` maps it
    to the 7.2 bool at 1 (`LLAGDOFKIEJ`, offset 0x38), the field 074's client recovery found the
    mode page's open check reading for activity 5230 as it reads Heated Battle Mode's
    `is_gcg_festival_mode_open`. The list at 6 and the messages at 9, 10 and 13 stay unmapped.
    feature-activity's `GCG_AUTO_BATTLE_CARD` kind sets it while the schedule's mode is open
    (GCG-65, PRO-320).
  - Tests (proto-v72 golden, each failing before its mapping):
    `v72_activity_info_takes_the_roguelike_detail_at_1468`,
    `v72_rogue_switch_avatar_req_takes_the_onstage_list_at_6_and_the_current_avatar_at_5`,
    `v72_automatic_artistry_detail_takes_its_mode_open_flag_at_1`. Generator `--check` passes;
    the field audit with the export finds nothing new differing. In-game checks under FEA-283,
    PRO-178, PRO-320 and GCG-65, not run.
- [12-01-2026] `feat/player-core-recommendation-variants` (protocol d4d318f to 9abc8ea, ACC-177):
  the recommendation set and weapon messages the 12-01 sweep recovered.
  - Base: `GetGameplayRecommendationReq` gains the dump's four variants
    (`reliquary_set_request` 6, `element_reliquary_set_request` 7, `weapon_request` 8,
    `element_weapon_request` 9) and their four request messages (`element_type` 1 on the element
    ones). The set entry is the new `GameplayRecommendationReliquarySetData` (Open Shen name: the
    7.0 dump leaves it obfuscated and 7.2's name is 3.4's main prop share) holding `permillage`
    alone; both set responses list it as `main_prop_data_list`, the element one at a new 4 with
    its old share list at 1 reserved. The weapon entry's `unknown_1` (5000) is renamed
    `use_weapon_id`, the 7.0 dump's name for its only uint32.
  - v72, in `overrides.json` with source `dump`: the set entry pairs with the dump's
    `GameplayRecommendationReliquaryMainPropData` (`permillage` 2 by name), the set responses'
    lists land at 4 and 10 by name, and the weapon entry's `weapon_tier`, `availability_status`
    and `use_weapon_id` at 13, 11 and 15. The variants map by name at 802, 1929, 1901 and 989.
    Goldens: `v72_gameplay_recommendation_req_asks_sets_at_802_and_1929_and_weapons_at_1901_and_989`,
    `v72_gameplay_recommendation_rsp_lists_set_shares_and_weapon_entries`, both seen failing on
    the unmapped messages.
  - Still unmapped: the set entry's two uint32 lists (14, 6) and two maps (4, 5), the reliquary
    responses' two-uint32 pairs (7, 9) and 9326's set lists at 2 and 8, which base lacks (which
    of the two is the element one is unread).
- [12-01-2026] (19:04:13) `fix/proto-v72-world-watcher-ugc-fields`, static analysis of the 7.2
  client (QST-292, PRO-322, PRO-276).
  - The world watcher messages exist in 7.2 (base commands 1994 to 2000, `names.toml`): every
    command class has a 16-byte-aligned cmd id getter, and the version dump's export holds a class
    for each of 4012 cmd ids, the world watcher ones among them, unnamed. Their module (methods
    0x14D1D2710 to 0x14D1D3A50) has one dispatcher (0x14D1D3630) for 932, 6688, 20830, 22037 and
    22676: 932 clears the module's table (0x14D1D2C60) and refills it, 6688 and 20830 upsert into
    it (0x14D1D3040, keyed by the info's uint32 at offset 0x20), 22676 and 22037 only show a
    non-zero retcode's text. The take sender (0x14D1D2850, twelve call sites) builds the class on
    9080, the batch sender (0x14D1D33C0) the class on 2124. A watcher missing from the table reads
    as 0 of its row's progress, not taken (0x14D1D2AD0).
  - Mapped: `WorldWatcherAllDataNotify` 932 (list 6), `UpdateWorldWatcherNotify` 20830 (info 3),
    `WorldWatcherInfoUpdateNotify` 6688 (list 1), `TakeWorldWatcherRewardReq` 9080 (id 2) and
    `Rsp` 22676 (id 5, retcode 15), `TakeWorldWatcherRewardBatchReq` 2124 (list 3) and `Rsp`
    22037 (list 6, retcode 12). `WorldWatcherInfo` is the class the dump labels
    `FleurFairGallerySettleInfo`: its fields share the obfuscated names of `ActivityWatcherInfo`'s
    `watcher_id` 14, `cur_progress` 4, `total_progress` 15 and `is_taken_reward` 1, and only the
    world watcher notifies hold it, so base `FleurFairGallerySettleInfo` is unpaired (its
    `energy_stat_map` 10 mapping goes) and the map at 10 is `gallery_state_map`, no reader found.
    `ACTION_REASON_TYPE_WORLD_WATCHER` (1206) joins base from the dump's action reason enum.
  - `UgcMusicBriefInfo`, settled from the client: the `SaveUgcRsp` handler (0x14983CF30) stores
    the returned brief in the beatmap list (0x149838140), matching an entry by the uint64 at
    offset 0x48, field 5, and the `SaveUgcReq` sender (0x14982C8B0) writes the beatmap's own guid
    there and a second guid at 0x70, field 8. So `ugc_guid` 5 and `import_from_ugc_guid` 8 hold,
    the overrides cite the client and `name_translation.toml`'s swapped pair is corrected. Not
    settled: `is_played` 13, `is_published` 3, `is_psn_platform` 4, `is_changed_after_publish`
    10, `publish_time` 2 and `save_time` 15 keep their AstaPS numbers. The sender writes none of
    them (only the guids, `music_id` 1, `max_score` 11 and fields base lacks: 6, 54, 759, 1353,
    1763, 2018), they are server-filled, and no reader of the bools at 0x88 to 0x8B was located in
    the UGC module. The server never fills the brief (FEA-222), so nothing reaches the wire.
  - Tests (proto-v72 golden, each failing before its mapping):
    `v72_world_watcher_all_data_notify_lists_the_infos_at_6_on_932`,
    `v72_update_world_watcher_notify_carries_the_info_at_3_on_20830`,
    `v72_world_watcher_info_update_notify_lists_the_infos_at_1_on_6688`,
    `v72_take_world_watcher_reward_takes_9080_and_22676`,
    `v72_take_world_watcher_reward_batch_takes_2124_and_22037`. Generator `--check` passes, bun
    tests pass. Protocol `a79c79f`. In-game checks under PRO-322 and QST-292, not run.
- [12-01-2026] (19:30:43) `fix/proto-v72-world-watcher-ugc-fields`, `MeetNpcReq` from the 7.2
  client (PRO-323).
  - The class on 25332 (cmd id getter 0x153D9B850) holds one uint32 at 8 (instance offset 0x18),
    which the dump names `npc_id`. Its sender (0x14B9B3B60) walks the module's pending NPC ids and
    sends one request for each id not yet in the module's met set; the same module's `MeetNpcRsp`
    2738 handler (0x14B9B5F50) adds `npc_first_met_id` to that set when the retcode is 0, and its
    dispatcher also takes `MetNpcIdListNotify` 4368. So `MeetNpcReq` is 25332 with `npc_id` 8.
  - Test (proto-v72 golden, failing before its mapping):
    `v72_meet_npc_req_takes_the_npc_at_8_on_25332`. Protocol `22f99e7`. In-game check under PRO-323,
    not run.
- [12-01-2026] (19:37:31) `docs/settle-static-client-recovery` (protocol 9abc8ea to 2bb3cf7; the
  bump also carries fb9e2fc, 08e0cf2 and a79c79f, the world watcher messages and the music brief
  guids): the catalogue's client recovery lines that a static audit of the 7.2 version dump (the
  dump) and the single-file export (the export) settles, by the census rule of the 11-27
  (19:35:17) entry: an export class without a `CmdId` has no 7.2 command, and a field's
  obfuscated name is the same in every class. Nothing enters `overrides.json`; the settled
  catalogue and checklist lines move to `prerequisite`.
  - Absent from 7.2 as commands:
    - `StartEffigyChallengeReq`, `SelectEffigyChallengeConditionReq` and
      `TakeEffigyFirstPassRewardReq` (FEA-245, FEA-367, PRO-160): their classes have no `CmdId`,
      nor has any of the five classes holding the condition pick's names; the dump names the
      first pass reward request without one.
    - `CrystalLinkEnterDungeonReq` (FEA-255): named by the dump without a `CmdId`; its team info
      sits only in command-less classes.
    - The Channeller Slab loop dungeon and assist requests (PRO-161, FEA-247, FEA-248): named by
      the dump without a `CmdId`, as are the classes holding their fields.
    - `FleurFairMusicGameSettleReq` and `FleurFairReplayMiniGameReq` (PRO-179, FEA-279), beside
      the start the 11-27 census settled: the four classes holding the combo and score names have
      no `CmdId`, and the dump names the replay without one.
    - `ElectroherculesBattleSelectDifficultyReq` (FEA-285): none of the classes holding its names
      has a `CmdId`, and the dump names its reply without one.
    - `SelectAsterMidDifficultyReq` and `AsterMidCampInfoNotify` (FEA-285); `AsterLittleInfoNotify`,
      `AsterMidInfoNotify` and `AsterLargeInfoNotify` have no class at all, their detail types
      sitting only in a command-less class.
    - `LanternRiteDoFireworksReformReq` (FEA-285, PRO-177), `FungusRenameReq` (PRO-176) and
      `VintageMarketDeliverItemReq` (FEA-341, PRO-175): the one class holding their fields has no
      `CmdId`.
    - `BartenderLevelProgressNotify`, `BartenderGetFormulaReq` and `BartenderCancelOrderReq`
      (FEA-285, PRO-173): named by the dump without a `CmdId`. The cancel is the weaker case, read
      from its reply's class having none.
    - `GachaActivityPercentNotify` and the take reward pair (FEA-346): no `CmdId` on their classes.
    - `IrodoriMasterGalleryCgEndNotify` and `IrodoriMasterGallerySettleNotify` (FEA-358): the one
      command holding their names is 28314, the fungus training settle; the master settle info
      rides `DungeonSettleNotify` (26907) at 1352 instead.
    - `BuoyantCombatSettleNotify` (FEA-285): the only commands holding its names are 1700 and
      7464, both mapped home settles.
    - `RogueDungeonPlayerCellChangeNotify` (FEA-283): the classes of its shape have no `CmdId`.
    - `GalleryBalloonShootNotify`, `GalleryBulletHitNotify`, `GalleryFlowerCatchNotify` and
      `GalleryFallCatchNotify` (PRO-184, WLD-344): the first two's classes have no `CmdId`; the one
      command holding the flower catch's names is 6303, `HomeBalloonGalleryScoreNotify`; the only
      class holding four of the fall catch's names has no `CmdId`.
    - `SeaLampContributeItemReq` and `SeaLampTakeContributionRewardReq` (PRO-174): no class holds
      `config_id` with `activity_id`, and the commands holding the contribution's names are reward
      batch replies.
  - Unreachable rather than unplaced: the rogue diary's room, repair, reset and settle messages
    (FEA-283), as no 7.2 run starts (`StartRogueDiaryPlayReq` and `RogueDiaryRepairInfoNotify`
    are absent, the 12-01 roguelike entry); `GetActivityScheduleReq` and `GetOpActivityInfoReq`
    (FEA-228), which no 7.2 module sends (062's live trace); `PlayerGetForceQuitBanInfoReq`
    (FEA-331), sent only from a hide and seek play's leave flow that no 7.2 play reaches (071
    11-29); the custom dungeon list, enter and save requests (FEA-223), which no 7.2 command
    carries (073 11-28); `StartArenaChallengeLevelReq`, replaced by the 7.2-only check and enter
    requests (PRO-159, DUN-113).
  - Settled earlier, only the catalogue wording lagged: `GCGLimitsInfo` maps `limit_type` 4 and
    `limit_value` 13 (GCG-96); the rune equip and trigger requests (11-27 third pass), the coin
    collect skill choice, the salvage mark and the blessing accept (11-27 census).
  - `GadgetPlayInfo` (1 to 6, `crucible_info` 21), `GadgetCrucibleInfo` (`mp_play_id` 1,
    `prepare_end_time` 2) and `SceneGadgetInfo.play_info` (100) carry their shared numbers in the
    dump, so `play_info` goes out right on 7.2 (WLD-202). The golden
    `v72_gadget_play_info_keeps_the_shared_numbering_at_gadget_100` pins it; it passed on its
    first run, as nothing was unmapped.
  - `RoguelikeSelectAvatarAndEnterDungeonReq` (9347) is not fieldless in 7.2: the dump gives
    an unnamed uint32 at 7 (likely the stage) and two uint64 lists at 12 and 8. Which list is
    onstage is not read, so v72 maps none of the three yet (FEA-283, PRO-178, QST-260, QST-286).
  - Still client recovery: `EffigyChallengeV2ChooseSkillReq`, `BartenderCompleteOrderReq` (its
    reply is 22650), `StartBuoyantCombatGalleryReq`, `FungusCultivateReq`, `RogueCellUpdateNotify`,
    the Vintage Market store requests, `GalleryBalloonScoreNotify`, `GalleryFallScoreNotify`,
    `GalleryBrokenFloorFallNotify`, `SeaLampTakePhaseRewardReq`, the gacha activity's create
    robot, reset, next stage and element messages, and the UGC requests.
- [12-01-2026] (01:57:17) `fix/proto-v72-client-recovery-batch-1`, static analysis of the 7.2
  client (protocol 22f99e7 to a7007b1).
  - Pari search (FEA-173), mapped with goldens seen failing first. The pari search module's
    dispatcher handles `OfferingPariSearchRsp` 22277 (retcode 3, `offering_id` 4),
    `OfferingPariSearchResultNotify` 7387 (`hint_center_pos` 9, `offering_id` 8, `group_id` 2,
    `config_id` 7, `hint_radius` 12, the uint32 it makes the hint mark's radius; 4 and 11 are
    7.2-only) and `OfferingPariSearchFinishNotify` 21119 (`offering_id` 2, `group_id` 6,
    `config_id` 8). Its sender builds `OfferingPariSearchReq` 4168 (`offering_id` 3), the only
    one of the three unmapped `offering_id`-only commands it builds. The offering module sends
    `OfferingPariTakeFinishRewardReq` 28497 (`offering_id` 7) with offering 6, the pari row of
    `OfferingPariExcelConfigData`, and handles `OfferingPariTakeFinishRewardRsp` 6529
    (`item_list` 15, retcode 11, `offering_id` 7). `OfferingPariDetailData` at 571 holds one bool
    (2, `is_taken_finish_reward`) and one uint32 (13). Base gives the request, the hint notify
    and the reward request commands 2001 to 2003.
  - The custom gadget edit sender switches on the root's custom gadget type, numbered as the 6.7
    to 7.1 clients' type enum: furniture (1) and fairy tales (10) send
    `HomeEditCustomFurnitureReq` 2609, the flower (2) a cmd-less class with activity 2200's
    schedule, island mountain (5) 23830, cat cafe (8) and fairy tales big world (11) cmd-less
    classes, adventurer statue (12) 28663. No case covers the snowman (3), the Irodori flower (4)
    or the Graven Innocence carve (6), so the 7.2 client sends neither
    `WinterCampEditSnowmanCombinationReq` (FEA-343) nor `IrodoriEditFlowerCombinationReq`
    (FEA-358, QST-286): prerequisite. 27629 keeps its Irodori module handler.
  - `RoguelikeSelectAvatarAndEnterDungeonReq` (9347): no 7.2 code builds it (its type is
    reached only by its clone, its parser and the message registry), and a module dispatcher
    takes it from the server, copying the list at 12 and the list at 8 into two module lists
    and raising client event 2248. The 7.2 client sends no roguelike entry: prerequisite
    (FEA-283, PRO-178, QST-260, QST-286). Which list is onstage stays unread; v72 maps none.
  - `SetH5ActivityRedDotTimestampReq` (4759): no 7.2 code builds it either, so FEA-373's check is
    blocked on a prerequisite and its reply and `GetAllH5ActivityInfoReq` have no sender to
    place them by. Base gives `GetAllH5ActivityInfoReq` 2004 and
    `SetH5ActivityRedDotTimestampRsp` 2005 (the assumed answer, as the world watcher messages
    got).
  - `CONST_VALUE_MECHANICUS_ROTATION_PARAM` (229 in the 7.1 client's enum): the 7.2 client's two
    const value lookups are called with about 150 ids, 230 (the card param) among them, never
    229, so the client does not read the rotation slots; 079 "Mechanicus rotation slots" stays
    server data (WLD-387).
- [12-02-2026] `docs/blocker-rule-reword`, the catalogue's client recovery lines under the
  blocker rule (human, 12-02): a line the 7.2 client can still answer waits on its method (IDA, a
  runtime read of the 7.2 client, the version dump); a line it cannot answer is a prerequisite.
  A census of the export by the rule of the 11-27 (19:35:17) entry settles these as absent:
  - `IrodoriFillPoetryReq` and `IrodoriScanEntityReq` (QST-286): the poetry theme data sits only in
    `IrodoriPoetryData` and in one command-less class of `IrodoriScanEntityRsp`'s shape, and no
    class has `IrodoriFillPoetryRsp`'s shape (theme and retcode).
  - `EchoShellTakeRewardReq` (FEA-285): the dump names its reply without a `CmdId`.
  - `BartenderStartLevelReq` (FEA-285): the one class of its reply's shape (order list, time,
    retcode, level id) has no `CmdId`.
  - `AsterMiscInfoNotify` (FEA-285): the credit and token are `AsterActivityDetailInfo` 6 and 7,
    held by the detail alone, so the credit rides the next activity info.
  - `RogueCellUpdateNotify` (FEA-283): the cell id's name is held only by three command-less
    classes, none with the dungeon id, and no `RogueCellInfo` class exists.
  - `GearActivityFinishPlayGearReq` (FEA-286): its class and its gear column class have no
    `CmdId` and nothing holds them; with the start requests both gear plays are absent.
  - `ChessManualRefreshCardsReq` (WLD-388): unreachable, as no chess run starts (12-01 entry).
  - The winter camp gift, wish and accept requests (FEA-343): their data shapes sit only in
    command-less classes.
  - `ExpeditionStartReq` and its reply (PRO-182, FEA-259): their classes have no `CmdId`.
  - Weaker, so their lines wait on an IDA confirm: `GalleryBalloonScoreNotify` (no class holds the
    gallery id beside a map), `GalleryFallScoreNotify` (no class of `FallPlayerBrief`'s shape) and
    `GalleryBrokenFloorFallNotify` (the two unmapped commands holding the gallery id and one
    uint32, 21511 and 3525, carry the end time) (WLD-344, PRO-184); `FungusCultivateReq` (PRO-176:
    no class of its reply's shape, retcode, the new record flag and one uint32).
  - Not client data after all: `GCGMsgCardHenshin` is in the dump (GCG-81, nothing to recover); the
    Automatic Artistry battle's phase changes, skill pick and action cap, what
    `CALL_PLAYER_TRAIN_IN_RANGE` and `SPECIFIC_WIDGET_ATTACHED` count and the Theater's Moon and Star
    reaction tally are server behaviour (079); the Wonderland play messages wait on those plays.
- [12-01-2026] (21:44:03) `fix/proto-v72-client-recovery-batch-a`, static analysis of the 7.2
  client for the activity command ids still on client recovery (protocol 22f99e7 to 9bf2502; the
  bump also carries 8198423, 1ebbc5f and a7007b1, another branch's pari search and web event
  commits already on the protocol's main).
  - Mapped: `BartenderCompleteOrderReq` is 1054 (FEA-285, PRO-173). The class `AMMEKGHBFND`
    (cmd id getter 0x1523745D0, `mov ax,41Eh`) holds `parent_quest_id` at 4 (instance offset
    0x18) and one more uint32 at 11 (0x1C). Its one sender (0x1534A5A40, in the quest module)
    files the caller's callbacks under 11 before sending; the module's dispatcher (0x1534B2750)
    hands 22650 to 0x1534AA2E0, which takes those callbacks back by the reply's uint32 at 2, the
    same obfuscated name (`MLNKCMGINBF`), and looks the order row up by it. The three callers
    (0x153E7A470, 0x150F02E00, 0x14BAE7110) send that row's key at 11 and its parent quest at 4,
    so 11 is the order's quest, base's `quest_id`, and the reply's 2 is the same quest. The
    export's 7-field class shaped like 3.4's request (`LBNKECBAODJ`) has no `CmdId`, so it never
    goes out as a command.
    The 7.2 request carries no materials, cup or order list, so the server's 3.4 flow answers it
    with a failure; what the 7.2 server does with the quest alone is not known, and the base
    request gains no `parent_quest_id` until it is. Golden
    `v72_bartender_complete_order_takes_the_quest_at_11_on_1054_and_2_on_22650`, seen failing
    first.
  - Absent from 7.2: `StartBuoyantCombatGalleryReq` and its reply (FEA-285). No command class
    holds `gallery_id` beside a second uint32 except 3525 and 21511 (their uint32 is `end_time`)
    and `GalleryPreStartNotify`, and none holds `gallery_id`, a uint32 and a retcode, the 3.4
    reply's shape. The gallery-id-only requests are not the start: 4320's sender (0x150B84B10)
    sends the gallery manager's current gallery, 1722's (0x150B84D50) is reached from one page,
    and 24524's (0x14ED4C2F0) from two activity module closures; none carries a level.
  - Read but not settled: 7781 (a schedule id and a retcode, activity dispatcher handler
    0x14ED0B1B0) sets the bool at 0x2C of the salesman detail (`ActivityInfo` 14) on success, so
    it is the salesman special reward reply, not Aster's; 8338 (the same shape, handler
    0x14ED7E780) only raises client event 1709, so `TakeAsterSpecialRewardReq` stays open. The
    effigy V2 requests, `CoinCollectLevelData.last_choose_skill_no`, the gacha activity
    messages, the brick breaker lists and the expedition notify and detail order were not reached
    this pass.
- [12-01-2026] (22:05:00) `fix/proto-v72-client-recovery-batch-b`, a second static pass over
  the 7.2 client for the activity command ids still on client recovery (protocol a7007b1 to
  f0f3b5c; the bump also carries 9bf2502, another branch's bartender mapping already on the
  protocol's main).
  - Mapped: `SalesmanTakeSpecialRewardReq` is 4540 (`schedule_id` 2) and its reply 7781
    (`retcode` 5, `schedule_id` 7); base gains them as commands 2006 and 2007. The 4540 class
    (cmd id getter 0x14F213C50) has one sender in the activity module (0x14ED8CAA0), called only
    from a click method of the salesman page (0x14CA37860) with the 1205 activity's schedule id;
    that page's event method (0x14CA374F0) refreshes on client event 720, which only the 7781
    handler (0x14ED0B1B0) raises. That handler sets the detail's bool at instance offset 0x2C
    (field 9, the special reward flag); 29329's handler (0x14ED37600, `SalesmanDeliverItemRsp`)
    sets the other bool, at 0x2D (field 1). The page's refresh (0x14CA379C0) sends the other
    schedule-only salesman request, 7738, likely `SalesmanDeliverItemReq`; it stays unmapped, as
    nothing on the server handles the delivery. Golden
    `v72_salesman_special_reward_takes_the_schedule_at_2_on_4540_and_7_on_7781`, seen failing
    first.
  - Absent from 7.2: a client-sent brick breaker start (FEA-374). 5980, the dump's
    `SingleStartBrickBreakerReq`, is a case of the quest module's two receive dispatchers
    (0x1534B2750 and 0x1534B49D0), whose handler (0x1534787E0) keeps the uint32 at 10; nothing
    but its parser and clone builds the class, so the client never sends it, and no command has
    `SingleStartBrickBreakerRsp`'s shape.
  - Absent from 7.2, by census: `EffigyChallengeV2ChooseSkillReq` (FEA-246, PRO-160: no unmapped
    command holds `level_id` beside one other uint32) and `ExpeditionChallengeEnterRegionNotify`
    (PRO-182: no unmapped command holds an id beside a bool; the only such command is the card
    game replay favourite request). The gacha activity's reset and next stage replies (retcode at
    1, `stage_id` at 2) exist only in four command-less classes (FEA-346).
  - Read but not settled: `EffigyChallengeV2EnterDungeonReq` (no command has the 3.4 request's
    shape, `level_id` beside two uint32s, but 24782 and 29399, a retcode, a uint32 the export
    names by `difficulty` and `level_id`, are unplaced replies that could answer a changed request);
    `TakeAsterSpecialRewardReq` (8338's handler, 0x14ED7E780, raises client event 1709 and touches
    no Aster detail); the expedition detail's 2 and 6 (the 1301 lookups found are open state
    checks, not page readers); the gacha activity's create robot and element messages (their
    shapes fit hundreds of classes). The Vintage, Fungus Fighters and winter camp targets were
    not reached: 26325 (a list of the store op info at 12) and 21520 (one at 9) are the store
    request candidates, seven unmapped commands hold two uint32 lists for the fungus training
    pick, and 29054, 33 and 6388 (a stage id alone) for the hunting start and camp finish.
- [12-01-2026] (22:50:00) `fix/proto-v72-client-runtime-reads`, runtime reads of the 7.2 client
  for the client recovery lines static analysis could not settle.
  - Settled as unread: `AddNoGachaAvatarCardNotify` (8119, class `LAMKMLDFFAI`). Wire 12 lands in
    `KMKCCIDOEAM` (0x24), wire 2 in `LAIHNKJBOCL` (0x30), `avatar_id` 6 in `NLNJDCDLHHE`, `reason`
    14 in `BBAODGPBJLN`, `item_id` 13 in `PJAGIOHBKLD`. The handler (`HBIJFOJIFAH.BDNDKECIOKL`)
    and the new character card were run with both fields forced to 90 and 6 before the handler:
    the card drew the same, name and stars only, no level or ascension. Nothing in 7.2 tells the
    two apart, so the guess stays and ACC-129's level check is blocked (PRO-60).
- [12-01-2026] (22:50:16) `fix/proto-v72-client-recovery-batch-b2`, a third static pass over
  the 7.2 client (protocol f0f3b5c to 4c4c8ec).
  - Corrected: 4540 is `SalesmanDeliverItemReq` (`schedule_id` 2), not the special reward
    request; `SalesmanTakeSpecialRewardReq` is 9914 (`schedule_id` 3). The salesman detail's
    fields sit in the export's order (the map at 0x18, `day_index` at 0x38, where the page reads
    it). 9914's only sender (0x14ED92450) is called from a salesman talk method (0x1533C1160) only
    while the detail's 8 (0x30) is at least its 10 (0x24) and its bool 9 (0x2C) is clear, the
    bool the 7781 handler sets; otherwise the talk shows the reward preview at 3 (0x3C). 4540's
    click (0x14CA37860) belongs to the page whose refresh lists the day's items and keys its state
    on bool 1 (0x2D), the bool the 29329 handler (`SalesmanDeliverItemRsp`) sets. 7781 stays the
    special reward reply. Base gives `SalesmanDeliverItemReq` command 2008.
  - Mapped: `GetAuthSalesmanInfoReq` is 7738 (`schedule_id` 13), sent at the end of that page's
    refresh, and `GetAuthSalesmanInfoRsp` 9824 (`schedule_id` 7, `day_reward_id` 9, `retcode` 3):
    its handler (0x14ED2EAA0) raises client event 807 with the reward, which the page shows; the
    reward's token is the detail's 15, the dump's pairing for `day_reward_id`. Base gives them
    commands 2009 and 2010. Official 3.4 answers it from `SalesmanMpActivity`, the 1205 kind the
    page reads. Goldens `v72_salesman_special_reward_takes_the_schedule_at_3_on_9914_and_7_on_7781`,
    `v72_salesman_deliver_takes_the_schedule_at_2_on_4540_and_2_on_29329` and
    `v72_auth_salesman_info_takes_the_schedule_at_13_on_7738_and_the_reward_at_9_on_9824`, seen
    failing first.
  - Absent from 7.2, by trace: `TakeAsterSpecialRewardReq` (FEA-285). None of the 31 functions
    that test `ActivityInfo` for the Aster detail (case 1143) calls an activity module request
    sender, and none of the unmapped schedule-only requests that have a sender (27467, 25370,
    20151, 27449, 23401) is sent from one of them; 22928 and 25480 have no sender. 8338, the one
    unmapped reply holding only a schedule and a retcode, raises client event 1709 and touches no
    detail; the event's taker (0x151E91AF0) is a list component that clears its waiting flag.
  - Read but not settled, leads for the next pass: 26325's class is built by nothing but its own
    methods and the message registry, so the client never sends it; 21520's one builder
    (0x14FEC5E10) is a converter shared by four callers, and the class it fills holds the
    `avatar_id` and `skill_id_list` tokens, so it is not the Vintage store op info. 29054's sender
    (0x14ED690C0) is called from 0x14F30EAB0 with an id read off the activity module's entry 250;
    6388's (0x14ED395F0) from 0x14BD1D910, 0x14D043D70 and 0x152B3D990; 33 and 8851 have no
    sender. 24782 and 29399 share the token pair `level_id` and `difficulty` with dozens of 7.2
    level entries (2142, `IrodoriMasterStartGalleryReq`, among them); 29399's handler
    (0x14ED0BDA0) special-cases 13554 (`RETCODE_ACTIVITY_DUNGEON_TYPE_MISMATCH`), 24782's is
    0x14ED1A910. The coin collect level data's five unnamed uint32s sit at 0x28 (8) and 0x30 to
    0x40 (3, 4, 7, 5) in the export's order; its choose skill messages have no 7.2 command.
- [12-02-2026] (00:27:31) `fix/proto-v72-salesman-detail-fields`, the rest of the 7.2
  `SalesmanActivityDetailInfo` from the third pass's offsets (protocol 4c4c8ec to 2042fd7).
  - Mapped: `is_today_has_delivered` 1 (bool, 0x2D, the one 29329's handler sets),
    `special_reward_preview_id` 3 (uint32, 0x3C, the talk's preview), `deliver_count` 8 (uint32,
    0x30) and `cond_day_count` 10 (uint32, 0x24), the pair the talk compares before it sends 9914,
    `is_has_taken_special_reward` 9 (bool, 0x2C, the one 7781's handler sets) and
    `day_reward_id` 15 (uint32, 0x28, the token 9824's `day_reward_id` shares). Numbers and types
    are the dump's; the field each pairs with is the third pass's reading of the talk method and
    handlers. Golden
    `v72_salesman_detail_takes_the_delivery_and_special_reward_fields_from_the_client`, seen
    failing first.
  - Left unmapped: 12 (uint32, 0x34), the one 7.2 field left, which leaves base
    `last_deliver_time` by elimination; nothing read reaches it, and official 3.4 never fills it.
- [12-02-2026] (04:05:54) `fix/proto-v72-capture-abyss-pari`, static analysis of the 7.2 client
  (protocol 7d8b4ef to a168a6f), goldens seen failing first.
  - Pari search (FEA-173): the candidates hold. The cmd id getters of the classes on 22277, 21119
    and 6529 return those ids; the pari search module's dispatcher takes 22277 and 21119, the
    offering module's 6529, and the module's one sender (0x14B2F8A20) builds the class on 4168
    with the offering at 3, the only code that allocates it. `OfferingPariDetailData`'s uint32 at
    13 stays unset: no direct caller of its one accessor (0x14CA45FA0) was found, so it stays a
    Reveal button candidate. The hint notify's 4 is `map_layer_id` (the obfuscated name
    `EnterMapLayerReq.map_layer_id` and `OneoffGatherPointDetectorData.map_layer_id` carry),
    handed to the hint mark with the position; 11 goes to the mark beside it under a name only the
    detector data and one map mark class share, its meaning unread, so it stays unmapped.
  - `AvatarLinneaSkillCaptureNotify` is 5923 (getter `mov ax,1723h`). Its handler (0x14BDB2BD0)
    reads only the retcode at 12 and shows a hint when it is 14780 (`RET_SKILL_CAPTURE_OVER_LIMIT`),
    so the client expects it when a catch is refused for the week's spent nets; the uint32s at 10,
    6 and 15 are read by nothing and stay unmapped. Base gives it command 2011.
  - `CaptureAnimalByAvatar` reaches the server as an ability invoke (static, likely): its config
    class (JPJDAHADFPD) returns true from the action flag (vtable slot 14) that `ServerLuaCall`
    and `GenerateElemBall` also set and `FireEffect`, `TriggerAbility`, `KillSelf` and `HealHP`
    do not; the base action's local runner (0x14C57FB90) returns without running an action that
    sets it, so the client leaves it to the server.
  - Abyss war (QST-59, QST-286): the level and region states come on 29802 (getter `mov
    ax,746Ah`, 7.0's 28011), stored whole by the quest module (0x153481C50): levels at 9 (level
    15, state 5), regions at 6 (region 1, state 4); base `QuestAbyssWarDataNotify`, command 2012,
    with the client's two status enums. Its repeated messages at 4 (a uint32 and a bool) and 12
    (a list, two int32s and a uint32, likely the account values) and the uint32 at 11 are left
    unmapped. The Abyss war map page asks to start a level whose state is not 3 with 1864 (getter
    `mov ax,748h`; sender 0x1534A39C0, the level id at 8), base `QuestAbyssWarStartLevelReq`,
    command 2013; once the notify shows the level running, the page sends the level row's region
    on 1708 (one uint32 at 11; the quest module also sends it with 0). What 1708 asks of the server
    is not read, so it stays unmapped and no start request for a region alone was found.
  - `IrodoriEditFlowerCombinationRsp` 27629: its handler (0x1505D6CA0) copies the bool at 13 and
    the bool at 10 into two activity module flags that 1353's two bools and module resets also
    write; the flags' getters have no direct caller, so which is `is_already_finished` and which
    `is_can_take_reward` is not settled. The client never sends the request (12-01 entry), so the
    reply stays retcode-only.
- [12-02-2026] (05:52:00) `fix/proto-v72-eye-point-region-fields` (protocol 400f359, PRO-34,
  WLD-360): `PlayerEyePointStateNotify` maps `region_group_id` at 13 and `region_config_id` at 14,
  as 7.2 sends them (079 "Eye point region ids"), the reverse of the 11-30 guess. The golden test
  was seen failing first. Open Shen sets both by name in world-scene `eye_notify`, so the group
  and config ids reach the swapped numbers with no change there.
- [12-02-2026] `feat/player-quest-abyss-war-region-start`, static analysis of the 7.2 client
  (protocol 3bdae1a, QST-59, QST-77, QST-286), the golden test seen failing first.
  - `QuestAbyssWarSetLimitRegionReq` is 1708 (getter `mov ax,6ACh`, class DMIDENNMBID), base
    command 2014: one uint32 at 11 under the obfuscated name of the region entry's
    `limit_region_id`. Its one sender (0x1534A4A10, quest module) is called by the Abyss war map
    page (0x1536BB1A0) with the region of a level in state 3, both when a running level is picked
    and once a level it asked to start runs, and by the in-level region watcher (0x1499FEBF0) with
    0 once the avatar has stayed outside every watched region for 5 s. No other message carries
    the region id's name and the quest module handles no reply for it, so the client waits on no
    reply; the server's 29802 is assumed.
  - The watcher reads the regions in states 2, 3 and 4 from 29802's list at 6 (confirmed) and,
    when the avatar enters one, the quest module (0x15348F070) sends 9393 (class JKPDFEDHAGB, one
    uint32 at 6). Left unmapped: nothing on the server needs it yet.
  - 29802's list at 12 has the entry type of the list the 7658 reply carries, whose handler raises
    the client's `AbyssWarAccountRsp` event, so it is the account values; the entry's uint32 at 2,
    int32s at 6 and 14 and list at 11 are not told apart. The list at 4 (a uint32 at 4 and
    `is_open` at 1) is copied into the Abyss war data with nothing found reading it further, and
    nothing found reads the uint32 at 11. All three stay unmapped.
- [12-02-2026] `feat/player-quest-abyss-war-account`, static analysis of the 7.2 client (protocol
  3bdae1a to 7ab3146, QST-59, QST-77), the golden tests seen failing first.
  - `QuestAbyssWarAccountReq` is 7295 (getter `mov ax,1C7Fh`, class HOGMPPKOPKF), base command
    2015, with no field. Its one sender (0x1534848D0, quest module) is called only by the Abyss
    war battle report page (`MonoAbyssWarBattleReportDialog`) as it opens (0x14A9F86D0).
  - `QuestAbyssWarAccountRsp` is 7658 (getter `mov ax,1DEAh`, class PMLMLFGDKLC), base command
    2016: the retcode at 6, the account list at 11. Its handler (0x15347CCC0) shows a nonzero
    retcode, else clones the list into the Abyss war data and raises the page's redraw event.
  - `QuestAbyssWarAccountInfo` is the entry of that list and of 29802's list at 12
    (`account_info_list`): `type` at 2 (the dump's own name; a `QuestAbyssWarAccountExcelConfigData`
    id, 1001 to 1006), `value` at 6, `stage_list` at 11 and `start_value` at 14.
    `QuestAbyssWarAccountStage` holds `index` at 7 and `change_list` (repeated int32) at 12.
  - What the page shows: the main rows are types 1002, 1003 and 1004 (the account row's icon and
    text), each counted by the report lookup (0x14C82DBB0) from the 7658 copy in two steps for
    the stage number the page was opened with: when that stage is the entry's first or missing,
    from `start_value` to `value` plus the stage's first change, then plus its second; for a later
    stage, from `value` plus every earlier stage's changes. Each sum is floored at 0, and equal
    counts show a plain number. The sub rows are types 1005 and 1006, read from 29802's copy
    (0x14C82D720, 1 when the type is missing) and shown as the
    `QuestAbyssWarAccountIndexExcelConfigData` row of that type whose number is the value; type
    1001 from 29802's copy is the erosion readout (0x14C82CD90).
  - The page opens through the client's show-context action (0x153E61F42, 0x150F282F4) with the
    stage number parsed from its string argument, not on any server message, so the client shows
    nothing new when `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE` runs. The four-param
    `ADD_ABYSS_WAR_ACCOUNT_DATA` (`["1002", "1", "150,150", "-300,-200"]`) matches a stage: an
    index and two change ranges.
- [12-02-2026] `feat/proto-v72-batch-r93`, static analysis of the 7.2 client (protocol 3841d5e to
  9d0285b; CMB-171, FEA-173, FEA-373, FEA-374, FEA-381, QST-59, QST-77, CMB-173), the golden
  tests seen failing first.
  - `SpringUseReq` is 21317 (getter 0x1492281B0, `mov ax,5345h`, class LOFIEMLJHKA), `guid` at 10
    under the obfuscated name `SpringUseRsp.guid` carries. Its one sender (0x1507C59C0) sits in the
    module whose 4882 handler (0x1507EB4D0) shows the retcode, and is called from a team page
    (0x148BF98C0) with a team avatar's guid only while that avatar's 1010 fight prop is below its
    2000. CMB-171's handler now decodes on 7.2.
  - `H5ActivityIdsNotify` is 21224 (getter 0x15398DD70, class GPLIHELKJIN): its map at 11 and its
    uint32 at 2 under the obfuscated name the 4759 request and the 20074 reply give
    `client_red_dot_timestamp`, base's shape. No C# method takes it or 20074, so the web event
    pages read both outside the C# code; FEA-381's ids notify now reaches the 7.2 client.
  - Not placed, as before (12-01 entries): `SetH5ActivityRedDotTimestampRsp` (a retcode alone fits
    hundreds of unplaced commands, and nothing in C# builds 4759 to tie one to) and
    `SingleStartBrickBreakerRsp` (`is_dungeon`'s obfuscated name sits only in 5980 and
    `ParentQuest`, so no unplaced command has the reply's shape).
  - `QuestAbyssWarDataNotify`'s list at 4 is `mist_area_list`: entries of a `mist_area_id` at 4
    and the dump's `is_open` at 1. The quest module's handler (0x153481C50) passes the list to the
    Abyss war data's diff (0x14C82D080), and the map's `UpdateMistAnim` (0x14C3D5A50) sets each
    mist overlay (`MonoLevelMap` 0x218, indexed by the id less 1) to alpha 0 when open, then plays
    the clear animation for the entries newly opened. The uint32 at 11 has no reader among the
    Abyss war data's users and stays unmapped.
  - The pari hint notify's uint32 at 11 is `sub_area_id`: the mark builder (0x14B2F9400) hands it
    to the mark manager (0x14D60DCF0), whose mark init (0x14C325280) stores it in
    `GeneralMarkData.subAreaID` (0x40), always set; no reader of it was found. The map layer at 4
    lands in `_mapLayerID`.
  - The Amrita Pool page's refresh (0x14AFF4280) shows Reveal (`btnRadar`) while offering 6 is
    below its max level and 0x14CA45E30 holds: offering 6's detail is `OfferingPariDetailData`
    (571) and its uint32 at 13 (`JDCCOJLEIBP`, instance offset 0x1C) is at least the pari row's
    column at 0x20, read as `openHintGadgetLimit`. Reveal sends 4168 through 0x14B2F8A20. The Si
    Long page (0x14F1357E0) compares the same field with its own thresholds.
  - The Snezhnaya train state (class ECPDMNNLFCO) is `SnezhnayaTrainState`, carried by
    `SceneGadgetInfo` at 27 (outside the content oneof), by `SnezhnayaTrainCallReq` 24039 at 10
    (getter 0x153A8A3F0; its sender 0x14AF7FCF0 fills it from the call point nearest the player)
    and by `SnezhnayaTrainStateNotify` 27003 at 7 with `entity_id` at 11 (getter 0x15392DC30;
    handlers 0x153A445E0 and 0x153A46090). Fields, as the train apply (0x14C807870) reads them:
    the dump's `start_time` (1, a client millisecond time), `route_id` (2), `point_index` (3),
    `route_progress` (4, clamped to 0..1), the dump's `speed` (5) and `is_started` (6),
    `route_line_list` (7, each a `route_id_list` at 1, looked up by the line setter 0x14C8067E0)
    and the dump's `start_index` (11, not read by the apply). The bool at 8 and the uint32s at 9
    and 10 stay unmapped. Base gains commands 2017 and 2018.
- [12-02-2026] `feat/proto-v72-batch-r94`, static analysis of the 7.2 client (ACC-305, FEA-373).
  No protocol change: neither finding adds a message, field or argument.
  - The `ChangePhlogiston` action is config class NKAKAPAIJDG (`value` 0x60, `targetType` 0x68,
    the `Cost`/`Add`/`Set` type 0x6C, an unnamed bool 0x70). Its run (0x149627640) calls the
    action base's run (0x14C57FE60) and under `Cost` only adds a bar effect by target
    (0x14A9E4C10, which takes no amount). The base run sends an entry when the action's type is in
    the static type set GCGIOAJOGJM.MILAHDIEPJP, which the class's `.cctor` (0x149A98990) fills
    with NKAKAPAIJDG among about 80 action types; NKAKAPAIJDG's `PAAJFONCCPP` returns true, so the
    client runs none of the action itself. Its `EFGHMIKBKIH` returns true, so the entry's
    sender (0x14EF670D0) sets forward type 7 (`ONLY_SERVER`) and fills no argument or payload. So
    every run the authority client makes reaches the server as one `ONLY_SERVER` entry naming the
    action's local id, which main's action executor already takes (045 `ChangePhlogiston`).
  - `SetH5ActivityRedDotTimestampReq` (4759, class NLCDPGLCNHK) is not sent at all. Only the
    message registry (0x151A91170) and its own clone (0x15336F700) reference the type, and the
    class has a reader (`MOMMACBEMEK`) but no writer override (`CAIINKNGKDM`), so even a built
    request could not carry `client_red_dot_timestamp` (the base writer is an empty `ret`).
    Client-sent requests carry the writer: 388 of the 393 mapped 7.2 requests with a writer or a
    reader have it; the five without are 4759, `RoguelikeSelectAvatarAndEnterDungeonReq` (9347, a
    12-01 prerequisite), `IrodoriMasterStartGalleryReq` (2142), `SingleStartBrickBreakerReq` and
    `PlayerLogoutReq`, sent with its reason left at 0. The reply keeps no sender to place it by.
- [12-02-2026] `feat/world-gadget-snezhnaya-train` (CMB-173): invoke argument 78. The 7.2 dump's
  argument enum names 78 `ABILITY_ACTION_CALL_PLAYER_SNEZHNAYA_TRAIN`, and its class
  `AbilityActionCallPlayerSnezhnayaTrain` (IHKOJINHLJG) holds only the train state at 4 (instance
  offset 0x18). Base gains the argument and its body (state at 1); `readers.json` ties 78 to the
  class and `overrides.json` maps the state, and the regenerated tree passes `--check`. Golden
  test `v72_call_player_snezhnaya_train_reads_the_train_state_at_4_on_78`, seen failing first.
- [12-02-2026] `feat/game-vehicle-phlogiston` (ACC-305): `VehiclePhlogistonNotify` on 24894,
  read from the version dump (its class carries the cmd id and the name translation names it; the
  sorted tree leaves it out): `entity_id` at 4 and `cur_phlogiston` at 5, the float under the
  obfuscated name the dump's `VehicleInfo` gives its float at 5. `VehicleInfo.cur_phlogiston` is
  shared at 5. Base gains command 2019.
- [12-03-2026] (01:33:00) `docs/client-recovery-r102`, client recovery of 29382, read statically from
  the 7.2 client. 29382 is not `DoRoguelikeDungeonCardGachaRsp`. It is a quest reply, and the
  12-01 entry's reading of it is wrong.
  - Its dispatcher (0x1534AB7E0) belongs to the quest module and takes 29382 and
    `QuestMutualShowNotify` (21232) only.
  - The handler (0x153495D70) toasts a non-zero retcode (15). Otherwise it posts the uint32 list
    (3) and the bool (6) as client event 197.
  - Event 197's one reader (0x148550AC0) is the mutual quest dialog's page. It takes the first
    listed id its page holds. With the bool unset it closes; with the bool set it opens a confirm
    dialog naming that id divided by 100, a sub quest's parent quest.
  - The same page sends 5848, one `repeated uint32` at 14, through the quest module (0x1534B6850).
    So 5848 is likely its request.
  - Both names are recovered by shape and module: Starlight-Protocol's 6.6 and 7.0 dumps name
    `QuestMutualContinueRsp` (a `repeated uint32 continue_quest_id_list`, a bool and an int32
    retcode) and `QuestMutualContinueReq` (one `repeated uint32 continue_quest_id_list`), the
    shapes of 29382 and 5848, whose lists share one 7.2 obfuscated name. AstaPS's opcode table
    names 5848 and 29382 the same, and base's retcodes 409 and 410
    (`CONFIRM_CONTINUE_MUTUAL_*`) fit that request. The v72 mapping of 29382 to
    `DoRoguelikeDungeonCardGachaRsp` and the 7.2 name given to `is_can_refresh` from it both
    fall; 037 "Discover refresh and character order" agrees, as 7.2's Discover 6 shares its
    obfuscated name with this bool.
    The roguelike card draw has no known 7.2 message. Mapped in the entry below.
- [12-03-2026] `docs/client-recovery-r102`: `QuestMutualContinueRsp` on 29382 (the quest list at
  3, the retcode at 15, the bool at 6) and `QuestMutualContinueReq` on 5848 (the quest list at
  14), read from the 7.2 client as the 12-03 entry above says. Base gains commands 2020 and 2021;
  the reply's bool takes the guessed name `is_need_confirm`. `DoRoguelikeDungeonCardGachaRsp` is
  unpaired from the dump's 29382 class and has no 7.2 command, and the name translation drops
  `is_can_refresh` for that bool.
- [12-03-2026] `feat/feature-reunion-gifts-messages`: the Reunion Gifts messages 084 "Reunion
  Gifts" recovered, under guessed names: `TakeReunionGiftsWatcherReq` on 28556 (the task's
  watcher id at 9), `TakeReunionGiftsRewardReq` on 3350 (the breakpoint rows at 7),
  `TakeReunionGiftsRsp` on 6777 (retcode 10, the gifts info at 6), `ReunionGiftsNotify` on 7964
  (the gifts info at 2), `ReunionGiftsInfo` (`FHOEEHMDHGC`: 4, 7, 8, 10, 11) and
  `ReunionBriefInfo.gifts_info` at 955, with the sign-in claim of every day,
  `TakeAllReunionSignInRewardReq` on 6352 (the days at 5) and `TakeAllReunionSignInRewardRsp` on
  7064 (the sign-in info at 11, retcode 5; paired by shape only). The rest stay unmapped and
  unverified: the gifts info's 2, 6 and 12, 6777's lists 5 and 12 and 7064's lists 9 and 15.
  Base gains commands 2022 to 2027 and `ACTION_REASON_TYPE_REUNION_WP_REWARD` (1193, the dump's
  value).
- [12-03-2026] (02:31:10) `feat/player-quest-lacking-resource`, from static analysis of the 7.2
  client: `GetQuestLackingResourceReq` on 22110 and the nested lacking lists of
  `GetQuestLackingResourceRsp` (1667) and `Quest`, both at 13.
  - 22110 (`HDIOLGAJPBK`, the 11-26 entry's untraced `uint32` at 9): the class's cmd id getter
    returns 22110, and its writer (0x1539A6EC0) writes its only field with tag 72. The sender
    (0x1534714D0) is called by a quest tracker state (0x14D6377D0) with its quest's id, at most
    every 3 s, when the quest module holds no such quest. Field 9 carries the obfuscated name of
    the reply's `quest_id`, and AstaPS's opcode table names 22110 the same. No longer log-only.
  - The 1667 handler (0x1534B3640) toasts a non-zero `retcode` (4), else raises client event
    1343. The tracker's listener (0x14D637A30) takes the reply whose `quest_id` (7) is its quest
    and hands the message at 13 to the lacking hint builder (0x150A9EAD0).
  - The nested message (`EPGBDDJGAOO`, Starlight-Protocol's 6.6 and 7.0 `LackingResourceInfo`):
    its parser (0x14B068EA0) reads lists at 1, 3, 5, 7, 8 and 9, maps at 2, 4, 6 and 11 and a
    `uint32` at 10. The hint builder looks list 1 up in map 2, 3 in 4 and 5 in 6.
  - Base gains `LackingResourceInfo` with 3.4's four lists at 1 to 4,
    `GetQuestLackingResourceRsp.lacking_resource_info` (7) and `Quest.lacking_resource_info`
    (16), with three `names.toml` entries, the client overrides and the name translation. The
    rest of the 7.2 message stays unmapped; no meaning recovered.
  - Goldens: `v72_get_quest_lacking_resource_req_is_22110_with_the_quest_at_9`,
    `v72_get_quest_lacking_resource_rsp_nests_the_npc_and_place_lists_at_13`,
    `v72_quest_carries_the_lacking_lists_at_13`. `v72/proto` regenerated; only these hunks
    changed. 058 has the server side.
- [12-03-2026] (08:40:00) `docs/instable-spray-and-coin-collect-ids`: the instable spray and coin
  collect play messages have no 7.2 command, by static analysis of the 7.2 client. A message has
  one only when its class overrides the cmd id getter (the base getter returns 0, and the send
  path drops command 0) and the client's message type table (0x151A91170) lists it.
  - Instable spray: `InstableSprayEnterDungeonReq`, `InstableSpraySwitchTeamReq`,
    `InstableSprayRestartDungeonReq`, `InstableSprayRestartDungeonRoundReq` (the three classes
    holding only the avatar list under the enter request's obfuscated name) and
    `InstableSprayLevelFinishNotify` (the class holding the score list, stage, difficulty, level
    and round under the settle info's obfuscated names, and two bools) override no getter and are
    not in the table. The activity page's four senders (0x15311C210, 0x15311C380, 0x15311C4B0,
    0x15311C5D0) build the requests, which the send path drops. The notify has a handler in the
    activity module (0x14ED5CA80) that its dispatcher (0x14ED85190) never calls. The four
    replies (a level id and a retcode) cannot be told apart from the other classes of that shape,
    but none can follow a request the client never sends. `InstableSprayGalleryInfoNotify` (23863)
    is the only instable spray command; it is in the table as a control.
  - Coin collect: `CoinCollectPrepareReq` (empty, sent by the gallery module at 0x151F5AC60),
    `CoinCollectChooseSkillReq` and its reply, `CoinCollectPrepareStageNotify` and
    `CoinCollectInterruptPlayReq` (the gallery id alone, sent at 0x151F4E870) with its reply (the
    gallery id and a retcode, handled by the gallery module) override no getter and are not in
    the table. So 7.2 has no coin collect prepare, skill choice, stage preparation or interrupt
    on the network.
  - No change to `v72/`. 062 Progress, 033 Progress and 079 ("Instable spray buff gacha",
    "Gallery transfer points and timeout") record what follows from it.
- [12-03-2026] (09:48:24) `docs/protocol-client-field-recovery-12-03`, static reading of the 7.2
  client:
  - `GCGPlayerField` 623 is the refresh count: the duel load (0x14F5BFFD0) copies it into the
    side's property at 92 through its setter (0x14D2370B0); the refresh count step (0x14C4EDBB0,
    0x14C4EDC60) and the discover refresh step (0x14864F490) write the same property, while 1164
    and 62 go to the properties at 64 and 72. Multi already sends it there; the golden test
    `v72_gcg_player_field_takes_the_refresh_count_at_623` stands. PRO-319's client recovery line
    is gone.
  - `GCGSettleNotify`'s Automatic Artistry detail (1843): the notify's setter (0x1510217B0)
    stores it and the getter (0x151021F60) has no native caller, so its two uint32s are read by
    the client's scripts only; their meaning cannot be obtained statically (GCG-65).
- [12-03-2026] (04:50:00) `feat/protocol-client-recovery-batch-12-03`: seven client recovery
  items, by static analysis of the 7.2 client with the 12-03 method (a cmd id getter override and
  a place in the message type table at 0x151A91170).
  - Gallery score notifies: `GalleryBalloonScoreNotify`, `GalleryFallScoreNotify` and
    `GalleryBrokenFloorFallNotify` have no 7.2 class. No class holds the gallery id's obfuscated
    name beside a map, and the gallery base class's handlers (0x1530FC880 to 0x153101A70) take
    none. The only command classes holding a gallery id and one uint32, 21511 and 3525, carry the
    end time's obfuscated name (handlers 0x1530FD0C0, 0x153101A70). The score stays in the
    galleries' info oneofs.
  - Winter camp: no client code reads `WinterCampActivityDetailInfo`. Its type is used only by
    `ActivityInfo`'s codec (0x14C15E3E0 to 0x14C1909D0) and its own class (0x150DC68E0 to
    0x150DC7700). The snowman tree type sits only in the home edit pair (2609, 20274) and one
    home message (22966). The triathlon settle's shape (a gallery id, two bools, five uint32s) is
    a class with no getter outside the table. The one-id requests still unmapped (23771, 8851,
    87) are sent by other pages, and the gallery-id-only ones by the gallery module (24472 from
    0x151F5EB00). So 7.2 sends no snowman, gift, wish, reward or triathlon restart request.
  - Irodori: the detail's type is read only by its own class (0x14AF68400) and `ActivityInfo`'s
    codec. No Irodori class holds the edit request's tree type, the scan reply's shape (a
    retcode, a bool and the theme data) is a class with no getter outside the table, and no class
    has the fill reply's shape. `IrodoriEditFlowerCombinationRsp` (27629) is referenced only by
    its clone and the table. So 7.2 sends no edit, scan or fill request.
  - Expedition: the activity module (0x14ED602A0) and its page (0x152FB7CB0, 0x152FB89F0,
    0x152FB9A60) read the detail, and the page builds the recall and take reward requests
    (0x14885C590, 0x14885A810, a path id alone) for the send path (0x15121ADF0), which drops
    them: their classes, the start pair, the recall and take reward replies and
    `GetExpeditionAssistInfoListRsp` (used only by its own codec at 0x154404F20) override no
    getter and are not in the table. The empty assist list request cannot be placed by shape,
    and has no reply to answer it.
  - UGC dungeon editor: twelve messages have 7.2 ids, each in the table and sent or handled by
    the UGC module, mapped as client overrides with goldens: `EnterUgcDungeonReq` 1796 (sender
    0x153D35C10; `dungeon_id` has no 7.2 field), `EnterUgcDungeonRsp` 22475 (handler
    0x153D2DA00), `AddNewUgcDungeonReq` 21221 (0x14A1D0100), `SaveUgcDungeonDataReq` 23285
    (0x14A1D3AC0), `ChangeUgcDungeonEditRoomReq` 409 (0x153D31BD0) and its reply 7292 (handler
    0x153D2D650), `UgcDungeonImportReq` 28068 (0x14A1CB690; both enums keep the base values),
    `PublishUgcDungeonReq` 9873 (0x153D339E0), `ChangePublishedUgcDungeonSettingReq` 4571
    (0x153D31A60; its bool shares 9873's import flag name), `SaveUgcDungeonDeploymentReq` 439
    (0x153D33DB0, 0x153D35DB0), `UgcGetShopGadgetInfoReq` 8801 (0x153D36C90) and
    `UgcPlayerAssembleBuffRsp` 26216 (handler 0x153D2DF00). The setting, room list and room data
    fields (nested types v72 lacks) and `SaveUgcDungeonDataReq`'s two bools stay unmapped. The
    other editor messages share shapes the static read cannot tell apart (the guid and retcode
    replies 669, 9739 and 252 are all handled by the UGC module); a runtime read would place them.
  - `InvestigationMonsterInfo.next_boss_chest_refresh_time`: the Enemies page fill (0x14B931880)
    copies 11 into its record (offset 0x1C), and no reader of the record reads it back (the
    detail fill 0x14B94E630, 0x14B94B0E0, the sorter 0x14B95ECE0, 0x14A20EA70, 0x153568430,
    0x151388FD0, 0x151F057E0); 8 is not copied. The 7.2 client shows no boss chest refresh time,
    so the field stays unmapped.
  - `ItemLimitType`: the 7.2 client's enum keeps every 3.4 code, and adds `ITEM_LIMIT_SILONG`
    4400, `ITEM_LIMIT_OFFERING_PARI_LEVEL` 3602, `ITEM_LIMIT_FIRMAMENTMNEMO_OFFERING_REWARD` 6506
    and `ITEM_LIMIT_ALTAR_OFFERING_REWARD` 7012 (069 has the offerings).
- [12-03-2026] (17:10:00) `fix/world-combat-client-recovery`, static read of the 7.2 client:
  - `EvtBeingHealedNotify` (1642): the string at 2 is the heal tag (a heal tag check reads it),
    the bool at 13, when set, skips the healed entity's own event and keeps the caster's; the
    float order at 9 and 12 is not visible statically (043).
  - `MonsterAlertChangeNotify` (1568): the 7.2 client builds none; only its own methods and the
    command registry refer to its type (049).
- [12-03-2026] (12:20:00) `fix/proto-v72-cmd-id-recovery`, static reading of the 7.2 client for
  the waiting command id and card game items (a message's senders are the code that loads its
  type, outside its own codec and the message type table at 0x151A91170):
  - `FocusAvatarReq` (618, ACC-296): one sender, the character page's context component
    (0x152F2A3C0), bound in its `BindViewCallbacks` (0x152F29230) to the `Toggle` of the
    character page's `btnCareAvatar` container. Flipping the toggle sends the shown character's
    guid and the new flag, and nothing when the flag already matches the avatar's `is_focus`.
  - `AvatarChangeAnimHashReq` (26420, ACC-297): no screen sends it. Its one builder (0x14BDB6C30)
    is called by an animator state event (0x14A9B2FA0), which sends the field avatar's current
    state hash, or 0 when the event's flag is clear, and by a humanoid move component's tick
    (0x150FF5940), which sends each new state hash while its mode runs. Which avatars' animators
    carry them is asset data, not code.
  - `PSPlayerApplyEnterMpReq` and `PlayerSetOnlyMPWithPSPlayerReq` (PRO-81): reconfirmed, nothing
    outside their codecs and the table loads 25607 or 26588, so the 7.2 client sends neither and
    there is no 7.2 id to recover. The pair stays on base commands 1991 to 1993.
  - `PlayerGetForceQuitBanInfoReq` (FEA-331): still not placed. The match module's only unmapped
    empty requests are 375 and 26756, both ruled out (11-28). The hide and seek waiting page's
    context (0x14C996800 and its siblings) sends only the pick and ready requests and calls two
    match module getters. The multistage module sends five other unmapped empty requests (8729,
    22786, 25679, 27269, 28766), but from the music party, snow race hide and fishing pages, none
    from a hide and seek page. Whatever the leave flow sends needs a runtime read.
  - `HideAndSeekSelectAvatarRsp` and `HideAndSeekSetReadyRsp` (WLD-347): nothing new; no client
    read tells the eight candidates apart (11-29), so the blocker is 079 "Hide and seek reply
    command ids".
  - Leave Domain (DUN-85): the dungeon module's quit (0x153A39630, the pause menu's) sends
    `PlayerQuitDungeonReq` (6698) only while a level check (0x148287380) is false. While it is
    true, the quit either opens a confirm dialog or sends the unmapped empty request 7067, which
    a callback of the module (0x147634960, likely the dialog's) and the two revive dialogs
    (0x14B9D9A70, 0x152FF4710) send too. No base message is known for 7067. Whether a char master row takes this path needs a
    runtime read.
  - Not reached in the time box: the stop reminder notify (PRO-45) and the readers of
    `GCGMsgSkillResult`'s and `GCGMsgNoDamageSkillResult`'s seq and source fields (PRO-143).
- [12-03-2026] (17:55:00) `feat/player-quest-check-and-rename`, static read of the 7.2 client
  (protocol 7b19d20 and 7158e26; the bump also carries 3014827, 4f0cec2 and 3308877, other
  branches' home seek and anecdote commits already on the protocol's main):
  - Corrected: 1054 is not `BartenderCompleteOrderReq` (12-01 batch A). Of its sender's three
    callers, 0x153E7A470 is `ActorUtils.ActiveQuestCheck`, and the key it sends at 11 is a
    `QuestCheckExcelConfigData` id, at 4 that row's parent quest. 1054 is the quest check request,
    `QuestCheckReq` (base 2100: `parent_quest_id` 4, `check_id` 11). 22650, which the dump names
    `BartenderCompleteOrderRsp`, is its reply `QuestCheckRsp` (base 2101): the handler
    (0x1534AA2E0) takes the callbacks back by the check id at 2, sums the points of the bonus
    rows listed at 10, takes the die as the total at 3 minus that sum, files a record and runs
    the callbacks with the success flag at 13; 8 is the parent quest and 9 the retcode. The
    Bartender pair is unpaired and keeps its base commands.
  - `QuestCheckDataNotify` (base 2102) is 20814 (getter 0x150F3ABF0): its handler (0x1534AD030)
    replaces the records of the parent at 1 with the list at 6. A record (`QuestCheckRecord`) holds
    `check_id` 2, `is_success` 4, `dice_point` 5 and `total_point` 8, and `ParentQuest` carries the
    list at 7 (base 15).
  - `QuestRenameMiscReq` (base 2097) is 9338 (getter 0x15221E1F0): its sender (0x150808DF0) takes
    a rename id, a name and a check flag, and sends a `MiscRenameInfo` (`name` 1, `rename_id` 7)
    at 3 and the flag at 11. Its reply `QuestRenameMiscRsp` (base 2098) is 27653 (getter
    0x14EDFF560): `rename_id` 7, `cooldown_info` 9, `retcode` 10, `name` 12, `is_check` 15; the
    handler (0x150808760) toasts the retcode only when the flag is unset. `MiscRenameDataNotify`
    (base 2099) is 24709 (getter 0x153ACE720, handler 0x1508063E0), its `MiscRenameData` at 9
    with the name list at 3. AstaPS names the three ids; the shapes are Starlight-Protocol 7.0's.
  - Goldens: `v72_quest_check_req_is_1054_with_the_parent_quest_at_4_and_the_check_at_11`,
    `v72_quest_check_rsp_is_22650_with_the_check_at_2_and_the_bonuses_at_10`,
    `v72_quest_check_data_notify_is_20814_with_the_records_at_6`,
    `v72_parent_quest_carries_the_check_records_at_7`,
    `v72_quest_rename_misc_req_is_9338_with_the_name_at_3_and_the_check_flag_at_11`,
    `v72_quest_rename_misc_rsp_is_27653_with_the_retcode_at_10` and
    `v72_misc_rename_data_notify_is_24709_with_the_names_at_9_then_3`; the Bartender golden is
    gone. The server side is 059 Progress 12-03 `feat/player-quest-check-and-rename`.
- [12-03-2026] (17:20:47) `fix/player-quest-talk-cond-recovery`, static reading of the 7.2 client,
  not yet in the protocol (059 12-03):
  - `QuestRenameMiscReq` 9338 (`misc_rename_info` 3, `is_check` 11), `QuestRenameMiscRsp` 27653
    (`retcode` 10, `cooldown_info` 9, `name` 12, `rename_id` 7, `is_check` 15), `MiscRenameInfo`
    (`name` 1, `rename_id` 7), and 20203 carrying one `MiscRenameInfo` at 9; they match
    Starlight's 7.0 messages field for field.
  - The quest check: request 1054 (`parent_quest_id` 4, the check id 11), reply 22650 (`retcode` 9,
    `parent_quest_id` 8, the check id 2, a value 3, a result bool 13, a repeated uint32 10),
    notify 20814 (`parent_quest_id` 1, the records 6), a record (the check id 2, a value 8, the
    result 4, a uint32 5), and `ParentQuest` field 7 holding the parent's records.
- [12-03-2026] `feat/player-quest-anecdotes` (PRO-324), static read of the 7.2 client: base gains
  the anecdote messages under the Base gaps rule (060 handles them), with commands 2092 to 2096:
  `AnecdoteGetDataReq` (29625, empty), `AnecdoteGetDataRsp` (20976: retcode 10, infos 7, area 2,
  reward 8, wish 14), `AnecdoteInfoUpdateNotify` (7200, infos 2), `AnecdoteFinishNotify` (28396,
  entries 13) and `AnecdoteDelNotify` (3545, ids 14, reason 3), with `AnecdoteInfo` (id 13, state
  9, finish count 6), `AnecdoteAreaInfo` (list 9), `AnecdoteFinishInfo` (id 11, bool 13) and
  `AnecdoteDeleteReason`, all named by Starlight-Protocol's 7.0 dump and AstaPS's opcode table.
  The ids are the classes' cmd id getters; the numbers their parsers' tags. `AnecdoteWishInfo`'s
  two uint32s (6, 14) are split NPC and time by Starlight-Protocol's 7.0 order, a guess
  (`names.toml`); `AnecdoteRewardInfo` maps only its list at 1, its four uint32s and two bools
  stay unmapped. The anecdote request, finish and wish ids AstaPS lists (3169, 562 and the rest)
  are left out: no plan handles them.
- [12-04-2026] (02:47:15) `fix/game-sorush-and-airflow` (B-11, D-20, B-36), static read of the 7.2
  client, no proto change:
  - `WatcherEventTypeNotify` (27620) is confirmed by its cmd id getter (0x1503A0E10): two uint32s
    and the repeated params, as mapped.
  - The airflow watcher path: the avatar's airflow component sets its in-airflow state through
    0x149D49670. On a change, or the same state again after 2 s, entering needs the player's
    stamina props 10011 plus 10012 above 0, raises client event 477 and, when the watcher module's
    trigger-type count holds 5, steps type 5 with param 1 through the module's trigger
    (0x14E92DEC0), which sends 27620. The component's update (0x149D47F40) calls it with true and
    false; the leave path (0x149D4B010) with false.
  - The count is filled by the 329 and 682 handlers (0x14E92FFA0 for 329): each new watcher id is
    looked up in the client's own watcher tables (0x14E92BF80) and its trigger type counted
    (0x14E92C940, 0x14E92D240). Global row 1026 is `TRIGGER_ENTER_AIRFLOW`, code 5, so the 329 or
    682 that lists it arms the step. The server has nothing more to send; a ride that sends no
    27620 means the enter call did not run or the stamina read was 0 (runtime read under QST-151).
  - `QuickUseWidgetReq.sorush_info` (`WidgetSorushInfo`) carries three bools at instance offsets
    0x28 to 0x2A beside `pos`, `rot` and `slot`, and the request a seventh oneof member at 3166;
    the maintainer-supplied 7.2 version dump has neither, so their field numbers stay unknown (072
    12-04). The request
    still decodes: unknown fields are skipped.
  - `VehicleInteractReq` (23392) is confirmed by its sender (0x14B328CE0): entity 2, interact type
    5, seat 13 and `is_need_destroy` 11, which the Sorush manager sets when the player dismisses
    the Sorush on getting off.
- [12-04-2026] (02:50:00) `fix/proto-client-recovery-12-04`, static read of the 7.2 client for
  nine client recovery items (protocol 3617051 and c328394). A screen's context component holds
  its page in a typed field; a page no context references is never driven, which is how most
  retired activity pages stand in 7.2:
  - `ExpeditionActivityDetailInfo` (PRO-182): the expedition page's context (0x152FB89F0) runs
    while the detail's `is_content_closed` (4, at 0x2C) is unset, reads the activity module's
    cached detail at 0x30 and shows the daily cap (constant 225, parameter 7, default 4) minus
    it as the expeditions left. So 2 is `expedition_count`, and 6 (0x28) is `cur_challenge_id`
    by elimination; no reader of 6 was found. 5 (0x34) is `content_close_time`, read at
    0x152FB8B09. Golden
    `v72_expedition_detail_takes_the_count_at_2_and_the_challenge_id_at_6` replaces the guess.
  - `CoinCollectLevelData.last_choose_skill_no` (FEA-285) is 3 (0x30): the coin collect entry
    page's context (0x152867B10) opens the skill select dialog through its constructor
    (0x14782C010) with the level id and the level data's 0x30, and the dialog (0x14782BC10)
    preselects the entry whose skill number equals it. Golden
    `v72_coin_collect_level_data_takes_the_last_chosen_skill_at_3`. The server already sent it.
  - Fungus training (FEA-267, PRO-176): no v1 fungus page (training entry, backup, detail,
    rename, education, puzzle, keep, plot) has a context; only the V2 and V3 pages do. No class
    with a command has the training requests' shapes (the two dungeon id only commands, 27671
    and 22339, are other plays). The one and two list commands 9368 and 3750, which share the
    training request's list token, are sent by another 7.x feature's module (0x15367B970,
    0x15367D070). `FungusCultivateReq` is confirmed absent: the puzzle page that sent it has no
    context.
  - Vintage (FEA-263, FEA-340, FEA-341, PRO-175): no vintage page has a context; the market's
    main page is referenced only by its own nested type. The stage only commands 6388, 29054 and
    33 are built by the activity module for the gambling chess pages (stage page, sub page,
    detail and end dialogs; callers 0x14BD1D910, 0x14D043D70, 0x152B3D990, 0x14F30EAB0,
    0x14BD1B710), and the command-less stage only classes by the Fontaine gather, gacha and
    potion challenge pages. So 7.2 has no camp stage finish or group bundle notify, no hunting
    start and no market store request; nothing handles the group bundle notify.
  - Summer time float signals (FEA-268): every summer time v1 page is dead, and the only class
    shaped like the signal notify (a vector, a bool and a uint32) is 20608, an entity AI message
    built at 0x14A165950.
  - Gacha activity (FEA-346): the main page's context (0x14B4ECA10) calls an activity module
    sender (0x14ED1E950) that builds the stage only command-less class with the current stage
    plus one, which the send path drops as command 0; the forging page calls 0x14ED8DDD0, which
    builds an empty command-less class (the create robot), and the exchange dialog calls
    0x14ED1B0B0 (the take reward map, known). No gacha page context, down four levels, builds an
    element or reset shaped request. The main page also sends `ActivityTakeWatcherRewardReq`.
  - Roguelike (FEA-283): no roguelike page (card selection, detail, info) has a context, so
    `SelectRoguelikeDungeonCardReq` and its reply are absent and nothing shows coins A and B (132,
    133). 1365, mapped as `RogueSwitchAvatarReq` (onstage list 6), is built by the UGC module
    (0x153D34E00, a uint64 and a uint64 list), which handles no repeated uint64 and retcode reply,
    so 7.2 has no `RogueSwitchAvatarRsp`. Whether 1365 is a roguelike message at all is for 062's
    open question.
- [12-04-2026] (05:00:00) `fix/proto-client-recovery-12-04b`, static read of the 7.2 client for
  ten client recovery items and 1365 (protocol 18ff95a and fd3c668):
  - 1365 is `UgcSetUpAvatarTeamReq` (FEA-222, FEA-283, PRO-178): the UGC dungeon module's sender
    (0x153D34E00) is called from its team pages (0x148C0D8E0, 0x149BB3270), which swap two guids
    of their team list (+648) and send it at 6 with the current avatar entity's guid at 5,
    Starlight-Protocol's `UgcSetUpAvatarTeamReq` shape. The 7.2 client has no
    `RogueSwitchAvatarReq`; 062's open question is moot. No retcode-only reply of the module
    could be tied to it, so `UgcSetUpAvatarTeamRsp` stays unmapped. Golden
    `v72_ugc_set_up_avatar_team_req_is_1365_with_the_team_at_6_and_the_current_avatar_at_5`
    replaces the rogue switch one.
  - Music game UGC (FEA-223), all from the music arranger pages:
    - `GetUgcBriefInfoReq` is 26369 (`ugc_guid` 4, `ugc_type` 12): the page's search
      (0x152657F70) sends it through the UGC module sender (0x14ED149D0); the 24012 handler
      (0x14ED40590) raises the save not found event on a retcode and the found one on brief case
      4. `GetUgcBriefInfoRsp.ugc_guid` is 13, the guid name 26369, 7662 and 8483 share.
    - `CheckUgcUpdateReq` is 23153 (`ugc_type` 6): the play search (0x152657E70) and the per save
      refresh (0x14C461770) send it (0x14ED0CD50) after storing the pending save; the 8003
      handler (0x1526531E0) plays it unless its guid is in the update list, else asks first.
    - `DelUgcReq` is 7662 (`ugc_guid` 5, `ugc_type` 14): the delete confirm (0x15000F810) sends
      it through 0x1536825C0 and 0x149836710.
    - 8483, the dump's `PublishUgcRsp`, is `DelUgcRsp` (`ugc_guid` 11, `retcode` 4, `ugc_type`
      13): its handler (0x14983A0C0) toasts a non-zero retcode, else removes the archive with that
      guid (0x149835070) and refreshes the archive page.
    - Not in 7.2: `PublishUgcReq` (no sender publishes; 21831 is the import and edit request,
      2894 the store toggle, 8664 the like toggle, 1814 `StoreUgcRsp`, 8520 the music option
      reply), `CheckUgcStateReq` (an empty request; the UGC state event is raised only by the
      `UgcNotify` handler, 0x149834B80) and `RemoveCustomDungeonReq` (the only command holding
      just the dungeon guid's name, 29612, is sent by a Beyond room module at 0x150338150).
  - Effigy V2 entry (FEA-246): the request class (three uint32s at 1, 2 and 3) overrides no cmd id
    getter and is not in the message type table; its one sender (0x14ED0F810) hands it to the send
    path (0x15121ADF0), which drops cmd 0. Its reply (handler 0x14ED448A0), the dungeon info
    notify (0x14ED2CB20) and the choose skill pair have no cmd id either. Not obtainable.
  - `TrialAvatarActivityRewardDetailInfo.passed_dungeon` (PRO-308): the bools at 0x28 (13), 0x29
    (4) and 0x31 (10) have no native reader; only the claimable helper (0x14F2FDBB0) reads 0x30 and
    0x32. Nothing in the trial page contexts (0x148947200 to 0x14894B400, 0x15191F690 to
    0x151923000), the reward cell (0x14EEDCD00) or their closures reads them. Not obtainable.
  - Si Long (FEA-173): the page's refresh (0x14F1357E0) has no Reveal threshold of its own. It
    hides its enlighten button once `OfferingPariDetailData` 13 (detail 0x1C) reaches the page's
    level cap (+612, set at 0x14F136890 from 0x151E45370, the highest level of offering 8's level
    rows) times the next level row's first cost; with no pari detail the button shows. In the
    7.2.0 pack that is 10 times 5 of item 107026, 50, above the pari row's 40, so the kept count
    never hides it. No server change.
  - `GetCityReputationMapInfoRsp` bools 2, 3 and 10 (PRO-97): their getters (0x14AF96E50,
    0x14AF96E70, 0x14AF96E90) and the any-of-three check (0x14AF96EB0) are referenced only from
    the method table at 0x142CB0D60, so only the client's scripts read them. A runtime read.
  - Automatic Artistry `element_mastery_change` (GCG-65): the 1884 processor (merge 0x14C6C0D60,
    apply 0x14C6C0BB0) never waits (0x14C6C0B70 returns true): it sets the side's Elemental
    Mastery (side +0x48, setter 0x14D2374F0) and refreshes the side whenever it arrives. At duel
    load (0x14F5BFFD0, near 0x14F5C05C8) the same +0x48 is copied from `GCGPlayerField` at 0x78,
    the uint32 at 62, which base lacks. The server's sends (battle start, each automatic turn)
    fit; field 62 would let the duel open with it.
  - Op 3 (GCG-30): its builder (0x14B6490D0) copies the side's character zone guid list, swaps
    the chosen card's guid with the guid at the target index and sends the list, so it holds card
    guids in their new order. The UI helper (0x150180FA0, called from 0x150915C30) moves one slot
    left or right, gated only by the current phase's `allow_controller_map` holding the player
    (0x1491923C0), with no phase type check. The server's preparation-only, guid list build
    fits. The refresh count comes only from the player field's 623; the overall table's uint
    columns (72 to 116) have no client reader, so which is the count is not obtainable.
  - Skill result seq and source fields (PRO-143): the skill result action's merge (0x14AB1B0B0)
    copies `GCGMsgSkillResult`'s uint32 at 7 and `GCGMsgNoDamageSkillResult`'s at 5 (one name) to
    its +0x24, read only by a script getter (0x14AB1AA60). Neither result's 2 nor the skill
    result's 12 and the no damage result's 7 (one name each) is read by it or by the two
    processors (0x15443CF40, 0x1499E49D0). Which is `src_card_guid`, `result_seq` or
    `from_result_seq` is not obtainable statically.
  - Stop reminder (PRO-45): not re-traced; the 11-20 and 11-29 passes stand: no 7.2 handler
    stops a reminder. Not obtainable.
  - Abyss war battle report (QST-77): its dialog context's constructor (0x14A9FA7F0, a bool and a
    stage number) is called only from the generic UI trigger interaction (talk interaction type
    15, `UI_TRIGGER`, through 0x150EF6610 and 0x150F20BF0, which parses the stage from the
    action's parameter) and from the scripts' show context call (0x153E606B0). The page then sends
    7295 itself (0x14A9F86D0). So the talk's own client perform opens it; no server message does.
- [12-04-2026] (04:10:00) `fix/proto-client-recovery-12-04c`, static read of the 7.2 client for
  the waiting runtime reads (GCG-103, PRO-319, DUN-85, ACC-297, PLT-92, PRO-13, CMB-168, QST-21,
  QST-25, WLD-179).
  - Card game stage starts (GCG-103, PRO-319): `GCGStartChallengeReq` (28796) is built only by
    0x1512CCBA0, from closures of the check reward reply's handler (0x1512C33D0); the check reward
    request's sender (0x1505D6480) is never passed level type 12 or 13. The Endless Swarm main
    page's start (0x151B1C700) sends 23044 through the activity module (0x14ED2C1D0) and the
    puzzle main page's (0x1488BE9E0) sends 20762 (0x151D971D0), each with one `uint32`, the
    picked stage's level row id, at 2 and at 6. Base adds `GCGPVEInfiniteStartGameReq` (2103) and
    `GCGPVEPuzzleStartGameReq` (2104), names guessed; v72 maps them with goldens
    `v72_gcg_pve_infinite_start_game_req_is_23044_with_the_stage_at_2` and
    `v72_gcg_pve_puzzle_start_game_req_is_20762_with_the_stage_at_6`. Replies are not
    identifiable: the retcode and level id shaped candidates (2459, 27932, 1176, 5385, 25765,
    4622) have toast-only handlers. The Endless Swarm page's reader (0x14CDAEFE0) confirms
    `level_best_score_map` as stage row id to best score.
  - `GCGPVEStartGameRsp`: blocked. Nothing waits on 330's reply and every candidate only toasts,
    so the client cannot tell its id. `is_gcg_pve_mode_open` (offset 0x20 in all three details):
    the `GCG_PVE` hard page reads it through 0x1517A1450 (returns true when it is unset) into the
    page's "activity ended" setter (0x1519D4CC0), whose native body ignores the argument; the
    Endless Swarm detail getter's four callers never read it. Sent true, which is safe.
  - Leave Domain (DUN-85): the dungeon quit (0x153A39630) takes the confirm dialog and empty
    7067 path only when 0x148287380 is true: dungeon state 5, or state 1 on a `DUNGEON_BEYOND`
    (105) row. A char master row (93) sends `PlayerQuitDungeonReq` straight away, so the seen
    menu close means the pause menu never reached the quit; the waiting line names the trace.
  - `AvatarChangeAnimHashReq` (ACC-297): the builder (0x14BDB6C30) is called by an animator
    state event (0x14A9B2FA0, gated by a flag at 0x20) and by the humanoid move component's tick
    (0x150FF4490, call at 0x150FF59BA); which avatar triggers it is asset data, a runtime read.
  - `GetPlayerTokenRsp` (PLT-92, PRO-13): the reply's bools are 646 (0xC4), 11 (0xC5), 1352
    (0xDC), 74 (0xDD) and 1 (0xDE); both handlers (0x1507E8DE0, 0x151236B00) pass the reply to
    virtualized code, and no native code reads any of them. Blocked; the guessed names stay.
  - `AttachAbilityStateResistance` (CMB-168): the action registry's static constructor
    (0x149A98990) adds the action's class at 0x149A989F3, but to the type set it stores at static
    0x11B20, not to the one the action base's run sends by (0x11AF0, where `ChangePhlogiston` goes
    at 0x149A997E1). Corrected 12-04 (14:30) below: alone, the client never sends it.
  - Chapters and finished quests (QST-25, QST-21): see 058 12-04. The chapter notify's helper
    (0x150A91400) runs a type 15 UI trigger per state; no page lists finished quests statically.
  - DreamIsland (WLD-179): the 7.2 `ClientSceneTagConfigData` gives tags 1036 to 1043 client-side
    expressions over the `DI_` tags (1038 `DreamIsland_0_0_BaseTerrain` is
    `!DI_PP01 && !DI_PP02 && !DI_PP03`); 1035 has none. The default-valid `DI_` tags are 1012, 1014,
    1017 and 1020, so the server need not set 1035 to 1043. Whether the 7.2 install ships the
    `PP02` block stays a runtime read.
- [12-04-2026] (14:30:00) `docs/client-dream-scene-and-resistance`, static analysis of the 7.2
  client (CMB-168, B-48). No protocol change.
  - `AttachAbilityStateResistance` is config class IKEGEMPNAOO (TypeInfo 0x1458CF360): its reader
    (0x150916CD0) fills a list of eight-byte flags at 0x60 and two four-byte fields at 0x68 and
    0x6C, the shape of `resistanceBuffDebuffs`, `durationRatio` and `resistanceListID`; its `PAAJFONCCPP` returns false, so the client runs it, and its local
    run (0x150916980) hands it to the ability component (0x14A61D9B0). It does not override the
    action base's run (0x14C57FE60).
  - That run sends an invoke entry (0x14EF670D0) only past one gate: either the type is in the
    static set at 0x11AF0 (filled at 0x149A99357 to 0x149A99918, `ChangePhlogiston` included), or
    0x14D2D30D0 returns true. IKEGEMPNAOO's only registry entry is the set at 0x11B20 (filled at
    0x149A989CA to 0x149A98E22), whose reader is not traced. 0x14D2D30D0 reads a flag the entity
    manager sets when it creates another player's avatar (0x1507CC021) and clears when none is
    left (0x1507DC210), or a second scene flag (+249 of the object at static 0x45760).
  - So alone the 7.2 client never sends the action, whatever the modifier change's
    `is_mute_remote`; with a co-op partner in the scene every run its authority passes
    (0x1534CA820) goes out. The 12-04 note above that each run goes out is corrected.
- [12-06-2026] (02:55:00) `docs/client-recovery-12-06-3`, static read of the 7.2 client and a
  passive runtime read of a client a tester was driving (no input, no writes). No protocol change.
  - Airflow enter step (QST-151, B-11), 0x149D49670 (`this`, bool `in`): when `in` equals the
    stored state (+0x1EC) it returns unless 2 s passed since its last pass (+0x1F4), so a field the
    avatar stands in re-runs the step every 2 s, which is why the 12-04 read saw it called every
    frame. Past that gate, `in` needs persistent plus temporary stamina (props 10011 and 10012,
    0x14E9B9B40) above 0, raises client event 477, then sends `WatcherEventTypeNotify` type 5
    param 1 (0x14E92DEC0) only if the watcher manager's trigger type table (+0x38 of the global at
    +0xA9C0) holds type 5. The 12-04 read had full stamina and about ten passes in 20 s without a
    send, so the client's table most likely held no type 5 then; the runtime read left is that
    table's keys while 1026 is listed.
  - `AvatarChangeAnimHashReq` builder (ACC-297), 0xBDB6C30 (`this`, avatar, guid, hash), has three
    callers: the animator event `KKECNLPPEJG` (0xA9B2FA0, an `AnimatorEvent` subclass on a
    character's animator state; sends that state's hash when its bool +0x20 is set, else 0, for
    the local avatar only), and two in component `PGLKCOGNGID`: its move step `HJMOJDINIDM`
    (0x10FF4490) sends when the layer 0 state hash of its animator (+0x138) differs from the one
    sent last (+0x234), and its event handler `KPOAPIKKNAD` (0x10FF9630) sends 0 and clears +0x234
    unless +0x22E is set. `PGLKCOGNGID.Tick` runs the move step only while its +0x224 is set
    (written in `INFJELBPOKH` and `DEJMMFEDFDP`) and the entity is local. A passive trace of
    about 15 minutes on a tester's client (walking, a party swap, a co-op domain round and its
    exit) saw no builder call and no move step, and the event handler run 18 times without
    sending. So ordinary walking, sprinting and swapping send nothing; the request belongs to the
    mode that sets +0x224 or to animator states carrying the event. Runtime read left: trace the
    builder during an avatar route (`MoveAvatarByPointArray`, WLD-183's region).
  - Leave Domain (DUN-85): in co-op domain 5008 the pause menu's Leave Domain ran
    `GDIIHPBMPGN.IDFPECNLPCL` (0x12BF8040), which invokes its delegate (+0x230) with true, reaching
    `IAAIJCMLCGO.DEDKPIHDONO(bool)` (0x13A39630, called once per press, caller 0x12BF8073). That
    quit's first test is `GIMMAGGAOMN.ICMALJCLHID` (0x8287380), a generic check called thousands of
    times a second, so its return must be read inside the quit, not by a trace on it alone.
    Runtime read left: the same two traces while pressing Leave Domain in dungeon 10001.
- [12-06-2026] (17:34:48) `feat/proto-partials`, the section 15 partials sweep:
  - Mapped, golden tests seen failing first: `DraftInviteResultNotify.is_all_agree` 9 and
    `DraftTwiceConfirmResultNotify.is_all_agree` 3 (PRO-111). Each class holds one bool; the
    parsers (0x15437B460, 0x147BEE840) read tags 72 and 24 into it, and the 20843 and 9206
    handlers (0x148DE0A90, 0x148DC3220) take the accepted path only while it is set. Older dumps
    spell the field `is_all_argee`, which is why the generator never paired it.
  - Mapped the same way: `ScenePlayInviteResultNotify.is_all_agree` 9 (PRO-80, FEA-330); the
    4792 parser (0x14C860000) reads tag 72 into the class's only bool at 0x18 beside the play at 12.
  - Stale partials dropped, their fields already mapped and pinned: PRO-109 (DUN-50's deadline at
    14), PRO-112 (DUN-55's five combat pairs), PRO-130 (WLD-379's stop reason at 14), and
    PRO-127's `cur_challenge_id` clause (PRO-182 maps it at 6 by elimination).
  - Left: `ShopGoods.secondary_sheet_id` and `discount_id` (PRO-120): the class has no getters,
    and the goods model copy (0x14B6810C0) reads only the prices and 1473, so their readers need
    the shop page's own code; `GetCityReputationMapInfoRsp`'s three bools (PRO-97) stay a runtime
    read; `DraftInviteResultNotify`'s 7.2 `repeated uint32` at 10 has no 3.4 field (PRO-111).
- [12-06-2026] (19:53:25) `feat/client-recovery-partials`, static read of the 7.2 client:
  - Mapped: `AllWidgetDataNotify.EHHHNEBOJIL` 340 (FEA-183), the class's only uint32: the 1743
    handler (0x14CCB0880) hands it with `material_id_list` to the quick slot setter (0x150EDF4D0),
    as the quick slot list reply handler (0x14CCAFBF0) does with its own `EHHHNEBOJIL`. Golden test
    `v72_all_widget_data_notify_carries_the_quick_slot_extra_at_340`.
  - Read, nothing to map: the anchor cooldown list's pair key is a material (072, PRO-104);
    `ClientNewMailNotify`'s uint32s at 13 and 14 have no reader; `InvestigationMonsterInfo`'s bool
    at 4 lands in the Enemies page record at 0x44 with no reader found;
    `MarkTargetInvestigationMonsterNotify` and `WidgetReportReq` hold no field beyond the mapped
    ones.
  - `ShopGoods` (PRO-120): 1411 is likely `discount_id` (the goods cell 0x14ABB6D10 looks it up
    in a table with three price columns, the sale table's shape), 1473 a 7.2-only price in item
    231 or 244 (0x14B6810C0); `secondary_sheet_id` is one of 263, 695 and 1739, unread. No sale
    row is live, so neither is mapped.
